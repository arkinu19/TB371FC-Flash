//! Everything the 9008 tools print, on the screen and in the diagnostic log while
//! they run.
//! No line is dropped or cut. Only what identifies a person or a tablet is hidden.
//! The log has its own file cursor and never changes the result of a tool.
use super::*;
use std::{process::ExitStatus, time::Instant};

/// A line without an end is written after this long, so a tool that hangs shows it.
const IDLE: Duration = Duration::from_secs(2);
/// Only memory is limited here: the rest follows on the next line of the log.
const LONGEST: usize = 1 << 20;

pub struct ToolLog {
    trace: Option<diagnostics::Shared>,
    name: String,
    names: Vec<String>,
    input: Option<File>,
    pending: Vec<u8>,
    bytes: u64,
    lines: u64,
    started: Instant,
    fresh: Instant,
    running: bool,
}

impl ToolLog {
    /// Call it with the finished command and the file that will hold its output.
    pub fn start(c: &Command, output: &Path) -> Self {
        let name = Path::new(c.get_program()).file_stem().unwrap_or_default();
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy()).collect();
        let port = args
            .iter()
            .find_map(|a| a.strip_prefix("--port=").unwrap_or(a).strip_prefix(r"\\.\"))
            .unwrap_or("none");
        let mut log = Self {
            trace: diagnostics::share(),
            name: name.to_string_lossy().into_owned(),
            names: names(),
            input: None,
            pending: Vec::new(),
            bytes: 0,
            lines: 0,
            started: Instant::now(),
            fresh: Instant::now(),
            running: false,
        };
        let args = mask(&args.join(" "), &log.names);
        log.event(&format!("start port={port} args={args}"));
        match File::open(output) {
            Ok(file) => log.input = Some(file),
            Err(e) => log.event(&format!("output_unreadable={:?}", e.kind())),
        }
        log
    }

    /// Pass the result of starting the tool through here.
    pub fn spawned<T>(&mut self, child: io::Result<T>) -> io::Result<T> {
        match &child {
            Ok(_) => self.running = true,
            Err(e) => self.event(&format!(
                "not_started io={:?} win32={:?}",
                e.kind(),
                e.raw_os_error()
            )),
        }
        child
    }

    /// Copy what is new. Bounded, so it cannot delay checking the process.
    pub fn pull(&mut self) {
        self.copy(16);
        if self.pending.len() > 1 && self.fresh.elapsed() >= IDLE {
            self.rest();
        }
    }

    pub fn end(&mut self, status: ExitStatus) {
        // Crash codes are known by their hexadecimal form.
        let exit = match status.code() {
            Some(code) if code < 0 => format!("0x{:08X}", code as u32),
            Some(code) => code.to_string(),
            None => "unknown".into(),
        };
        self.close(&format!("exit={exit}"));
    }

    fn close(&mut self, how: &str) {
        self.copy(usize::MAX);
        self.rest();
        self.running = false;
        let (after, lines, bytes) = (self.started.elapsed().as_millis(), self.lines, self.bytes);
        self.event(&format!("{how} after={after}ms lines={lines} bytes={bytes}"));
    }

    fn event(&self, text: &str) {
        self.put(&[format!("tool={} {text}", self.name)]);
    }

    fn put(&self, lines: &[String]) {
        if let Some(mut trace) = self.trace.as_ref().and_then(|t| t.lock().ok()) {
            trace.tool(lines);
        }
    }

    fn copy(&mut self, chunks: usize) {
        if self.trace.is_none() {
            return;
        }
        let Some(mut input) = self.input.take() else {
            return;
        };
        let mut bytes = [0; 8192];
        for _ in 0..chunks {
            match input.read(&mut bytes) {
                Ok(0) => break,
                Ok(count) => {
                    self.bytes += count as u64;
                    self.fresh = Instant::now();
                    let lines = self.split(&bytes[..count]);
                    self.put(&lines);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    self.event(&format!("output_unreadable={:?}", e.kind()));
                    return;
                }
            }
        }
        self.input = Some(input);
    }

    fn split(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        for &b in bytes {
            let returned = self.pending.last() == Some(&b'\r');
            match b {
                b'\n' => out.push(self.line()),
                b'\r' if returned => {}
                _ => {
                    if (returned && b != b'\r') || self.pending.len() >= LONGEST {
                        out.push(self.line());
                    }
                    self.pending.push(b);
                }
            }
        }
        out
    }

    fn line(&mut self) -> String {
        let mut bytes = std::mem::take(&mut self.pending);
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        self.lines += 1;
        let text = mask(&decode(&bytes), &self.names);
        format!("[{}] {text}", self.name)
    }

    fn rest(&mut self) {
        if !self.pending.is_empty() {
            let line = self.line();
            self.put(&[line]);
        }
    }
}

impl Drop for ToolLog {
    /// Flash stopped waiting for the tool: a cancel, or an error on the way.
    fn drop(&mut self) {
        if self.running {
            self.close("stopped_by_flash");
        }
    }
}

/// The tools print UTF-8 or the code page of Windows, which file names may need.
fn decode(bytes: &[u8]) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => ansi(bytes).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned()),
    };
    if !text.chars().any(char::is_control) {
        return text;
    }
    text.chars().fold(String::new(), |mut out, c| {
        match c {
            c if c.is_control() && c != '\t' => out += &format!("\\x{:02x}", c as u32),
            c => out.push(c),
        }
        out
    })
}

fn ansi(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP};
    let size = i32::try_from(bytes.len()).ok()?;
    let convert = |to: *mut u16, room: i32| unsafe {
        MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), size, to, room)
    };
    let mut wide = vec![0u16; usize::try_from(convert(std::ptr::null_mut(), 0)).ok()?];
    let count = convert(wide.as_mut_ptr(), wide.len() as i32);
    (count > 0).then(|| String::from_utf16_lossy(&wide[..count as usize]))
}

/// Account and PC names. A general word would only hide text of the tools.
fn names() -> Vec<String> {
    const GENERAL: [&str; 13] = [
        "user", "users", "admin", "administrator", "owner", "guest", "test", "root", "default",
        "public", "desktop", "laptop", "windows",
    ];
    let mut all = ["USERNAME", "COMPUTERNAME"].map(|k| std::env::var(k).unwrap_or_default()).to_vec();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        all.extend(Path::new(&home).file_name().map(|n| n.to_string_lossy().into_owned()));
    }
    all.retain(|n| n.chars().count() >= 3 && !GENERAL.contains(&n.to_ascii_lowercase().as_str()));
    // JANE-PC before JANE, or "-PC" would stay.
    all.sort_by_key(|n| std::cmp::Reverse(n.len()));
    all
}

fn drive(rest: &[char]) -> bool {
    matches!(rest, [d, ':', '\\' | '/', ..] if d.is_ascii_alphabetic())
}

/// Hide folders, names, serial numbers and similar identifiers. File names, ports,
/// error codes, sectors and sizes stay.
fn mask(text: &str, names: &[String]) -> String {
    let line: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut serial = false;
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with(&['\\', '\\', '.', '\\']) {
            out += r"\\.\";
            i += 4;
            continue;
        }
        let first = i == 0 || !line[i - 1].is_alphanumeric();
        if rest.starts_with(&['\\', '\\']) || (first && drive(rest)) {
            out += "[path]";
            i += folders(rest);
            continue;
        }
        let end = rest.iter().position(|c| !c.is_alphanumeric()).unwrap_or(rest.len());
        if end == 0 {
            serial &= rest[0] != ',';
            out.push(rest[0]);
            i += 1;
            continue;
        }
        let word: String = rest[..end].iter().collect();
        let digits = word.chars().filter(char::is_ascii_digit).count();
        let hex = word.strip_prefix("0x").is_some_and(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
        // HA1ABC2D or a hash, but not cmnlib64 or getsha256digest.
        let coded = word.chars().any(|c| c.is_ascii_uppercase()) || word.chars().all(|c| c.is_ascii_hexdigit());
        let mixed = word.is_ascii() && !hex && digits < end && coded;
        let id = (serial && digits > 0 && end >= 4)
            || (mixed && end >= 8 && digits >= 2)
            || (digits == end && end >= 14);
        out += if id { "[id]" } else { &word };
        i += end;
        // "Chip serial num: 1234 (0x4d2)", but not "serial port COM5".
        if word.to_ascii_lowercase().contains("serial") {
            let next: String = line[i..].iter().skip_while(|c| !c.is_alphanumeric()).take(4).collect();
            serial = !next.eq_ignore_ascii_case("port");
        }
    }
    for name in names {
        out = diagnostics::hide(&out, name);
    }
    out
}

/// How much of a full path to hide: its folders, but not the name at the end.
fn folders(rest: &[char]) -> usize {
    let share = rest[0] == '\\';
    let forward = rest[2] == '/' && !share;
    let mut end = rest.len();
    for j in 2..rest.len() {
        let quote = matches!(rest[j], '\'' | '"' | '<' | '>' | '|');
        let option = rest[j] == ' ' && rest[j + 1..].starts_with(&['-', '-']);
        let another = j > 2 && !rest[j - 1].is_alphanumeric() && drive(&rest[j..]);
        if quote || option || (another && !share) {
            end = j;
            break;
        }
    }
    // A slash may also stand in the text after the path.
    let (mut parts, mut spaced) = (Vec::new(), false);
    for (j, &c) in rest[..end].iter().enumerate().skip(2) {
        if c == '\\' || (c == '/' && (forward || !spaced)) {
            parts.push(j);
            spaced = false;
        }
        spaced |= c == ' ';
    }
    let Some(&last) = parts.last() else {
        return end;
    };
    // The end of C:\Users\name and \\computer\share is a name to hide as well.
    let parent: String = rest[..last].iter().collect::<String>().to_ascii_lowercase();
    let people = parent.get(1..).is_some_and(|p| matches!(p, ":\\users" | ":/users"));
    if people || (share && parts.len() < 2) {
        return end;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(text: &str) -> String {
        mask(text, &["JANE-PC".into(), "jane".into()])
    }

    #[test]
    fn hides_who_and_keeps_what_happened() {
        for (text, want) in [
            // Printed by the bundled tools.
            (
                "C:\\Users\\Jane Roe\\My tools\\fh_loader.exe --port=\\\\.\\COM5 --memoryname=ufs --search_path=..\\image",
                "[path]\\fh_loader.exe --port=\\\\.\\COM5 --memoryname=ufs --search_path=..\\image",
            ),
            (
                "13:22:24: INFO: Current working dir (cwd): C:\\Users\\Jane\\work\\",
                "13:22:24: INFO: Current working dir (cwd): [path]\\",
            ),
            (
                "Log is 'C:\\Users\\Jane\\x\\port_trace.txt', might take a minute",
                "Log is '[path]\\port_trace.txt', might take a minute",
            ),
            (
                "12:00:00: {ERROR: Could not open handle to '\\\\.\\COM5' (Last error 5 0x80070005)}",
                "12:00:00: {ERROR: Could not open handle to '\\\\.\\COM5' (Last error 5 0x80070005)}",
            ),
            (
                "INFO: TARGET SAID: 'INFO: Chip serial num: 2377076078 (0x8daf4d6e)'",
                "INFO: TARGET SAID: 'INFO: Chip serial num: [id] ([id])'",
            ),
            (
                r#"{"total_blocks":62307328, "serial_num":76078123, "fw_version":"800"}"#,
                r#"{"total_blocks":62307328, "serial_num":[id], "fw_version":"800"}"#,
            ),
            ("opening serial port COM12 0x1F0A2B3C", "opening serial port COM12 0x1F0A2B3C"),
            ("DEBUG: User set ZLPAWAREHOST to 1", "DEBUG: User set ZLPAWAREHOST to 1"),
            (
                "start_sector 155450 num 16777216 bytes 134217728000 of super_qfil_3.img",
                "start_sector 155450 num 16777216 bytes 134217728000 of super_qfil_3.img",
            ),
            ("OK  Z:  \\\\server\\share  Microsoft", "OK  Z:  [path]"),
            ("at \"\\\\server\\share\\a b\\x.img\" end", "at \"[path]\\x.img\" end"),
            ("D:/a b/c.xml and D:\\e\\f.xml: read/write error", "[path]/c.xml and [path]\\f.xml: read/write error"),
            ("device HA1ABC2D 123456789012345 0a1b2c3d4e5f", "device [id] [id] [id]"),
            ("getsha256digest of cmnlib64.mbn", "getsha256digest of cmnlib64.mbn"),
            ("jane at JANE-PC, not janet", "[name] at [name], not janet"),
            ("C:\\Users\\Jane Roe", "[path]"),
            ("", ""),
            ("\t  ___ \\_|", "\t  ___ \\_|"),
        ] {
            assert_eq!(masked(text), want);
        }
        let long = "INFO ".repeat(5000);
        assert_eq!(masked(&long), long);
    }

    #[test]
    fn reads_any_bytes() {
        assert_eq!(decode("\u{d55c} a\tb\x07".as_bytes()), "\u{d55c} a\tb\\x07");
        assert!(decode(b"\xb0\xa1 COM5").ends_with(" COM5"));
        assert_eq!(decode(b""), "");
    }

    /// Runs PowerShell in place of a tool. The log is read while it still runs.
    fn run(script: &str, with: impl FnOnce(&mut std::process::Child, &mut ToolLog, &Path)) -> String {
        diagnostics::logged(|path| {
            let output = tempfile::NamedTempFile::new().unwrap();
            let file = output.as_file();
            let mut c = ps();
            c.arg(script);
            let mut log = ToolLog::start(&c, output.path());
            let child = c.stdout(file.try_clone().unwrap()).stderr(file.try_clone().unwrap()).spawn();
            let mut child = log.spawned(child).unwrap();
            with(&mut child, &mut log, path);
        })
    }

    #[test]
    fn every_line_is_kept_with_its_exit_code() {
        let script = "[Console]::Out.Write(\"one`r`n`r`n  two`n\" + ('x' * 9000) + \"`nlast\"); exit 7";
        let text = run(script, |child, log, _| log.end(child.wait().unwrap()));
        let long = "x".repeat(9000);
        for want in ["[powershell] one\n", "[powershell] \n", "[powershell]   two\n", &format!("] {long}\n"), "] last\n"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(text.contains("tool=powershell start port=none args=-NoProfile"), "{text}");
        assert!(text.contains("tool=powershell exit=7 after=") && text.contains("lines=5 bytes="), "{text}");
        assert!(!text.contains("stopped_by_flash"));
        assert!(run("exit -1073741819", |c, log, _| log.end(c.wait().unwrap())).contains("exit=0xC0000005"));
    }

    #[test]
    fn text_is_on_disk_while_the_tool_runs_and_after_a_stop() {
        let script = "[Console]::Out.WriteLine('first'); [Console]::Out.Write('no end'); Start-Sleep 30";
        let text = run(script, |child, log, path| {
            let mut now = String::new();
            for _ in 0..200 {
                log.pull();
                now = fs::read_to_string(path).unwrap();
                if now.contains("] no end\n") {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            assert!(now.contains("] first\n") && now.contains("] no end\n"), "{now}");
            assert!(child.try_wait().unwrap().is_none());
            child.kill().unwrap();
            child.wait().unwrap();
        });
        assert!(text.contains("tool=powershell stopped_by_flash after="), "{text}");
        assert_eq!(text.matches("] first\n").count(), 1);
    }

    #[test]
    fn a_tool_that_does_not_start_is_logged() {
        let text = diagnostics::logged(|_| {
            let output = tempfile::NamedTempFile::new().unwrap();
            let mut c = cmd(r"C:\no such folder\QSaharaServer.exe");
            c.args(["-p", r"\\.\COM8", "-s", r"13:tools\loader.elf"]);
            let mut log = ToolLog::start(&c, output.path());
            assert!(log.spawned(c.spawn()).is_err());
        });
        assert!(text.contains(r"tool=QSaharaServer start port=COM8 args=-p \\.\COM8 -s 13:tools\loader.elf"), "{text}");
        assert!(text.contains("tool=QSaharaServer not_started io=NotFound win32=Some("), "{text}");
        assert!(!text.contains("stopped_by_flash"));
    }

    /// A real log of an installation: how large it gets, how long it takes and
    /// which words are hidden.
    #[test]
    #[ignore = "requires TB371FC_QA_TOOL_LOG with the path of a saved flash log"]
    fn copy_a_saved_log() {
        let saved = PathBuf::from(std::env::var_os("TB371FC_QA_TOOL_LOG").unwrap());
        let raw = fs::read(&saved).unwrap();
        let mut took = Duration::ZERO;
        let text = diagnostics::logged(|_| {
            let mut log = ToolLog::start(&cmd("fh_loader.exe"), &saved);
            log.running = true;
            let started = Instant::now();
            log.close("exit=0");
            took = started.elapsed();
        });
        let lines = raw.iter().filter(|&&b| b == b'\n').count();
        println!("{} bytes, {lines} lines -> {} bytes in {took:?}", raw.len(), text.len());
        let mut seen = std::collections::BTreeSet::new();
        let new = text.lines().filter_map(|l| l.split_once("[fh_loader] ").map(|l| l.1));
        let old = raw.split(|&b| b == b'\n').map(|l| decode(l).replace("\\x0d", ""));
        for (old, new) in old.zip(new).filter(|(old, new)| old != new) {
            let shape: String = new.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
            if seen.insert(shape) {
                println!("- {old}\n+ {new}");
            }
        }
        assert!(text.matches("[fh_loader] ").count() >= lines);
    }
}
