//! Self update from the official Flash releases.
//! A release is downloaded and verified in the background, but files are only
//! replaced after the window has closed, so no device job can be interrupted.
use super::*;
use std::{
    io::Write,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    sync::Mutex,
    time::Instant,
};

// A release file, not the REST API: the package lists already use up most of the
// 60 anonymous API requests an hour. "latest" skips drafts and pre-releases.
const MANIFEST: &str =
    "https://github.com/arkinu19/TB371FC-Flash/releases/latest/download/flash-update.json";
pub const DOWNLOAD: &str = "https://github.com/arkinu19/TB371FC-Flash/releases/download/";
const ASSET: &str = "TB371FC-Flash-Windows-x64.zip";
const EXE: &str = "TB371FC-Flash.exe";
const PREFIX: &str = "TB371FC-Flash/";
const MAX_ZIP: u64 = 200 << 20;
const MAX_FILES: u64 = 400 << 20;
const PERIOD: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(1800);
/// A release lacking any of these is incomplete and is never installed.
const REQUIRED: [&str; 8] = [
    EXE,
    "languages.txt",
    "driver/qcser.inf",
    "tools/adb.exe",
    "tools/fastboot.exe",
    "tools/fh_loader.exe",
    "tools/QSaharaServer.exe",
    "tools/prog_firehose_ddr.elf",
];

type Version = (u32, u32, u32);
fn version(s: &str) -> Option<Version> {
    let mut parts = s.split('.').map(|n| {
        (!n.is_empty() && n.len() <= 5 && n.bytes().all(|c| c.is_ascii_digit()))
            .then(|| n.parse().ok())
            .flatten()
    });
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

#[derive(Debug, PartialEq)]
struct Offer {
    version: String,
    size: u64,
    sha: String,
}
/// Only a complete, strictly newer official release is offered.
fn offer(manifest: &Value, current: &str) -> Option<Offer> {
    let name = manifest["version"].as_str()?;
    if version(name)? <= version(current)? {
        return None;
    }
    let size = manifest["size"].as_u64().filter(|n| (1..=MAX_ZIP).contains(n))?;
    let sha = manifest["sha256"].as_str().filter(|s| releases::sha_text(s))?;
    Some(Offer {
        version: name.into(),
        size,
        sha: sha.to_ascii_lowercase(),
    })
}

/// Paths a release may write. Everything the user owns stays out of reach.
fn allowed(rel: &str) -> bool {
    let plain = !rel.is_empty()
        && rel.len() < 200
        && !rel.contains([':', '\\'])
        && rel.split('/').all(|s| {
            !s.is_empty() && !s.starts_with('.') && !s.ends_with(['.', ' '])
        });
    let lower = rel.to_ascii_lowercase();
    plain
        && match lower.split_once('/') {
            Some((dir, _)) => matches!(dir, "tools" | "driver" | "profiles"),
            None => {
                lower != "language.txt"
                    && [".exe", ".txt", ".md"].iter().any(|e| lower.ends_with(e))
            }
        }
}

fn digest(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let n = f.metadata()?.len();
    hash(&mut f, n)
}

fn extract(zip: &Path, stage: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(File::open(zip)?)?;
    if z.len() > 200 {
        return Err("Invalid update package".into());
    }
    let mut left = MAX_FILES;
    for i in 0..z.len() {
        let f = z.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().to_owned();
        let rel = name
            .strip_prefix(PREFIX)
            .filter(|s| allowed(s) && !f.is_symlink())
            .ok_or("Invalid update path")?;
        let path = stage.join(rel);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut out = File::create_new(&path)?;
        let n = io::copy(&mut f.take(left + 1), &mut out)?;
        left = left.checked_sub(n).ok_or("Invalid update size")?;
        out.flush()?;
        out.sync_all()?;
    }
    if REQUIRED.iter().any(|p| !stage.join(p).is_file()) {
        return Err("Incomplete update package".into());
    }
    Ok(())
}

fn work_dir(home: &Path) -> Result<PathBuf> {
    let dir = home.join(".update");
    fs::create_dir_all(&dir)?;
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
        return Err("Invalid update folder".into());
    }
    Ok(dir)
}
/// Stages of a crashed run; a fresh one may belong to another open window.
fn sweep(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t > Duration::from_secs(86400));
        if old && e.file_name().to_string_lossy().starts_with("stage-") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// Virus scanners briefly hold new files, so a failed rename is retried.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut left = 10;
    loop {
        match fs::rename(from, to) {
            Err(_) if left > 0 && from.exists() => {
                left -= 1;
                thread::sleep(Duration::from_millis(100));
            }
            r => return r,
        }
    }
}
/// Remove downloads other than the wanted release.
fn prune(dir: &Path, keep: &str) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".zip") || (name.ends_with(".partial") && !name.starts_with(keep)) {
            let _ = fs::remove_file(e.path());
        }
    }
}

struct Stage {
    dir: tempfile::TempDir,
    version: String,
}
fn fetch(home: &Path, job: &download::Job) -> Result<Option<Stage>> {
    let Some(bytes) = releases::blob(MANIFEST, 64 << 10, true, 30)? else {
        return Ok(None);
    };
    let Some(o) = offer(&serde_json::from_slice(&bytes)?, env!("CARGO_PKG_VERSION")) else {
        if home.join(".update").is_dir() {
            let dir = work_dir(home)?;
            sweep(&dir);
            prune(&dir, "-"); // already up to date
        }
        return Ok(None);
    };
    let dir = work_dir(home)?;
    sweep(&dir);
    let zip = dir.join(format!("{}.zip", o.sha));
    if !zip.is_file() || digest(&zip)? != o.sha {
        prune(&dir, &o.sha);
        let partial = dir.join(format!("{}.partial", o.sha));
        if partial.metadata().map(|m| m.len()).unwrap_or(0) < o.size {
            job.fetch(
                &format!("{DOWNLOAD}v{}/{ASSET}", o.version),
                &partial,
                download::Part {
                    before: 0,
                    length: o.size,
                    total: o.size,
                    index: 1,
                    count: 1,
                },
                true,
            )?;
        }
        if digest(&partial)? != o.sha {
            let _ = fs::remove_file(&partial);
            return Err("SHA-256".into());
        }
        rename(&partial, &zip)?;
    }
    let stage = tempfile::Builder::new().prefix("stage-").tempdir_in(&dir)?;
    extract(&zip, stage.path())?;
    // A package whose program is not the announced version would update forever.
    monitor::query(
        cmd(stage.path().join(EXE)).arg(format!("--version-check={}", o.version)),
        Duration::from_secs(20),
    )?;
    Ok(Some(Stage {
        dir: stage,
        version: o.version,
    }))
}

fn files(root: &Path, at: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in fs::read_dir(at)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            files(root, &e.path(), out)?;
        } else {
            out.push(e.path().strip_prefix(root)?.to_owned());
        }
    }
    Ok(())
}
/// Running programs can be renamed on Windows, so each changed file is moved to
/// the backup before the new one takes its name. Any failure restores them all.
fn apply(stage: &Path, home: &Path) -> Result<PathBuf> {
    let mut changed = Vec::new();
    files(stage, stage, &mut changed)?;
    changed.retain(|p| {
        !home.join(p).is_file() || digest(&home.join(p)).ok() != digest(&stage.join(p)).ok()
    });
    changed.sort_by_key(|p| p == Path::new(EXE)); // program last
    let dir = work_dir(home)?;
    let old: Vec<_> = fs::read_dir(&dir)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("backup-"))
        .collect();
    let backup = tempfile::Builder::new()
        .prefix(concat!("backup-", env!("CARGO_PKG_VERSION"), "-"))
        .tempdir_in(&dir)?
        .keep();
    let mut done: Vec<(PathBuf, bool)> = Vec::new(); // (file, had an original)
    let result = (|| -> Result<()> {
        for p in &changed {
            let (to, saved) = (home.join(p), backup.join(p));
            fs::create_dir_all(to.parent().unwrap())?;
            fs::create_dir_all(saved.parent().unwrap())?;
            let had = to.symlink_metadata().is_ok();
            if had {
                rename(&to, &saved)?;
            }
            done.push((p.clone(), had));
            rename(&stage.join(p), &to)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut restored = true;
        for (p, had) in done.iter().rev() {
            let to = home.join(p);
            if to.is_file() {
                restored &= rename(&to, &stage.join(p)).is_ok();
            }
            if *had {
                restored &= rename(&backup.join(p), &to).is_ok();
            }
        }
        if restored {
            let _ = fs::remove_dir_all(&backup);
            return Err(e);
        }
        return Err(format!("{e}  ·  {}", backup.display()).into());
    }
    for e in old {
        let _ = fs::remove_dir_all(e.path());
    }
    Ok(backup)
}

// Every window holds this file open; replacing files needs it exclusively.
fn lease(home: &Path, exclusive: bool) -> Option<File> {
    let share = if exclusive { 0 } else { 3 };
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(share)
        .open(work_dir(home).ok()?.join("in-use.lock"))
        .ok()
}

struct Pending {
    stage: Stage,
    restart: bool,
    busy: String,
    failed: String,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

#[derive(Default)]
pub struct Updater {
    due: Option<Instant>, // None in previews
    rx: Option<Receiver<std::result::Result<Option<Stage>, String>>>,
    job: download::Job,
    stage: Option<Stage>,
    sample: bool,
    prompt: bool,
    restart: bool,
    failed: bool,
    lease: Option<File>,
}
impl Updater {
    pub fn new() -> Self {
        Self {
            due: Some(Instant::now()),
            lease: lease(&home(), false),
            ..Default::default()
        }
    }
    /// Called before a job: a window opened while files were being replaced has
    /// no lease yet, and its tools must not change during the job.
    pub fn hold(&mut self) {
        if self.lease.is_none() && self.due.is_some() {
            self.lease = lease(&home(), false);
        }
    }
    pub fn preview() -> Self {
        Self {
            sample: true,
            prompt: true,
            ..Default::default()
        }
    }
    fn version(&self) -> Option<&str> {
        if self.sample {
            return Some("9.9.9");
        }
        self.stage.as_ref().map(|s| s.version.as_str())
    }
    /// Header text, and whether it is a button that opens the prompt.
    pub fn header(&self, tr: &dyn Fn(&str) -> String) -> Option<(String, bool)> {
        if let Some(v) = self.version() {
            return Some((format!("{} v{v}", tr("업데이트 설치")), true));
        }
        self.rx.as_ref()?;
        let n = self.job.view()?.percent()?;
        Some((format!("{} {n}%", tr("업데이트 받는 중")), false))
    }
    pub fn open(&mut self) {
        self.prompt = true;
    }
    pub fn poll(&mut self, ctx: &egui::Context, history: &mut History) {
        let Some(due) = self.due else { return };
        if let Some(rx) = &self.rx {
            ctx.request_repaint_after(Duration::from_millis(250));
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("worker".into()),
            };
            self.rx = None;
            self.due = Some(Instant::now() + if result.is_ok() { PERIOD } else { RETRY });
            match result {
                Ok(found) => {
                    self.failed = false;
                    if let Some(stage) = found {
                        history.push("UPDATE", &format!("업데이트 준비 완료 · v{}", stage.version));
                        self.stage = Some(stage);
                        self.prompt = true;
                    }
                }
                Err(e) => {
                    if !self.failed {
                        history.push(
                            "UPDATE",
                            &format!("업데이트 확인 실패 · 나중에 다시 시도합니다. ({e})"),
                        );
                    }
                    self.failed = true;
                }
            }
        } else if self.stage.is_none() && Instant::now() >= due {
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            self.job = Default::default();
            let job = self.job.clone();
            thread::spawn(move || {
                let _ = tx.send(fetch(&home(), &job).map_err(|e| e.to_string()));
            });
        }
    }
    /// `idle` is false during device jobs, transfers and other dialogs.
    pub fn show(&mut self, ctx: &egui::Context, tr: &dyn Fn(&str) -> String, idle: bool) {
        let Some(v) = self.version().filter(|_| self.prompt && idle) else {
            return;
        };
        let title = format!("{} · v{v}", tr("업데이트 준비 완료"));
        let (mut now, mut later) = (false, false);
        let result = egui::Modal::new(egui::Id::new("self-update")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.spacing_mut().item_spacing.y = 10.;
            ui.heading(title);
            ui.label(tr("다시 시작하면 새 버전으로 교체합니다. 언어 설정, 받은 패키지와 진단 로그는 유지됩니다."));
            ui.separator();
            ui.horizontal(|ui| {
                let size = egui::vec2(170., 32.);
                later = ui
                    .add(egui::Button::new(tr("종료할 때 설치")).min_size(size))
                    .clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    now = ui
                        .add(egui::Button::new(tr("지금 다시 시작")).min_size(size))
                        .clicked();
                });
            });
        });
        if now {
            self.restart = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if now || later || result.should_close() {
            self.prompt = false;
        }
    }
    /// The event loop is ending. `finish` installs after the window is gone.
    pub fn leave(&mut self, tr: &dyn Fn(&str) -> String) {
        self.lease = None;
        if let Some(rx) = self.rx.take() {
            // End curl and drop an unfinished stage instead of leaving both behind.
            self.job.stop();
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
        if let Some(stage) = self.stage.take() {
            *PENDING.lock().unwrap() = Some(Pending {
                stage,
                restart: self.restart,
                busy: tr("다른 Flash 창을 모두 닫은 뒤 다시 시도하세요."),
                failed: tr("업데이트를 설치하지 못했습니다. 기존 버전을 유지합니다."),
            });
        }
    }
}

fn alert(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            wide("TB371FC Flash").as_ptr(),
            MB_ICONWARNING,
        );
    }
}
pub fn finish() {
    let Some(p) = PENDING.lock().unwrap().take() else {
        return;
    };
    let home = home();
    let program = home.join(EXE);
    let mut updated = false;
    match lease(&home, true) {
        None if p.restart => alert(&p.busy),
        None => {} // the last window to close installs it
        Some(_guard) => match apply(p.stage.dir.path(), &home) {
            Ok(_) => updated = true,
            Err(e) => alert(&format!("{}\n\n{e}", p.failed)),
        },
    }
    drop(p.stage);
    if p.restart {
        let mut c = cmd(program);
        if updated {
            c.arg("--updated");
        }
        let _ = c.spawn();
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
