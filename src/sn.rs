//! Lenovo's tablet workflow: https://www.zui.com/iunlock (Lenovo 平板).
//! Only the bootloader may validate the owner's token. The PC checks identity
//! of the selected file, not signature, ownership, eligibility or unlock state.
use super::*;
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    fs::{MetadataExt, OpenOptionsExt},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    },
    UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow},
};

pub const PORTAL: &str = "https://www.zui.com/iunlock";
const NAME: &str = "sn.img";
const MAX: u64 = 16 * 1024 * 1024; // Conservative local input limit, not a vendor token specification.

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Guide,
    Request,
    Choose,
    Ready,
    Verify,
    Missing,
    Backup,
    BadFile,
    Target,
    Wrong,
    Locked,
    Permission,
    Upload,
    Unconfirmed,
    Accepted,
    Changed,
    Wait,
    Reading,
    Transferring,
    Requesting,
    Retry,
    Many,
    Policy,
}
impl Message {
    pub fn label(self, lang: usize) -> &'static str {
        let line = include_str!("sn_labels.txt")
            .lines()
            .nth(self as usize)
            .unwrap();
        line.split('|')
            .nth(lang)
            .unwrap_or_else(|| line.split('|').nth(1).unwrap())
    }
}
use Message::*;

#[derive(Default)]
pub struct Selection {
    token: Option<Token>,
    invalid: bool,
}
impl Selection {
    pub fn choose(&mut self) {
        *self = Self::default();
        // Do not scan local drives, store paths, or add this selection to Recent.
        let mut buf = vec![0u16; 32768];
        let filter: Vec<_> = "Lenovo (sn.img)\0sn.img\0\0".encode_utf16().collect();
        let title: Vec<_> = "Lenovo / TB371FC / sn.img\0".encode_utf16().collect();
        let mut dlg = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: unsafe { GetActiveWindow() },
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrTitle: title.as_ptr(),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_DONTADDTORECENT
                | OFN_HIDEREADONLY
                | OFN_EXPLORER
                | OFN_NODEREFERENCELINKS
                | OFN_NONETWORKBUTTON,
            ..Default::default()
        };
        // GetOpenFileNameW is modal and the referenced buffers outlive it.
        if unsafe { GetOpenFileNameW(&mut dlg) } == 0 {
            self.invalid = unsafe { CommDlgExtendedError() } != 0;
            return;
        }
        let n = buf.iter().position(|&v| v == 0).unwrap_or_default();
        let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
        self.token = Token::select(path).ok();
        self.invalid = self.token.is_none();
    }
    pub fn status(&self) -> Message {
        if self.invalid {
            BadFile
        } else if self.token.is_some() {
            Ready
        } else {
            Missing
        }
    }
    pub fn consent(&self, acknowledged: bool, word: &str) -> bool {
        self.token.is_some() && acknowledged && word.trim() == "UNLOCK"
    }
    pub fn take(&mut self) -> Option<Token> {
        self.token.take()
    }
}

pub struct Token {
    path: PathBuf, // volatile only, never formatted
    digest: [u8; 32],
}
type Checked<T> = std::result::Result<T, Message>;

fn regular(path: &Path) -> Checked<(fs::File, [u8; 32])> {
    use std::path::{Component, Prefix};
    if !path.is_absolute()
        || path.file_name().and_then(|s| s.to_str()) != Some(NAME)
        || path.as_os_str().encode_wide().count() >= 260
    {
        return Err(BadFile);
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(BadFile);
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(BadFile);
    };
    let drive = [letter as u16, 58, 92, 0];
    // DRIVE_REMOVABLE or DRIVE_FIXED, never network/UNC, aliases or reparse points.
    if !matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3) {
        return Err(BadFile);
    }
    for ancestor in path.ancestors().skip(1) {
        let attr = fs::symlink_metadata(ancestor).map_err(|_| BadFile)?;
        if !attr.is_dir() || attr.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(BadFile);
        }
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| BadFile)?;
    let attr = file.metadata().map_err(|_| BadFile)?;
    if !attr.is_file()
        || attr.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !(1..=MAX).contains(&attr.len())
    {
        return Err(BadFile);
    }
    let mut hasher = Sha256::new();
    if io::copy(&mut (&mut file).take(MAX + 1), &mut hasher).map_err(|_| BadFile)? != attr.len() {
        return Err(BadFile);
    }
    Ok((file, hasher.finalize().into()))
}
impl Token {
    fn select(path: PathBuf) -> Checked<Self> {
        let (_, digest) = regular(&path)?;
        Ok(Self { path, digest })
    }
    fn hold(&self) -> Checked<fs::File> {
        let (handle, digest) = regular(&self.path)?;
        if digest != self.digest {
            return Err(Changed);
        }
        Ok(handle)
    }
}

#[derive(Clone, Copy)]
enum Op<'a> {
    List,
    Product(&'a str),
    State(&'a str),
    Ability(&'a str),
    Transfer(&'a str, &'a Path),
    Authorize(&'a str),
}
fn fastboot(op: Op<'_>) -> Option<String> {
    let mut fb = tool("fastboot.exe");
    // Never route vendor output, transport IDs or file paths through run()/History.
    match op {
        Op::List => fb.arg("devices"),
        Op::Product(id) => fb.args(["-s", id, "getvar", "product"]),
        Op::State(id) => fb.args(["-s", id, "getvar", "unlocked"]),
        Op::Ability(id) => fb.args(["-s", id, "flashing", "get_unlock_ability"]),
        Op::Transfer(id, p) => fb.args(["-s", id, "flash", "unlock"]).arg(p),
        Op::Authorize(id) => fb.args(["-s", id, "oem", "unlock-go"]),
    };
    let out = fb.output().ok()?;
    if !out.status.success() || out.stdout.len() + out.stderr.len() > 16384 {
        return None;
    }
    Some(format!(
        "{}\n{}",
        std::str::from_utf8(&out.stdout).ok()?,
        std::str::from_utf8(&out.stderr).ok()?
    ))
}
pub(crate) fn clean(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    !s.is_empty()
        && !s.contains('\0')
        && ![
            "fail",
            "error",
            "denied",
            "reject",
            "invalid",
            "cannot",
            "not allow",
            "not support",
            "unknown",
            "incorrect",
            "mismatch",
            "refused",
            "not valid",
            "not match",
            "disallow",
            "forbidden",
            "waiting for",
            "bad token",
            "cancel",
            "not permitted",
            "not authorized",
        ]
        .iter()
        .any(|bad| l.contains(bad))
}
fn field(response: &str, key: &str, value: &str) -> bool {
    if !clean(response) {
        return false;
    }
    let mut found = false;
    for line in response.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let line = line.strip_prefix("(bootloader)").unwrap_or(line).trim();
        if summary(line) || ok(line) {
            continue;
        }
        let Some((name, val)) = line.split_once(':') else {
            return false;
        };
        if found || name.trim() != key || !val.trim().eq_ignore_ascii_case(value) {
            return false;
        }
        found = true;
    }
    found
}
// Conservative allowlist of affirmative platform-tools receipts; any other
// output, even with exit status zero, is not evidence of a successful write.
pub(crate) fn summary(line: &str) -> bool {
    let t = line.strip_prefix("Finished. ").unwrap_or(line);
    let Some(time) = t
        .strip_prefix("Total time:")
        .and_then(|x| x.trim().strip_suffix('s'))
    else {
        return false;
    };
    time.trim()
        .parse::<f32>()
        .is_ok_and(|v| v.is_finite() && v >= 0.)
}
pub(crate) fn ok(line: &str) -> bool {
    let Some(time) = line.trim().strip_prefix("OKAY") else {
        return false;
    };
    let time = time.trim();
    time.is_empty()
        || (time.starts_with('[')
            && time.ends_with(']')
            && time[1..time.len() - 1]
                .chars()
                .all(|c| c.is_ascii_digit() || " .s".contains(c)))
}
fn receipt(s: &str, transfer: bool) -> bool {
    if !clean(s) {
        return false;
    }
    let mut count = 0;
    for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if summary(line) {
            continue;
        }
        if transfer {
            let start = match count {
                0 => "Sending 'unlock'",
                1 => "Writing 'unlock'",
                _ => return false,
            };
            let Some(rest) = line.strip_prefix(start) else {
                return false;
            };
            let Some((prefix, time)) = rest.split_once("OKAY") else {
                return false;
            };
            if count == 0 {
                let n = prefix.trim();
                if !n.is_empty()
                    && !(n.starts_with('(')
                        && n.ends_with(" KB)")
                        && n[1..n.len() - 4].trim().parse::<u64>().is_ok())
                {
                    return false;
                }
            } else if !prefix.trim().is_empty() {
                return false;
            }
            if !ok(&format!("OKAY{time}")) {
                return false;
            }
        } else if !ok(line) {
            return false;
        }
        count += 1;
    }
    count == if transfer { 2 } else { 1 }
}

pub(crate) fn single(s: &str) -> Option<String> {
    let mut it = s.lines().filter(|v| !v.trim().is_empty());
    let mut fields = it.next()?.split_whitespace();
    let id = fields.next()?;
    if it.next().is_some()
        || fields.next() != Some("fastboot")
        || fields.next().is_some()
        || id.len() > 128
        || !id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"_-.".contains(&v))
        || !id.as_bytes()[0].is_ascii_alphanumeric()
    {
        return None;
    }
    Some(id.into())
}
// Same-session evidence for an alias is created ONLY by the owner's explicit
// USB 'reboot to Fastboot' click. The already-needed USB transport identifier
// never leaves the process except as the adb/fastboot selector. Never query
// the portal's serial, attempt to generate an ID, or persist any identifiers.
pub struct Link {
    digest: [u8; 32],
    time: std::time::Instant,
}
impl Link {
    fn bind(id: &str, vendor: &str) -> Checked<Self> {
        if !vendor.trim().eq_ignore_ascii_case("TB371FC") {
            return Err(Wrong);
        }
        if id.is_empty()
            || !id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"_-.".contains(&v))
            || id.to_ascii_lowercase().starts_with("emulator-")
            || id.chars().all(|c| c == '0')
        {
            return Err(Target);
        }
        Ok(Self {
            digest: Sha256::digest(id.as_bytes()).into(),
            time: std::time::Instant::now(),
        })
    }
    pub(crate) fn same_device(&self, id: &str) -> bool {
        let rhs: [u8; 32] = Sha256::digest(id.as_bytes()).into();
        rhs == self.digest
    }
    pub(crate) fn matches(&self, id: &str) -> bool {
        self.time.elapsed() < Duration::from_secs(600) && self.same_device(id)
    }
    #[cfg(test)]
    pub(crate) fn for_relock_test(id: &str, age: Duration) -> Self {
        let mut proof = Self::bind(id, "TB371FC").unwrap();
        proof.time -= age;
        proof
    }
}
pub fn reboot_for_fastboot(link: Sender<Link>) -> Checked<()> {
    let output = tool("adb.exe")
        .arg("devices")
        .output()
        .map_err(|_| Target)?;
    if !output.status.success() {
        return Err(Target);
    }
    let s = std::str::from_utf8(&output.stdout).map_err(|_| Target)?;
    let mut rows = s
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "List of devices attached");
    let mut cols = rows.next().ok_or(Target)?.split_whitespace();
    let id = cols.next().ok_or(Target)?;
    if cols.next() != Some("device") || cols.next().is_some() || rows.next().is_some() {
        return Err(Target);
    }
    let model = tool("adb.exe")
        .args(["-s", id, "shell", "getprop", "ro.product.vendor.device"])
        .output()
        .map_err(|_| Wrong)?;
    if !model.status.success() || !model.stderr.is_empty() {
        return Err(Wrong);
    }
    let proof = Link::bind(id, std::str::from_utf8(&model.stdout).map_err(|_| Wrong)?)?;
    let result = tool("adb.exe")
        .args(["-s", id, "reboot", "bootloader"])
        .output()
        .map_err(|_| Target)?;
    if !result.status.success() {
        return Err(Target);
    }
    link.send(proof).map_err(|_| Target)
}
fn matches_model(product: &str, id: &str, link: Option<&Link>) -> bool {
    // A generic platform codename is NEVER proof of the tablet model.
    if link.is_some_and(|proof| !proof.matches(id)) {
        return false;
    }
    field(product, "product", "TB371FC") || (link.is_some() && field(product, "product", "kona"))
}

fn validate<F: FnMut(Op<'_>) -> Option<String>>(
    run: &mut F,
    previous: Option<&str>,
    link: Option<&Link>,
) -> Checked<(String, bool)> {
    let id = run(Op::List).and_then(|s| single(&s)).ok_or(Target)?;
    if previous.is_some_and(|p| p != id) {
        return Err(Target);
    }
    let model = run(Op::Product(&id)).ok_or(Wrong)?;
    if !matches_model(&model, &id, link) {
        return Err(Wrong);
    }
    let exact = field(&model, "product", "TB371FC");
    if !run(Op::State(&id)).is_some_and(|s| field(&s, "unlocked", "no")) {
        return Err(Locked);
    }
    if !run(Op::Ability(&id)).is_some_and(|s| field(&s, "get_unlock_ability", "1")) {
        return Err(Permission);
    }
    if run(Op::List).and_then(|s| single(&s)).as_deref() != Some(id.as_str()) {
        return Err(Target);
    }
    Ok((id, exact))
}
fn workflow<F: FnMut(Op<'_>) -> Option<String>, N: FnMut(f32, Message)>(
    token: Token,
    link: Option<Link>,
    mut run: F,
    mut progress: N,
) -> Checked<Message> {
    progress(0.1, Reading);
    let _guard = token.hold()?;
    let (id, exact) = validate(&mut run, None, link.as_ref())?;
    progress(0.45, Transferring);
    if !run(Op::Transfer(&id, &token.path)).is_some_and(|s| receipt(&s, true)) {
        return Err(Upload);
    }
    let (same, current) = validate(&mut run, Some(&id), link.as_ref())?;
    if exact != current {
        return Err(Wrong);
    }
    progress(0.85, Requesting);
    if !run(Op::Authorize(&same)).is_some_and(|s| receipt(&s, false)) {
        return Err(Unconfirmed);
    }
    Ok(Accepted)
}
pub fn submit(token: Token, link: Option<Link>, tx: &Tx, lang: usize) {
    let r = workflow(token, link, fastboot, |n, m| {
        note(tx, n, m.label(lang).to_owned())
    });
    match r {
        Ok(msg) => note(tx, 1., msg.label(lang).to_owned()),
        Err(msg) => note(tx, -1., msg.label(lang).to_owned()),
    }
}

// The polling subsystem can return raw transport identifiers or OS errors.
// Keep only public connection categories before putting any text in the log.
pub fn display_devices(mut data: monitor::State, lang: usize) -> monitor::State {
    for (i, v) in data.iter_mut().enumerate().take(2) {
        *v = match v {
            Err(_) => Err("조회 실패".into()),
            Ok(s) if s.is_empty() => Ok(String::new()),
            Ok(s) if s.contains(", ") => Ok(format!("USB, {}", Many.label(lang))),
            Ok(s) if i == 0 && matches!(s.as_str(), "Offline" | "승인 필요" | "TB371FC") => {
                Ok(s.clone())
            }
            _ => Ok(Wait.label(lang).into()),
        };
    }
    data
}

#[cfg(test)]
#[path = "sn_tests.rs"]
mod tests;
