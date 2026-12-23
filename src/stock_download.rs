//! Isolated stock-only cache: never dispatch files, set legacy paths, or run a device operation.
use super::{BYTES, ZIP};
use eframe::egui;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicU8, Ordering::SeqCst},
        Arc,
    },
    time::Duration,
};

const PARTS: [&str; 6] = [
    "0ebab296d0d6738555ed7c81dca44da4c11ab7712acd874f99dd329ea7cf1634",
    "df8dbcb4c4f54f1f9038d76bbad5240ff64e76b832df967674da66caf5ba96e6",
    "560684122ad3fb7144b0c89649015a5d26adb12a0f4414df40edeec20ba39611",
    "60b436a27d79fcd0127a8813067ab49bc6acf6732626863e1f40d6f4e4661fed",
    "8f6ec858b520aae9beb311ffd064c00368144142c631d025b9c54145fe8d589e",
    "4b944a430ef34d15f1be725035fbb697c0b3d40fc3f8138ebedf5d8188c66ed5",
];
const G: u64 = 1 << 30;
const RUN: u8 = 0;
const STOP: u8 = 1;
const DONE: u8 = 2;
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Cancelled = 3,
    Disk = 4,
    Network = 5,
    Integrity = 6,
    Conflict = 7,
}
type Result<T> = std::result::Result<T, Fault>;
#[derive(Default)]
struct Job {
    phase: AtomicU8,
    bytes: AtomicU64,
}
impl Job {
    // A requested stop wins over a blocked receive/send error. A successful
    // commit is final, even when Stop raced with the last no-clobber publish.
    fn finish(&self, result: Result<()>) {
        let _ = self
            .phase
            .try_update(SeqCst, SeqCst, |state| match (state, result) {
                (RUN | STOP, Ok(())) => Some(DONE),
                (STOP, Err(_)) => Some(Fault::Cancelled as u8),
                (RUN, Err(e)) => Some(e as u8),
                _ => None,
            });
    }
    fn active(&self) -> bool {
        self.phase.load(SeqCst) <= STOP
    }
    fn cancel(&self) {
        let _ = self.phase.compare_exchange(RUN, STOP, SeqCst, SeqCst);
    }
    fn check(&self) -> Result<()> {
        if self.phase.load(SeqCst) == RUN {
            Ok(())
        } else {
            Err(Fault::Cancelled)
        }
    }
}
pub fn matches(p: &Value) -> bool {
    p["file"] == ZIP
        && p["size"] == BYTES
        && p["parts"].as_array().is_some_and(|a| {
            a.len() == PARTS.len() && a.iter().zip(PARTS).all(|(v, h)| v.as_str() == Some(h))
        })
}
fn cdn_path(raw: &str) -> Option<&str> {
    if raw.len() > 8192
        || !raw
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'#' | b'"'))
    {
        return None;
    }
    let path = raw.strip_prefix("https://release-assets.githubusercontent.com")?;
    let value = path
        .split('?')
        .next()?
        .strip_prefix("/github-production-release-asset/")?;
    let (id, token) = value.split_once('/')?;
    if id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || !(8..=100).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    Some(path)
}
fn transfer<R: Read>(
    mut source: R,
    mut output: impl Write,
    len: u64,
    digest: &str,
    job: &Job,
    read_fault: Fault,
) -> Result<()> {
    let mut buf = vec![0; 256 * 1024];
    let mut remaining = len;
    let mut sha = Sha256::new();
    loop {
        job.check()?;
        let n = source.read(&mut buf).map_err(|_| read_fault)?;
        job.check()?;
        if n == 0 {
            break;
        }
        remaining = remaining.checked_sub(n as u64).ok_or(Fault::Integrity)?;
        output.write_all(&buf[..n]).map_err(|_| Fault::Disk)?;
        sha.update(&buf[..n]);
        job.bytes.fetch_add(n as u64, SeqCst);
    }
    if remaining != 0 || format!("{:x}", sha.finalize()) != digest {
        return Err(Fault::Integrity);
    }
    job.check()
}
// Only this call's uniquely created .part can be discarded. A destination that
// appears after checking is also protected by persist_noclobber.
fn save<R: Read>(
    dir: &Path,
    i: usize,
    len: u64,
    digest: &str,
    job: &Job,
    fetch: impl FnOnce() -> Result<R>,
) -> Result<()> {
    job.check()?;
    let dest = dir.join(format!("{ZIP}.{i:03}"));
    match dest.symlink_metadata() {
        Ok(m) if m.is_file() && m.len() == len => {
            let f = File::open(&dest).map_err(|_| Fault::Disk)?;
            return transfer(f, io::sink(), len, digest, job, Fault::Disk).map_err(|e| {
                if e == Fault::Integrity {
                    Fault::Conflict
                } else {
                    e
                }
            });
        }
        Ok(_) => return Err(Fault::Conflict),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(_) => return Err(Fault::Disk),
    }
    let mut part = tempfile::Builder::new()
        .prefix("zui-")
        .suffix(".part")
        .tempfile_in(dir)
        .map_err(|_| Fault::Disk)?;
    transfer(
        fetch()?,
        part.as_file_mut(),
        len,
        digest,
        job,
        Fault::Network,
    )?;
    part.as_file().sync_all().map_err(|_| Fault::Disk)?;
    job.check()?;
    part.persist_noclobber(dest).map_err(|e| {
        if e.error.kind() == io::ErrorKind::AlreadyExists {
            Fault::Conflict
        } else {
            Fault::Disk
        }
    })?;
    Ok(())
}
#[cfg(not(test))]
fn cache() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Fault::Disk)?;
    Ok(base.join("TB371FC-Stock-ZUI-16.0.474"))
}
#[cfg(not(test))]
fn run(job: &Job) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let dir = cache()?;
    match fs::create_dir(&dir) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err(Fault::Disk),
    }
    let m = dir.symlink_metadata().map_err(|_| Fault::Disk)?;
    if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
        return Err(Fault::Disk);
    }
    for (i, digest) in PARTS.iter().enumerate() {
        let n = i + 1;
        let len = if n == 6 { BYTES - 5 * G } else { G };
        save(&dir, n, len, digest, job, || net::fetch(n, len, job))?;
    }
    Ok(())
}
#[cfg(test)]
fn run(_: &Job) -> Result<()> {
    panic!("offline QA")
}
fn id() -> egui::Id {
    egui::Id::new("stock_zui_only")
}
fn current(ctx: &egui::Context) -> Option<Arc<Job>> {
    ctx.data(|m| m.get_temp(id()))
}
fn labels(lang: usize) -> (&'static str, &'static str) {
    [
        ("순정 6개 다운로드", "다운로드 중단"),
        ("Download 6 parts", "Stop download"),
        ("6 分割を取得", "ダウンロード中止"),
        ("下载 6 个分卷", "停止下载"),
        ("下載 6 個分卷", "停止下載"),
        ("Tải 6 phần", "Dừng tải"),
        ("Скачать 6 частей", "Остановить загрузку"),
    ]
    .get(lang)
    .copied()
    .unwrap_or(("Download", "Stop download"))
}
fn stop(ui: &mut egui::Ui, lang: usize, job: Option<&Job>) {
    if ui
        .add_enabled(
            job.is_some_and(|j| j.phase.load(SeqCst) == RUN),
            egui::Button::new(labels(lang).1),
        )
        .clicked()
    {
        if let Some(j) = job {
            j.cancel();
        }
    }
}
pub fn running(ctx: &egui::Context) -> bool {
    current(ctx).is_some_and(|j| j.active())
}
pub fn background(ui: &mut egui::Ui, lang: usize, elsewhere: bool) -> bool {
    let Some(job) = current(ui.ctx()).filter(|j| j.active()) else {
        return false;
    };
    ui.ctx().request_repaint_after(Duration::from_millis(125));
    if ui.ctx().input(|i| i.viewport().close_requested()) {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::CancelClose);
        job.cancel();
    }
    if elsewhere {
        stop(ui, lang, Some(&job));
    }
    elsewhere
}
fn result(phase: u8, lang: usize) -> &'static str {
    let pair = match phase {
        RUN => ("다운로드·검증 중", "Downloading / checking"),
        STOP => ("중단 처리 중", "Stopping"),
        DONE => ("6개 검증 완료", "6 parts verified"),
        3 => ("중단됨", "Stopped"),
        4 => ("저장 공간·폴더 확인", "Check storage"),
        5 => ("네트워크 오류", "Network error"),
        6 => ("크기·해시 불일치", "Size / hash error"),
        _ => ("기존 파일 보존 · 충돌", "Existing file preserved"),
    };
    if lang == 0 {
        pair.0
    } else {
        pair.1
    }
}
pub fn controls(ui: &mut egui::Ui, lang: usize) {
    let prev = current(ui.ctx());
    let active = prev.as_ref().is_some_and(|j| j.active());
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!active, egui::Button::new(labels(lang).0))
            .clicked()
        {
            let next = Arc::new(Job::default());
            ui.ctx().data_mut(|m| m.insert_temp(id(), next.clone()));
            let job = next.clone();
            let ctx = ui.ctx().clone();
            let started = std::thread::Builder::new()
                .name("stock-only".into())
                .spawn(move || {
                    let result = std::panic::catch_unwind(|| run(&job)).unwrap_or(Err(Fault::Disk));
                    job.finish(result);
                    ctx.request_repaint();
                });
            if started.is_err() {
                next.finish(Err(Fault::Disk));
            }
        }
        stop(ui, lang, prev.as_deref());
        let percent = prev
            .as_ref()
            .map(|j| j.bytes.load(SeqCst) as f32 / BYTES as f32)
            .unwrap_or(0.);
        let caption = prev
            .as_ref()
            .map(|j| result(j.phase.load(SeqCst), lang))
            .unwrap_or("GitHub  ·  ZUI 16.0.474");
        ui.label(caption);
        ui.add(
            egui::ProgressBar::new(percent)
                .desired_width(ui.available_width().max(80.))
                .show_percentage(),
        );
    });
    ui.small("GitHub  →  %LOCALAPPDATA%\\TB371FC-Stock-ZUI-16.0.474  ·  SHA-256");
}

// Native, synchronous, HTTPS-only. No downloaded binaries are opened. Cookies,
// ambient credentials, and automatic redirects stay disabled at both hops.
// Signatures from Windows SDK winhttp.h. Handles never leave this worker thread.
#[cfg(not(test))]
mod net {
    use super::*;
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    type H = *mut c_void;
    type W = *const u16;
    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(agent: W, access: u32, proxy: W, bypass: W, flags: u32) -> H;
        fn WinHttpSetTimeouts(s: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpConnect(s: H, host: W, port: u16, reserved: u32) -> H;
        fn WinHttpOpenRequest(
            c: H,
            verb: W,
            path: W,
            version: W,
            referer: W,
            accept: *const W,
            flags: u32,
        ) -> H;
        fn WinHttpSetOption(h: H, option: u32, value: *const u32, bytes: u32) -> i32;
        fn WinHttpSendRequest(
            h: H,
            headers: W,
            n: u32,
            p: *const c_void,
            len: u32,
            total: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h: H, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            h: H,
            q: u32,
            name: W,
            buf: *mut c_void,
            bytes: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpReadData(h: H, buf: *mut c_void, capacity: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: H) -> i32;
    }
    struct Handle(H);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn own(h: H) -> Result<Handle> {
        if h.is_null() {
            Err(Fault::Network)
        } else {
            Ok(Handle(h))
        }
    }
    fn ok(ret: i32) -> Result<()> {
        if ret == 0 {
            Err(Fault::Network)
        } else {
            Ok(())
        }
    }
    // Drop child handles first. All buffers and handles remain valid for each
    // synchronous WinHTTP call; no native callback can outlive this function.
    pub(super) struct Response {
        request: Handle,
        _connection: Handle,
        _session: Handle,
    }
    impl Read for Response {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let mut read = 0;
            let size = bytes.len().min(256 * 1024) as u32;
            let status = unsafe {
                WinHttpReadData(self.request.0, bytes.as_mut_ptr().cast(), size, &mut read)
            };
            if status == 0 || read > size {
                return Err(io::Error::other("WinHTTP read"));
            }
            Ok(read as usize)
        }
    }
    fn header(h: &Handle, q: u32) -> Result<String> {
        let mut data = [0u16; 8192];
        let mut bytes = (data.len() * 2) as u32;
        unsafe {
            ok(WinHttpQueryHeaders(
                h.0,
                q,
                null(),
                data.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
        }
        if bytes % 2 != 0 || bytes as usize > data.len() * 2 {
            return Err(Fault::Network);
        }
        String::from_utf16(&data[..(bytes / 2) as usize]).map_err(|_| Fault::Network)
    }
    fn get(host: &str, path: &str, job: &Job) -> Result<Response> {
        job.check()?;
        let host = wide(host);
        let path = wide(path);
        let agent = wide("TB371FC Stock/1.0");
        // WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, HTTPS, redirects NEVER (88),
        // disable cookies + auth (63), enable certificate revocation check (79).
        unsafe {
            let session = own(WinHttpOpen(agent.as_ptr(), 4, null(), null(), 0))?;
            ok(WinHttpSetTimeouts(session.0, 5000, 5000, 7000, 7000))?;
            let connection = own(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
            let request = own(WinHttpOpenRequest(
                connection.0,
                null(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                0x00800000,
            ))?;
            for (option, value) in [(88, 0), (63, 5), (79, 1)] {
                ok(WinHttpSetOption(request.0, option, &value, 4))?;
            }
            job.check()?;
            ok(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
            job.check()?;
            ok(WinHttpReceiveResponse(request.0, null_mut()))?;
            job.check()?;
            Ok(Response {
                request,
                _connection: connection,
                _session: session,
            })
        }
    }
    pub(super) fn fetch(i: usize, len: u64, job: &Job) -> Result<Response> {
        let path =
            format!("/arkinu19/TB371FC-OneUI9/releases/download/zui-edl-16.0.474/{ZIP}.{i:03}");
        let first = get("github.com", &path, job)?;
        let response = match header(&first.request, 19)?.as_str() {
            "200" => first,
            "302" | "301" | "303" | "307" | "308" => {
                let link = header(&first.request, 33)?;
                let next = cdn_path(&link).ok_or(Fault::Network)?;
                drop(first);
                let final_page = get("release-assets.githubusercontent.com", next, job)?;
                if header(&final_page.request, 19)? != "200" {
                    return Err(Fault::Network);
                }
                final_page
            }
            _ => return Err(Fault::Network),
        };
        if header(&response.request, 5)?.parse::<u64>() != Ok(len) {
            return Err(Fault::Integrity);
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }
    fn hash(x: &[u8]) -> String {
        format!("{:x}", Sha256::digest(x))
    }
    fn dest(dir: &Path) -> PathBuf {
        dir.join(format!("{ZIP}.001"))
    }
    fn clean(d: &Path) {
        assert!(!fs::read_dir(d).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part")));
    }
    #[test]
    fn pins() {
        let mut cat: Vec<Value> = crate::catalog();
        assert_eq!(cat.iter().filter(|p| matches(p)).count(), 1);
        assert_eq!(BYTES - 5 * G, 221_228_062);
        cat[1]["parts"][1] = Value::from("not a digest");
        assert!(!matches(&cat[1]));
    }
    #[test]
    fn strict_redirect() {
        let url="https://release-assets.githubusercontent.com/github-production-release-asset/123/abc-1234?x=1";
        assert!(cdn_path(url).is_some());
        for bad in [
            url.replace("https", "http"),
            url.replace(".com/", ".com.bad/"),
            url.replace(".com/", ".com@bad/"),
            url.replace("abc-1234", "../test"),
            url.replace("123/", "123/%2f"),
            url.replace("abc-1234", "abc-1234#"),
            url.replace("?x", "\\?x"),
        ] {
            assert!(cdn_path(&bad).is_none());
        }
    }
    #[test]
    fn verified_part_and_recheck() {
        let td = fixture();
        let d = td.path();
        let v = b"123";
        let h = hash(v);
        let j = Job::default();
        save(d, 1, 3, &h, &j, || Ok(&v[..])).unwrap();
        assert_eq!(j.bytes.load(SeqCst), 3);
        assert_eq!(fs::read(dest(d)).unwrap(), v);
        save::<&[u8]>(d, 1, 3, &h, &Job::default(), || panic!("must not fetch")).unwrap();
        clean(d);
    }
    #[test]
    fn size_hash_fail_closed() {
        let td = fixture();
        let d = td.path();
        for s in ["", "ab", "abd", "abcd"] {
            assert_eq!(
                save(d, 1, 3, &hash(b"abc"), &Job::default(), || Ok(s.as_bytes())),
                Err(Fault::Integrity)
            );
            assert!(!dest(d).exists());
            clean(d);
        }
    }
    #[test]
    fn do_not_overwrite() {
        let td = fixture();
        let d = td.path();
        let old = b"old";
        fs::write(dest(d), old).unwrap();
        assert_eq!(
            save::<&[u8]>(d, 1, 3, &hash(b"new"), &Job::default(), || panic!(
                "must not fetch"
            )),
            Err(Fault::Conflict)
        );
        assert_eq!(fs::read(dest(d)).unwrap(), old);
        clean(d);
    }
    #[test]
    fn no_race_overwrite() {
        let td = fixture();
        let d = td.path();
        let r = save(d, 1, 3, &hash(b"new"), &Job::default(), || {
            fs::write(dest(d), b"old").unwrap();
            Ok(&b"new"[..])
        });
        assert_eq!(r, Err(Fault::Conflict));
        assert_eq!(fs::read(dest(d)).unwrap(), b"old");
        clean(d);
    }
    #[test]
    fn cancel_while_waiting_for_read_wins_over_timeout_but_not_a_commit() {
        struct Timeout<'a>(&'a Job);
        impl Read for Timeout<'_> {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                self.0.cancel();
                Err(io::ErrorKind::TimedOut.into())
            }
        }
        let td = fixture();
        let j = Job::default();
        let result = save(td.path(), 1, 3, &hash(b"abc"), &j, || Ok(Timeout(&j)));
        assert_eq!(result, Err(Fault::Network));
        j.finish(result);
        assert_eq!(j.phase.load(SeqCst), Fault::Cancelled as u8);
        assert!(!dest(td.path()).exists());
        clean(td.path());
        let committed = Job::default();
        let ok = save(td.path(), 1, 3, &hash(b"abc"), &committed, || {
            Ok(&b"abc"[..])
        });
        committed.cancel();
        committed.finish(ok);
        assert_eq!(committed.phase.load(SeqCst), DONE);
        assert_eq!(fs::read(dest(td.path())).unwrap(), b"abc");
        let failed = Job::default();
        failed.finish(Err(Fault::Network));
        failed.cancel();
        assert_eq!(failed.phase.load(SeqCst), Fault::Network as u8);
    }
    #[test]
    fn stop_mid_transfer_preserves_finished_part() {
        let td = fixture();
        let d = td.path();
        struct Fake<'a>(&'a Job, bool);
        impl Read for Fake<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                if self.1 {
                    self.0.cancel();
                }
                self.1 = true;
                b[0] = 42;
                Ok(1)
            }
        }
        let j = Job::default();
        save(d, 1, 3, &hash(b"abc"), &j, || Ok(&b"abc"[..])).unwrap();
        assert_eq!(
            save(d, 2, 2, &hash(&[42, 42]), &j, || Ok(Fake(&j, false))),
            Err(Fault::Cancelled)
        );
        assert_eq!(j.bytes.load(SeqCst), 4);
        assert_eq!(fs::read(dest(d)).unwrap(), b"abc");
        assert!(!d.join(format!("{ZIP}.002")).exists());
        clean(d);
    }
    #[test]
    fn failure_before_network() {
        let td = fixture();
        let d = td.path();
        let j = Job::default();
        assert_eq!(
            save::<&[u8]>(d, 1, 3, "", &j, || Err(Fault::Network)),
            Err(Fault::Network)
        );
        clean(d);
        j.cancel();
        assert_eq!(
            save::<&[u8]>(d, 1, 3, "", &j, || panic!("must not fetch")),
            Err(Fault::Cancelled)
        );
        clean(d);
    }
}
