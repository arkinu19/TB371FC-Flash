//! Dedicated download state. A stop is accepted only while a file transfer owns
//! the slot. Hashing, assembly, installation and hardware tools never see a
//! process handle or an actionable stop request.
use super::*;
use std::{
    collections::VecDeque,
    io::{Seek, SeekFrom},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    process::{Child, Stdio},
    sync::{Arc, Mutex},
    time::Instant,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Receiving,
    Checking,
    Stopping,
}

#[derive(Clone, Copy)]
pub struct Part {
    pub before: u64, // completed members, not uncompressed output sizes
    pub length: u64,
    pub total: u64,
    pub index: usize,
    pub count: usize,
}
#[derive(Clone, Copy)]
pub struct View {
    pub stage: Stage,
    pub part: Part,
    pub received: u64,
    pub rate: Option<f64>,
    pub preview: bool,
}
impl View {
    pub fn percent(&self) -> Option<u64> {
        let total = self.part.total;
        (total != 0).then(|| ((self.received.min(total) as u128 * 100) / total as u128) as u64)
    }
    pub fn ratio(&self) -> f32 {
        if self.part.total == 0 {
            0.
        } else {
            (self.received as f64 / self.part.total as f64).min(1.) as f32
        }
    }
    pub fn seconds(&self) -> Option<u64> {
        let rate = self.rate?;
        if self.stage != Stage::Receiving
            || !rate.is_finite()
            || rate <= 0.
            || self.part.total <= self.received
        {
            return None;
        }
        Some(((self.part.total - self.received) as f64 / rate).ceil() as u64)
    }
}

// Sliding network-only window. Every new process starts at its actual file
// offset so cached/resumed bytes, unzip and SHA time do not inflate throughput.
struct Meter(VecDeque<(Duration, u64)>);
impl Meter {
    fn new(offset: u64) -> Self {
        Self(VecDeque::from([(Duration::ZERO, offset)]))
    }
    fn update(&mut self, t: Duration, pos: u64) -> Option<f64> {
        if self.0.back().is_some_and(|&(_, last)| pos < last) {
            self.0.clear();
        }
        self.0.push_back((t, pos));
        while self.0.len() > 1 && t.saturating_sub(self.0[1].0) >= Duration::from_secs(3) {
            self.0.pop_front();
        }
        let &(start, before) = self.0.front()?;
        let elapsed = t.saturating_sub(start);
        if elapsed < Duration::from_millis(400) {
            return None;
        }
        if pos == before {
            return (elapsed >= Duration::from_secs(3)).then_some(0.);
        }
        Some((pos - before) as f64 / elapsed.as_secs_f64())
    }
}

#[derive(Default, Clone)]
pub struct Job {
    pub prewrite: prewrite::Control,
    current: Arc<Mutex<Option<View>>>,
    tag: Option<String>,
    #[cfg(test)]
    local: Option<std::net::SocketAddrV4>,
}
impl Job {
    pub fn new(tag: Option<String>) -> Self {
        Self {
            tag,
            ..Default::default()
        }
    }
    pub fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }
    pub fn view(&self) -> Option<View> {
        *self.current.lock().unwrap()
    }
    pub fn stop(&self) -> bool {
        let mut lock = self.current.lock().unwrap();
        if let Some(v) = lock
            .as_mut()
            .filter(|v| v.stage == Stage::Receiving && !v.preview)
        {
            v.stage = Stage::Stopping;
            v.rate = None;
            true
        } else {
            false
        }
    }
    pub fn stopped(&self) -> bool {
        self.view().is_some_and(|v| v.stage == Stage::Stopping)
    }
    fn update(&self, part: Part, pos: u64, rate: Option<f64>, stage: Stage) -> Result<()> {
        let mut guard = self.current.lock().unwrap();
        if guard.is_some_and(|v| v.stage == Stage::Stopping) {
            return Err("Download stopped".into());
        }
        *guard = Some(View {
            stage,
            part,
            received: part.before + pos,
            rate,
            preview: false,
        });
        Ok(())
    }
    pub fn finish(&self) {
        let mut guard = self.current.lock().unwrap();
        if guard.is_some_and(|v| v.stage != Stage::Stopping) {
            *guard = None;
        }
    }
    pub fn preview(size: Option<u64>) -> Self {
        let job = Self::default();
        let total = size.unwrap_or(6 * G);
        let count = total.div_ceil(G) as usize;
        let part = Part {
            before: 0,
            length: total,
            total,
            index: 3,
            count,
        };
        *job.current.lock().unwrap() = Some(View {
            stage: Stage::Receiving,
            part,
            received: total * 42 / 100 + 1,
            rate: Some(24.6 * 1048576.),
            preview: true,
        });
        job
    }
    pub fn fetch(&self, url: &str, path: &Path, part: Part, resume: bool) -> Result<()> {
        if part.length == 0
            || part
                .before
                .checked_add(part.length)
                .is_none_or(|sum| part.total != 0 && sum > part.total)
        {
            return Err("Invalid download size".into());
        }
        // The redirect target is fixed in the parent. curl gets only an inherited
        // output handle, not a file name that it could truncate or interpret.
        let mut out = File::options()
            .read(true)
            .write(true)
            .create(resume)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        let meta = out.metadata()?;
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || unsafe { GetFileInformationByHandle(out.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
            || (!resume && meta.len() != 0)
            || meta.len() > part.length
        {
            return Err("Invalid partial file".into());
        }
        let attempts = if resume { 3 } else { 4 };
        for attempt in 0..attempts {
            if !resume && attempt > 0 {
                out.set_len(0)?;
            }
            let offset = out.seek(SeekFrom::End(0))?;
            if offset >= part.length {
                if offset == part.length && attempt == 0 {
                    break;
                }
                return Err("Invalid download length".into());
            }
            self.update(part, offset, None, Stage::Receiving)?;
            if attempt > 0 {
                for _ in 0..10 {
                    thread::sleep(Duration::from_millis(100));
                    if self.stopped() {
                        return Err("Download stopped".into());
                    }
                }
            }
            let mut c = cmd(r"C:\Windows\System32\curl.exe");
            c.args([
                "-q",
                "-fsSL",
                "--connect-timeout",
                "15",
                "--speed-time",
                "60",
                "--speed-limit",
                "1024",
                "--max-filesize",
            ])
            .arg(part.length.to_string());
            // Tests run the actual Windows transport against loopback only;
            // non-test builds have no HTTP path or endpoint override.
            #[cfg(test)]
            let mut fixture = None;
            #[cfg(not(test))]
            let fixture: Option<String> = None;
            #[cfg(test)]
            if let Some(addr) = self.local {
                assert!(addr.ip().is_loopback());
                fixture = Some(format!("http://{addr}/part"));
            }
            if let Some(local) = fixture {
                c.args(["--noproxy", "*", "--proto", "=http", "--max-redirs", "0"])
                    .arg(local);
            } else {
                if !url.starts_with("https://github.com/arkinu19/TB371FC-OneUI9/releases/download/")
                    && !url.starts_with(crate::ota_edl::DOWNLOAD)
                    && !url.starts_with(crate::kota_feed::DOWNLOAD)
                    && !url.starts_with(crate::update::DOWNLOAD)
                {
                    return Err("Invalid download source".into());
                }
                c.args(["--proto", "=https", "--proto-redir", "=https"])
                    .arg(url);
            }
            if offset > 0 {
                c.arg("-C").arg(offset.to_string());
            }
            c.stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::from(out.try_clone()?));
            let mut child = Owned(Some(c.spawn()?));
            let start = Instant::now();
            let mut meter = Meter::new(offset);
            let success = loop {
                let pos = out.metadata()?.len();
                if pos > part.length || pos < offset {
                    return Err("Invalid download length".into());
                }
                self.update(
                    part,
                    pos,
                    meter.update(start.elapsed(), pos),
                    Stage::Receiving,
                )?;
                if let Some(status) = child.0.as_mut().unwrap().try_wait()? {
                    child.0.take();
                    break status.success();
                }
                thread::sleep(Duration::from_millis(120));
            };
            if success && out.metadata()?.len() == part.length {
                break;
            }
            if attempt + 1 == attempts {
                return Err("GitHub download failed".into());
            }
        }
        // Serializes the final transition against a stop click, including the
        // gap between the last byte and the child process reporting success.
        self.update(part, part.length, None, Stage::Checking)?;
        out.sync_all()?;
        Ok(())
    }
}
struct Owned(Option<Child>);
impl Drop for Owned {
    fn drop(&mut self) {
        if let Some(mut p) = self.0.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;

pub fn stopped_label(lang: usize) -> &'static str {
    [
        "다운로드가 중단되었습니다.",
        "Download stopped.",
        "ダウンロードを中止しました。",
        "下载已停止。",
        "下載已停止。",
        "Đã dừng tải.",
        "Загрузка остановлена.",
    ][lang.min(6)]
}
