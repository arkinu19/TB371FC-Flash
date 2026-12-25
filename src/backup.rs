//! Whole-device backup and restore over 9008.
//!
//! A backup holds every partition the loader can read, one file per GiB at most,
//! and a list with sizes and SHA-256. Parts that read as zero take no room on
//! drives with sparse files. A restore writes back only the system, the
//! apps and the user data. Calibration, lock state, partition tables and signed
//! boot firmware are never written. If that firmware is no longer what the backup
//! was made with, a person has to agree first.
mod sparse;
use super::*;
use force_layout::Parts;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    BROWSEINFOW,
};

pub const READY: bool = true;

const SECTOR: u64 = 4096;
const CHUNK: u64 = 1 << 18; // One GiB, so that FAT32 disks and retries stay practical.
const BATCH: u64 = 8 * CHUNK; // Sectors handed to one loader call.
const MANIFEST: &str = "backup_manifest.json";
const FORMAT: &str = "TB371FC-Backup";
const NEEDED: [u8; 2] = [0, 4];
const EXTRA: [u8; 4] = [1, 2, 3, 5];
/// The 128 GB model with every partition, for drives without sparse files.
const WHOLE: u64 = 119 * G;
/// The system partitions and one loader call. How much more the user data takes
/// is only known while it is read, so the job checks the space before each call.
const START: u64 = 24 * G;
/// Also holds the trace the loader writes, about 230 MiB for one call.
const MARGIN: u64 = 512 * 1024 * 1024;

type Parse = fn(&[u8], u8) -> std::result::Result<Parts, String>;
type Tables = Vec<(u8, Vec<u8>, Parts)>;

#[derive(Clone, Debug)]
pub struct Info {
    pub created: String,
    pub bytes: u64,
    /// What the files take on this drive.
    pub disk: u64,
}

/// Whether the drive of `dir` can leave the empty parts out.
pub fn compact(dir: &Path) -> bool {
    sparse::supported(dir)
}
/// The space a backup into `dir` needs before it may start.
pub fn least(dir: &Path) -> u64 {
    if compact(dir) { START } else { WHOLE }
}
fn used(dir: &Path) -> u64 {
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    files.map(|e| sparse::on_disk(&e.path())).sum()
}

/// Free bytes for this user on the volume that holds `dir`.
pub fn free(dir: &Path) -> Option<u64> {
    let near = dir.ancestors().find(|p| p.is_dir())?;
    let path: Vec<u16> = near.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: path is NUL terminated. Only the first optional output is requested.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

/// The Windows folder picker. None when it is closed without a choice.
pub fn pick_folder() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut name = [0u16; 260];
    // SAFETY: a zeroed BROWSEINFOW is valid, name holds MAX_PATH characters and
    // the returned list is released with the allocator the shell documents.
    unsafe {
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.pszDisplayName = name.as_mut_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListW(list, name.as_mut_ptr());
        windows_sys::Win32::System::Com::CoTaskMemFree(list.cast());
        if ok == 0 {
            return None;
        }
    }
    let end = name.iter().position(|&c| c == 0)?;
    (end > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&name[..end])))
}

/// One file of a backup and the sectors it holds.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    file: String,
    label: String,
    lun: u8,
    start: u64,
    sectors: u64,
}
impl Piece {
    fn bytes(&self) -> u64 {
        self.sectors * SECTOR
    }
}
fn gpt_piece(lun: u8) -> Piece {
    Piece {
        file: format!("gpt{lun}.bin"),
        label: "gpt".into(),
        lun,
        start: 0,
        sectors: 6,
    }
}
fn pieces(lun: u8, parts: &Parts) -> Vec<Piece> {
    let mut rows: Vec<_> = parts.iter().map(|(name, &(s, n, _))| (s, n, name)).collect();
    rows.sort_unstable();
    let mut out = Vec::new();
    for (row, (start, sectors, name)) in rows.into_iter().enumerate() {
        let safe: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        let mut done = 0;
        while done < sectors {
            let n = (sectors - done).min(CHUNK);
            out.push(Piece {
                file: format!("lun{lun}-{row:03}-{safe}-{:03}.bin", done / CHUNK),
                label: name.clone(),
                lun,
                start: start + done,
                sectors: n,
            });
            done += n;
        }
    }
    out
}
fn batches(all: &[Piece], most: u64) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut from, mut sum) = (Vec::new(), 0, 0);
    for (i, piece) in all.iter().enumerate() {
        if i > from && sum + piece.sectors > most {
            out.push(from..i);
            (from, sum) = (i, 0);
        }
        sum += piece.sectors;
    }
    if from < all.len() {
        out.push(from..all.len());
    }
    out
}
fn total(all: &[Piece]) -> u64 {
    all.iter().map(Piece::bytes).sum()
}

/// What a restore does with a partition.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// Written back.
    Write,
    /// Signed boot firmware. Never written. Another version needs a yes.
    Same,
    /// Unique to the tablet, or not needed. Never touched.
    Keep,
}
fn role(lun: u8, label: &str) -> Role {
    let base = label
        .strip_suffix("_a")
        .or_else(|| label.strip_suffix("_b"))
        .unwrap_or(label);
    match (lun, base) {
        (
            0,
            "misc" | "super" | "frp" | "recovery" | "vbmeta_system" | "metadata"
            | "vm-system" | "userdata",
        ) => Role::Write,
        (
            4,
            "modem" | "bluetooth" | "dsp" | "boot" | "vendor_boot" | "init_boot" | "vbmeta"
            | "dtbo" | "mdtp" | "vm-linux",
        ) => Role::Write,
        (
            4,
            "abl" | "tz" | "hyp" | "keymaster" | "aop" | "devcfg" | "cmnlib" | "cmnlib64"
            | "qupfw" | "uefisecapp" | "featenabler" | "imagefv",
        ) if label.ends_with("_a") => Role::Same,
        _ => Role::Keep,
    }
}
const MUST: [&str; 6] = ["super", "metadata", "userdata", "boot_a", "vbmeta_a", "dtbo_a"];

fn xml(rows: &[Piece], write: bool) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<data>\n");
    for p in rows {
        let tag = if write {
            format!(
                r#"program label="{}" file_sector_offset="0" sparse="false" partofsingleimage="false" readbackverify="false""#,
                p.label
            )
        } else {
            "read".to_owned()
        };
        out.push_str(&format!(
            "  <{tag} filename=\"{}\" SECTOR_SIZE_IN_BYTES=\"4096\" physical_partition_number=\"{}\" start_sector=\"{}\" num_partition_sectors=\"{}\" />\n",
            p.file, p.lun, p.start, p.sectors
        ));
    }
    out.push_str("</data>\n");
    out
}

/// The tablet, or a stand-in for the tests.
trait Wire {
    fn send(
        &self,
        dir: &Path,
        rows: &[Piece],
        write: bool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<()>;
    /// Sectors for one call.
    fn batch(&self) -> u64 {
        BATCH
    }
}
struct Edl<'a> {
    tools: &'a Path,
    target: &'a edl::Target,
    ctl: &'a prewrite::Control,
}
impl Wire for Edl<'_> {
    fn send(
        &self,
        dir: &Path,
        rows: &[Piece],
        write: bool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<()> {
        let (list, log) = (dir.join("transfer.xml"), dir.join("transfer.log"));
        let _ = fs::remove_file(&log);
        let text = xml(rows, write);
        if write {
            guard::list(&text, &|_| None)?;
        }
        fs::write(&list, text)?;
        let mut command = cmd(self.tools.join("fh_loader.exe"));
        command
            .current_dir(dir)
            .arg(format!(r"--port=\\.\{}", self.target.port))
            .args([
                "--memoryname=ufs",
                "--noprompt",
                "--zlpawarehost=1",
                "--sendxml=transfer.xml",
                "--search_path=.",
                "--showpercentagecomplete",
            ]);
        edl::recheck(self.target)?;
        let (sender, receiver) = mpsc::channel::<(f32, String)>();
        let (ctl, path) = (self.ctl, log.clone());
        let result = thread::scope(|scope| {
            let job = scope.spawn(move || {
                let done = if write {
                    transfer_watch::write(&mut command, &path, &sender)
                } else {
                    ctl.run(prewrite::Phase::Read, || {
                        transfer_watch::monitor_transfer(&mut command, &path, &sender, Some(ctl))
                    })
                };
                drop(sender);
                done.map_err(|e| e.to_string())
            });
            follow(&receiver, write, dir, rows, progress);
            job.join().unwrap_or_else(|_| Err("Loader thread".into()))
        });
        if let Err(e) = &result {
            // The loader ran on another thread, which has no diagnostic log.
            diagnostics::event(&format!("tool_result={}", diagnostics::scrub(e)));
            if !self.ctl.cancelled() {
                diagnostics::tool_file("fh_loader", None, &log);
            }
        }
        let result = result.map_err(|e| format!("{e}{}", complaint(&log)));
        for name in ["transfer.xml", "transfer.log", "port_trace.txt"] {
            let _ = fs::remove_file(dir.join(name));
        }
        Ok(result?)
    }
}
/// Pass the progress on until the loader is done. It names a percentage while it
/// writes. While it reads it says nothing useful, so the files are measured.
fn follow(
    receiver: &Receiver<(f32, String)>,
    write: bool,
    dir: &Path,
    rows: &[Piece],
    progress: &mut dyn FnMut(f32),
) {
    let all = total(rows).max(1);
    let mut most = 0;
    loop {
        match receiver.recv_timeout(Duration::from_millis(500)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Ok((p, _)) if write => progress(((p - 0.1) / 0.89).clamp(0., 1.)),
            _ if write => {}
            _ => {
                let size = |p: &Piece| fs::metadata(dir.join(&p.file)).map_or(0, |m| m.len());
                let now = rows.iter().map(|p| size(p).min(p.bytes())).sum();
                if now > most {
                    most = now;
                    progress((now as f64 / all as f64) as f32);
                }
            }
        }
    }
}
/// The last error the loader printed. The log itself goes away with the folder.
fn complaint(log: &Path) -> String {
    let text = fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    text.lines()
        .rev()
        .find(|l| l.contains("ERROR") || l.contains("NAK"))
        .map(|l| format!(" \u{b7} {}", l.trim().chars().take(160).collect::<String>()))
        .unwrap_or_default()
}

struct Say<'a> {
    tx: &'a Tx,
    lang: usize,
}
impl Say<'_> {
    fn at(&self, p: f32, key: &'static str, with: &[&str]) {
        note(self.tx, p, linear::fill(self.lang, key, with));
    }
    fn amount(&self, p: f32, key: &'static str, done: u64, all: u64) {
        self.at(p, key, &[&gib(done), &gib(all)]);
    }
    fn stop(&self, key: &'static str, with: &[&str]) -> Box<dyn std::error::Error> {
        linear::fill(self.lang, key, with).into()
    }
}
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / G as f64)
}

/// Read some pieces into `dir` and check that every file came whole.
fn fetch(wire: &dyn Wire, dir: &Path, rows: &[Piece], progress: &mut dyn FnMut(f32)) -> Result<()> {
    wire.send(dir, rows, false, progress)?;
    for p in rows {
        if fs::metadata(dir.join(&p.file))?.len() != p.bytes() {
            return Err(format!("EDL size mismatch \u{b7} {}", p.label).into());
        }
    }
    Ok(())
}
fn sha(
    path: &Path,
    bytes: u64,
    stop: &dyn Fn() -> bool,
    seen: &mut dyn FnMut(u64),
) -> Result<String> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() != bytes {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    let (mut hash, mut buf) = (Sha256::new(), vec![0; 1 << 20]);
    loop {
        if stop() {
            return Err("Cancelled".into());
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(format!("{:x}", hash.finalize()));
        }
        hash.update(&buf[..n]);
        seen(n as u64);
    }
}
/// The serial that the bootloader keeps in `devinfo`. The rest of that area
/// holds the lock state, which may change between a backup and its restore.
fn serial(devinfo: &[u8]) -> Option<&str> {
    let field = devinfo.strip_prefix(b"ANDROID-BOOT!")?.get(3487..3551)?;
    let end = field.iter().position(|b| *b == 0)?;
    let text = std::str::from_utf8(&field[..end]).ok()?;
    let real = (6..=32).contains(&end)
        && text.bytes().all(|b| b.is_ascii_alphanumeric())
        && text.bytes().any(|b| b != text.as_bytes()[0])
        && !["unknown", "0123456789ABCDEF"].iter().any(|t| text.eq_ignore_ascii_case(t));
    real.then_some(text)
}
fn devinfo(parts: &Parts) -> Option<Piece> {
    pieces(4, parts).into_iter().find(|p| p.label == "devinfo" && p.sectors == 1)
}
fn slot_a(parts: &Parts) -> bool {
    matches!(parts.get("boot_a"), Some((_, _, f)) if f & 0x84 == 4)
        && matches!(parts.get("boot_b"), Some((_, _, f)) if f & 4 == 0)
}
fn same_layout(a: &Parts, b: &Parts) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(name, x)| b.get(name).is_some_and(|y| (x.0, x.1) == (y.0, y.1)))
}

fn save(
    wire: &dyn Wire,
    parse: Parse,
    dir: &Path,
    space: &dyn Fn() -> Option<u64>,
    ctl: &prewrite::Control,
    say: &Say<'_>,
) -> Result<u64> {
    diagnostics::event("stage=backup_layout");
    say.at(0.07, "@sb_layout", &[]);
    let mut tables: Tables = Vec::new();
    fetch(wire, dir, &NEEDED.map(gpt_piece), &mut |_| {})?;
    for lun in NEEDED {
        let data = fs::read(dir.join(gpt_piece(lun).file))?;
        let parts = parse(&data, lun)?;
        tables.push((lun, data, parts));
    }
    if !slot_a(&tables[1].2) {
        return Err(say.stop("@se_slot", &[]));
    }
    // Without a serial nobody could prove later whose backup this is.
    let known = tempfile::Builder::new().prefix("check-").tempdir_in(dir)?;
    let own = devinfo(&tables[1].2).ok_or_else(|| say.stop("@se_serial", &[]))?;
    fetch(wire, known.path(), std::slice::from_ref(&own), &mut |_| {})?;
    if serial(&fs::read(known.path().join(&own.file))?).is_none() {
        return Err(say.stop("@se_serial", &[]));
    }
    drop(known);
    // The small units hold calibration and boot firmware. A restore never writes
    // them, so a tablet that does not offer one still gets its backup.
    for lun in EXTRA {
        let piece = gpt_piece(lun);
        let read = fetch(wire, dir, std::slice::from_ref(&piece), &mut |_| {});
        if ctl.cancelled() {
            read?;
        }
        let data = fs::read(dir.join(&piece.file)).unwrap_or_default();
        match parse(&data, lun) {
            Ok(parts) => tables.push((lun, data, parts)),
            Err(_) => {
                diagnostics::event(&format!("backup_skipped_lun={lun}"));
                let _ = fs::remove_file(dir.join(&piece.file));
            }
        }
    }
    let gpts: Vec<_> = tables.iter().map(|t| gpt_piece(t.0)).collect();
    let all: Vec<_> = tables.iter().flat_map(|t| pieces(t.0, &t.2)).collect();
    let bytes = total(&all);
    let runs = batches(&all, wire.batch());
    let fits = |size: u64| space().is_none_or(|free| free >= size + MARGIN);
    let compact = sparse::supported(dir);
    let short = || {
        let key = if compact { "@se_space_most" } else { "@se_space" };
        say.stop(key, &[&gib(bytes + MARGIN)])
    };
    let largest = runs.iter().map(|r| total(&all[r.clone()])).max().unwrap_or(0);
    if !fits(if compact { largest } else { bytes }) {
        return Err(short());
    }

    diagnostics::event("stage=backup_read");
    say.amount(0.08, "@sb_read", 0, bytes);
    let (sender, receiver) = mpsc::channel::<Piece>();
    let (finished, ready) = mpsc::channel::<()>();
    let hashes = thread::scope(|scope| -> Result<Vec<(Piece, String)>> {
        // Hash and shrink what is on the disk while the next pieces arrive.
        let hasher = scope.spawn(move || {
            let mut out = Vec::new();
            for p in receiver {
                match sparse::shrink(&dir.join(&p.file), p.bytes(), &|| ctl.cancelled()) {
                    Ok(h) => {
                        out.push((p, h));
                        let _ = finished.send(());
                    }
                    Err(e) => return Err(format!("{} \u{b7} {e}", p.file)),
                }
            }
            Ok(out)
        });
        let mut read = 0;
        let mut trouble = None;
        let (mut waiting, mut tries) = (0, 0);
        'read: for range in runs {
            let rows = &all[range];
            let size = total(rows);
            // The next pieces arrive at full size. Wait for the earlier ones to
            // shrink when the drive is nearly full.
            while !fits(size) {
                if waiting > 0 {
                    if ready.recv().is_err() {
                        break 'read; // The hasher failed. Its error comes below.
                    }
                    waiting -= 1;
                } else if tries < 10 && !ctl.cancelled() {
                    // Windows may take a moment to hand the space back.
                    tries += 1;
                    thread::sleep(Duration::from_millis(200));
                } else {
                    trouble = Some(short());
                    break 'read;
                }
            }
            tries = 0;
            let result = fetch(wire, dir, rows, &mut |f| {
                let now = read + (size as f64 * f as f64) as u64;
                say.amount(0.08 + 0.87 * now as f32 / bytes as f32, "@sb_read", now, bytes);
            });
            if let Err(e) = result {
                trouble = Some(e);
                break;
            }
            read += size;
            waiting += rows.len();
            // A closed channel means the hasher failed. Its error comes below.
            if rows.iter().any(|p| sender.send(p.clone()).is_err()) {
                break;
            }
        }
        drop(sender);
        if trouble.is_none() {
            say.at(0.96, "@sb_hash", &[]);
        }
        let hashed = hasher.join().unwrap_or_else(|_| Err("Hash thread".into()));
        match trouble {
            Some(e) => Err(e),
            None => Ok(hashed?),
        }
    })?;

    diagnostics::event("stage=backup_verify");
    say.at(0.97, "@sb_hash", &[]);
    let again = tempfile::Builder::new().prefix("check-").tempdir_in(dir)?;
    fetch(wire, again.path(), &gpts, &mut |_| {})?;
    for (lun, data, _) in &tables {
        if &fs::read(again.path().join(gpt_piece(*lun).file))? != data {
            return Err(say.stop("@se_layout", &[]));
        }
    }
    drop(again);
    let mut files = Vec::new();
    for p in &gpts {
        let hash = sha(&dir.join(&p.file), p.bytes(), &|| false, &mut |_| {})?;
        files.push((p.clone(), hash));
    }
    files.extend(hashes);
    let rows: Vec<_> = files
        .iter()
        .map(|(p, h)| serde_json::json!({"file": p.file, "bytes": p.bytes(), "sha256": h}))
        .collect();
    let manifest = serde_json::json!({
        "format": FORMAT, "version": 1, "app": env!("CARGO_PKG_VERSION"),
        "created": clock("-"), "bytes": bytes, "files": rows,
    });
    let (part, path) = (dir.join("backup_manifest.partial"), dir.join(MANIFEST));
    let mut file = File::create_new(&part)?;
    io::Write::write_all(&mut file, serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(part, path)?;
    Ok(bytes)
}

struct Saved {
    info: Info,
    tables: Tables,
    files: Vec<(Piece, String)>,
    /// The tablet it came from. Never shown or logged.
    serial: String,
    devinfo: Piece,
}
impl Saved {
    fn hash(&self, piece: &Piece) -> Option<&str> {
        self.files.iter().find(|(p, _)| p == piece).map(|(_, h)| h.as_str())
    }
}
/// Read a backup folder. The names come from the partition tables, never from
/// the list, so an edited list cannot point anywhere else.
fn load(dir: &Path, parse: Parse, say: &Say<'_>) -> Result<Saved> {
    let bad = || say.stop("@saved_bad", &[]);
    let text = fs::read(dir.join(MANIFEST)).map_err(|_| bad())?;
    let v: Value = serde_json::from_slice(&text).map_err(|_| bad())?;
    if v["format"] != FORMAT || v["version"] != 1 {
        return Err(bad());
    }
    let rows = v["files"].as_array().ok_or_else(bad)?;
    let find = |p: &Piece| -> Result<(Piece, String)> {
        let missing = || say.stop("@se_file", &[&p.file]);
        let row = rows.iter().find(|r| r["file"] == p.file.as_str()).ok_or_else(missing)?;
        let hash = row["sha256"].as_str().filter(|h| h.len() == 64).ok_or_else(missing)?;
        let size = fs::metadata(dir.join(&p.file)).map(|m| m.len()).unwrap_or(0);
        if row["bytes"] != p.bytes() || size != p.bytes() {
            return Err(missing());
        }
        Ok((p.clone(), hash.to_owned()))
    };
    let (mut tables, mut files) = (Tables::new(), Vec::new());
    for lun in NEEDED.into_iter().chain(EXTRA) {
        let p = gpt_piece(lun);
        if EXTRA.contains(&lun) && !rows.iter().any(|r| r["file"] == p.file.as_str()) {
            continue;
        }
        let (p, expected) = find(&p)?;
        let data = fs::read(dir.join(&p.file))?;
        if format!("{:x}", Sha256::digest(&data)) != expected {
            return Err(say.stop("@se_file", &[&p.file]));
        }
        let parts = parse(&data, lun).map_err(|_| bad())?;
        files.push((p, expected));
        for p in pieces(lun, &parts) {
            files.push(find(&p)?);
        }
        tables.push((lun, data, parts));
    }
    let whole = MUST.iter().all(|m| tables.iter().any(|t| t.2.contains_key(*m)));
    if files.len() != rows.len() || !whole {
        return Err(bad());
    }
    let own = tables.iter().find(|t| t.0 == 4).and_then(|t| devinfo(&t.2)).ok_or_else(bad)?;
    let data = fs::read(dir.join(&own.file))?;
    let sum = format!("{:x}", Sha256::digest(&data));
    if !files.iter().any(|(p, h)| *p == own && *h == sum) {
        return Err(say.stop("@se_file", &[&own.file]));
    }
    let serial = serial(&data).ok_or_else(|| say.stop("@se_unknown", &[]))?.to_owned();
    Ok(Saved {
        info: Info {
            created: v["created"].as_str().unwrap_or("").chars().take(20).collect(),
            bytes: files.iter().map(|(p, _)| p.bytes()).sum(),
            disk: used(dir),
        },
        tables,
        files,
        serial,
        devinfo: own,
    })
}
/// A quick look at a chosen folder: the list and the sizes, not the contents.
pub fn inspect(dir: &Path, lang: usize) -> std::result::Result<Info, String> {
    let (tx, _) = mpsc::channel();
    load(dir, force_layout::table, &Say { tx: &tx, lang })
        .map(|s| s.info)
        .map_err(|e| e.to_string())
}
#[cfg(test)]
thread_local! {
    pub static USUAL: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
/// Where backups are kept unless another folder is chosen. It may not exist yet.
pub fn usual() -> Option<PathBuf> {
    #[cfg(test)]
    return USUAL.with_borrow(Clone::clone);
    #[cfg(not(test))]
    std::env::home_dir().filter(|p| p.is_absolute()).map(|p| p.join("TB371FC_Backups"))
}
/// The newest backup in the usual folder.
pub fn latest() -> Option<PathBuf> {
    let dir = usual()?;
    let found = find(dir.clone());
    (found != dir || ours(&dir)).then_some(found)
}
/// Other tools keep a list of the same name, but not of the same kind.
fn ours(dir: &Path) -> bool {
    let list = fs::read(dir.join(MANIFEST)).ok();
    list.and_then(|t| serde_json::from_slice::<Value>(&t).ok()).is_some_and(|v| v["format"] == FORMAT)
}
/// The backup in `dir`, or the newest one right below it.
pub fn find(dir: PathBuf) -> PathBuf {
    if dir.join(MANIFEST).is_file() {
        return dir;
    }
    let below = fs::read_dir(&dir).into_iter().flatten().flatten();
    below
        .map(|e| e.path())
        .filter(|p| ours(p))
        .max_by_key(|p| p.file_name().map(|n| n.to_os_string()))
        .unwrap_or(dir)
}
/// Changes when the folder or its list changes, so an old check is not reused.
pub fn key(dir: &Path) -> String {
    let time = fs::metadata(dir.join(MANIFEST)).and_then(|m| m.modified()).ok();
    format!("{}|{time:?}", dir.display())
}
fn check_files(
    dir: &Path,
    rows: &[&(Piece, String)],
    ctl: &prewrite::Control,
    say: &Say<'_>,
) -> Result<()> {
    let all: u64 = rows.iter().map(|(p, _)| p.bytes()).sum();
    ctl.run(prewrite::Phase::Check, || {
        let (mut done, mut shown) = (0, 0);
        for (p, expected) in rows {
            let got = sha(&dir.join(&p.file), p.bytes(), &|| ctl.cancelled(), &mut |n| {
                done += n;
                if done == all || done - shown > 64 << 20 {
                    shown = done;
                    let part = (done as f64 / all.max(1) as f64) as f32;
                    say.amount(0.99 * part, "@sb_check", done, all);
                }
            });
            if ctl.cancelled() {
                return Err("Cancelled".into());
            }
            if got.ok().as_ref() != Some(expected) {
                return Err(say.stop("@se_file", &[&p.file]));
            }
        }
        Ok(())
    })
}

fn restore(
    wire: &dyn Wire,
    parse: Parse,
    dir: &Path,
    ctl: &prewrite::Control,
    say: &Say<'_>,
    agree: &dyn Fn(&[&str]) -> Result<bool>,
) -> Result<()> {
    diagnostics::event("stage=backup_layout");
    let saved = load(dir, parse, say)?;
    let of = |wanted: Role| -> Vec<&(Piece, String)> {
        saved
            .files
            .iter()
            .filter(|(p, _)| p.label != "gpt" && role(p.lun, &p.label) == wanted)
            .collect()
    };
    let big = |p: &Piece| matches!(p.label.as_str(), "super" | "userdata");
    let mut writes = of(Role::Write);
    // A pending recovery command would run again after the restart.
    writes.retain(|(p, _)| {
        p.label != "misc"
            || fs::read(dir.join(&p.file)).is_ok_and(|d| d.iter().take(2048).all(|b| *b == 0))
    });
    // A restore starts only after the whole backup was hashed (`Job::Inspect`),
    // so here the tablet does not wait for the same files again.
    let small: Vec<_> = writes.iter().copied().filter(|(p, _)| !big(p)).collect();

    say.at(0.07, "@sb_compare", &[]);
    let now = tempfile::Builder::new().prefix("now-").tempdir_in(dir)?;
    fetch(wire, now.path(), &NEEDED.map(gpt_piece), &mut |_| {})?;
    let mut tables = Vec::new();
    for lun in NEEDED {
        tables.push(parse(&fs::read(now.path().join(gpt_piece(lun).file))?, lun)?);
    }
    let kept = |lun: u8| saved.tables.iter().find(|t| t.0 == lun).map(|t| &t.2);
    if !NEEDED
        .iter()
        .zip(&tables)
        .all(|(lun, parts)| kept(*lun).is_some_and(|old| same_layout(old, parts)))
    {
        return Err(say.stop("@se_layout", &[]));
    }
    if !slot_a(&tables[1]) {
        return Err(say.stop("@se_slot", &[]));
    }
    let mut look: Vec<Piece> = of(Role::Same).into_iter().map(|(p, _)| p.clone()).collect();
    look.push(saved.devinfo.clone());
    fetch(wire, now.path(), &look, &mut |_| {})?;
    // Only the serial stored in the connected tablet itself counts. No answer
    // is not a yes.
    let data = fs::read(now.path().join(&saved.devinfo.file))?;
    let same = serial(&data).map(|s| s == saved.serial);
    diagnostics::event(&format!("backup_same_tablet={same:?}"));
    match same {
        Some(true) => {}
        Some(false) => return Err(say.stop("@se_other", &[])),
        None => return Err(say.stop("@se_unknown", &[])),
    }
    let mut other = Vec::new();
    for (p, expected) in of(Role::Same) {
        let got = sha(&now.path().join(&p.file), p.bytes(), &|| false, &mut |_| {})?;
        if &got != expected {
            other.push(p.label.as_str());
        }
    }
    drop(now);
    if !other.is_empty() {
        let list = other.join(", ");
        diagnostics::event(&format!("backup_other_firmware={list}"));
        say.at(0.08, "@sb_firmware", &[]);
        let yes = agree(&other)?;
        diagnostics::event(&format!("backup_other_firmware_accepted={yes}"));
        if !yes {
            return Err(say.stop("@se_firmware", &[&list]));
        }
    }

    let rows: Vec<Piece> = writes.iter().map(|(p, _)| p.clone()).collect();
    for p in &rows {
        if fs::metadata(dir.join(&p.file))?.len() != p.bytes() {
            return Err(say.stop("@se_file", &[&p.file]));
        }
    }
    // Last chance to stop. From here on the writes run to the end.
    ctl.run(prewrite::Phase::Read, || Ok(()))?;
    let bytes = total(&rows);
    diagnostics::event("stage=backup_write");
    say.amount(0.09, "@sb_write", 0, bytes);
    let mut done = 0;
    for range in batches(&rows, wire.batch()) {
        let part = &rows[range];
        let size = total(part);
        wire.send(dir, part, true, &mut |f| {
            let now = done + (size as f64 * f as f64) as u64;
            say.amount(0.09 + 0.85 * now as f32 / bytes as f32, "@sb_write", now, bytes);
        })?;
        done += size;
    }
    diagnostics::event("stage=backup_verify");
    say.at(0.95, "@sb_verify", &[]);
    let after = tempfile::Builder::new().prefix("after-").tempdir_in(dir)?;
    let rows: Vec<Piece> = small.iter().map(|(p, _)| p.clone()).collect();
    fetch(wire, after.path(), &rows, &mut |_| {})?;
    for p in &rows {
        let got = sha(&after.path().join(&p.file), p.bytes(), &|| false, &mut |_| {})?;
        if Some(got.as_str()) != saved.hash(p) {
            return Err(say.stop("@se_verify", &[&p.label]));
        }
    }
    Ok(())
}

/// Local time for names and lists: 2026-12-24 15:30 with `mark` in the date.
fn clock(mark: &str) -> String {
    // SAFETY: a zeroed SYSTEMTIME is valid and GetLocalTime only fills it.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    format!(
        "{:04}{mark}{:02}{mark}{:02} {:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
    )
}
/// Keeps the PC awake while a long transfer runs on this thread.
struct Awake;
impl Awake {
    fn hold() -> Self {
        use windows_sys::Win32::System::Power::*;
        // SAFETY: only sets a flag of the current thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Power::*;
        // SAFETY: clears the flag set in `hold`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
/// Remove a backup that was not finished. Only files with our own names.
fn discard(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = (name.ends_with(".bin") && (name.starts_with("lun") || name.starts_with("gpt")))
            || matches!(
                name.as_str(),
                "transfer.xml" | "transfer.log" | "port_trace.txt" | "backup_manifest.partial"
            );
        if ours {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

pub fn run_job(
    job: linear::Job,
    folder: &Path,
    lang: usize,
    tx: &Tx,
    prompts: &Sender<manual_port::Prompt>,
    ctl: &prewrite::Control,
) -> Result<String> {
    let say = Say { tx, lang };
    let _awake = Awake::hold();
    if job == linear::Job::Inspect {
        let saved = load(folder, force_layout::table, &say)?;
        let rows: Vec<_> = saved.files.iter().collect();
        check_files(folder, &rows, ctl, &say)?;
        return Ok(linear::fill(lang, "@saved_ok", &[]));
    }
    let saving = job == linear::Job::Save;
    if !saving {
        load(folder, force_layout::table, &say)?;
    }
    let profile = serde_json::json!({"kind": "backup"});
    diagnostics::event("stage=initial_usb_check");
    let session = flash_session::Plan::capture("backup")?;
    let manual = !matches!(session, flash_session::Plan::Automatic(..));
    let work = tempfile::tempdir()?;
    let root = work.path();
    installed_tools(root)?;
    let tools = root.join("tools");
    diagnostics::event("stage=connect");
    let (target, _, late) = session.connect(&profile, tx, None, ctl)?;
    if manual || late {
        diagnostics::event("stage=manual_9008_confirmation");
        manual_port::confirm(prompts, &target, tx)?;
    }
    let port = format!(r"\\.\{}", target.port);
    flash_session::before_transfer(&target)?;
    diagnostics::event("stage=sahara");
    say.at(0.05, "@sb_loader", &[]);
    transfer_watch::sahara(
        cmd(tools.join("QSaharaServer.exe")).current_dir(root).args([
            "-p",
            &port,
            "-s",
            &format!("13:{}", Path::new("tools").join(LOADER).display()),
        ]),
        tx,
        ctl,
    )?;
    thread::sleep(Duration::from_secs(2));
    let wire = Edl {
        tools: &tools,
        target: &target,
        ctl,
    };
    if !saving {
        let agree = |parts: &[&str]| manual_port::confirm_firmware(prompts, &target, parts, lang);
        if let Err(e) = restore(&wire, force_layout::table, folder, ctl, &say, &agree) {
            // Nothing was written yet: let the tablet start again as it was.
            let wrote = diagnostics::seen().iter().any(|s| s == "stage=backup_write");
            if !wrote && !ctl.cancelled() {
                let _ = slot_mark::reset(&tools, &target, root);
            }
            return Err(e);
        }
        slot_mark::complete(&tools, &target, root, folder, tx)?;
        return Ok(linear::fill(lang, "@sb_restored", &[]));
    }
    let name = format!("{FORMAT}-{}", clock("").replace(' ', "-").replace(':', ""));
    let dir = folder.join(name);
    fs::create_dir_all(folder)?; // The usual folder is made with the first backup.
    fs::create_dir(&dir)?;
    let result = save(
        &wire,
        force_layout::table,
        &dir,
        &|| free(&dir),
        ctl,
        &say,
    );
    if result.is_err() {
        discard(&dir);
    }
    let mut restarted = true;
    if result.is_ok() || !ctl.cancelled() {
        diagnostics::event("stage=reset");
        say.at(0.99, "@sb_reboot", &[]);
        restarted = slot_mark::reset(&tools, &target, root).is_ok();
    }
    let place = dir.display().to_string();
    let mut done = linear::fill(lang, "@sb_saved", &[&gib(result?), &gib(used(&dir)), &place]);
    if !restarted {
        done = format!("{done} {}", linear::fill(lang, "@sb_no_reset", &[]));
    }
    Ok(done)
}

#[cfg(test)]
mod tests;
