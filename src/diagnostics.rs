//! Per-worker diagnostics. Never persist serials, paths, account names or UI history.
//! Of a failed USB tool only its error lines are kept, after `scrub`.
use super::*;
use std::{
    cell::RefCell,
    io::Write,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
struct Trace {
    start: Instant,
    file: File,
    failed: bool,
}
thread_local! { static TRACE:RefCell<Option<Trace>>=const {RefCell::new(None)}; }

/// Stages of the current job. The progress screen follows them.
static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
pub fn seen() -> Vec<String> {
    SEEN.lock().map(|s| s.clone()).unwrap_or_default()
}
pub fn forget() {
    if let Ok(mut seen) = SEEN.lock() {
        seen.clear();
    }
}

// Only pass controlled labels, counters and OS status codes here.
pub fn event(label: &str) {
    if label.starts_with("stage=") {
        if let Ok(mut seen) = SEEN.lock() {
            if !seen.iter().any(|s| s == label) {
                seen.push(label.to_owned());
            }
        }
    }
    TRACE.with(|slot| {
        if let Some(log) = slot.borrow_mut().as_mut() {
            if writeln!(log.file, "+{}ms {}", log.start.elapsed().as_millis(), label).is_err() {
                log.failed = true;
            }
        }
    });
}
fn open_in(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    for dir in dirs {
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = dir.join(format!("diagnostic-{t}-{}.log", std::process::id()));
        if let Ok(mut file) = File::create_new(&path) {
            if writeln!(
                file,
                "TB371FC Flash {} | unix_ms={}",
                env!("CARGO_PKG_VERSION"),
                t / 1_000_000
            )
            .is_err()
            {
                continue;
            }
            TRACE.with(|s| {
                *s.borrow_mut() = Some(Trace {
                    start: Instant::now(),
                    file,
                    failed: false,
                })
            });
            return Some(path);
        }
    }
    None
}

pub fn begin(n: usize, p: Option<&Value>, tx: &Tx) -> Option<PathBuf> {
    if n > 1 {
        return None;
    }
    let mut dirs = vec![home().join("logs")];
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(dir).join("TB371FC-Flash/logs"));
    }
    dirs.push(std::env::temp_dir().join("TB371FC-Flash/logs"));
    let path = open_in(dirs);
    match &path {
        Some(file) => note(tx, 0., format!("진단 로그 · {}", file.display())),
        None => note(
            tx,
            0.,
            "진단 로그 저장 실패 · 폴더 권한과 여유 공간을 확인하세요.",
        ),
    }
    event(if n == 1 {
        "action=EDL"
    } else {
        "action=verify"
    });
    if let Some(p) = p {
        let k = kind(p);
        event(&format!(
            "category={} kind={} local_test={} bytes={}",
            package_category(p),
            if valid_kind(k) { k } else { "unknown" },
            p["_local_test"] == true,
            p["size"].as_u64().unwrap_or(0)
        ));
    }
    path
}
/// Hide paths, account and PC names, serial numbers and other identifiers.
pub fn scrub(text: &str) -> String {
    let names = ["USERNAME", "COMPUTERNAME"].map(|k| std::env::var(k).unwrap_or_default());
    scrub_names(text, &names)
}
fn scrub_names(text: &str, names: &[String]) -> String {
    let line: Vec<char> = text
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out = String::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let port = rest.starts_with(&['\\', '\\', '.', '\\']);
        let share = rest.starts_with(&['\\', '\\']) && !port;
        let drive = rest.len() > 2
            && rest[0].is_ascii_alphabetic()
            && rest[1] == ':'
            && matches!(rest[2], '\\' | '/')
            && (i == 0 || !line[i - 1].is_alphanumeric());
        if share || drive {
            // A folder may contain spaces, so only a quote ends the path.
            out += "[path]";
            i += rest
                .iter()
                .position(|c| matches!(c, '\'' | '"' | '<' | '>' | '|'))
                .unwrap_or(rest.len());
            continue;
        }
        if port {
            out += r"\\.\";
            i += 4;
            continue;
        }
        let end = rest
            .iter()
            .position(|c| !c.is_alphanumeric())
            .unwrap_or(rest.len());
        if end == 0 {
            out.push(rest[0]);
            i += 1;
            continue;
        }
        let word: String = rest[..end].iter().collect();
        let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
        let ascii = word.is_ascii();
        let letters = word.chars().any(|c| c.is_ascii_alphabetic());
        // Windows error codes look like identifiers: 0x80070005.
        let code = word.starts_with("0x8007") && word.len() == 10;
        let id = ascii && !code && (digits >= 9 || (end >= 8 && digits >= 2 && letters));
        out += if id { "[id]" } else { &word };
        i += end;
    }
    for name in names.iter().filter(|n| n.chars().count() >= 3) {
        out = hide(&out, name);
    }
    out.chars().take(200).collect()
}
/// Replace a name wherever it stands alone, in any letter case.
fn hide(text: &str, name: &str) -> String {
    let (low, name) = (text.to_ascii_lowercase(), name.to_ascii_lowercase());
    let (mut out, mut from) = (String::new(), 0);
    for (at, found) in low.match_indices(&name) {
        let end = at + found.len();
        let joined = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if joined(low[..at].chars().next_back()) || joined(low[end..].chars().next()) {
            continue;
        }
        out += &text[from..at];
        out += "[name]";
        from = end;
    }
    out + &text[from..]
}

/// The tools repeat an error with a new time in front: 22:13:35: ERROR: ...
fn untimed(line: &str) -> &str {
    line.get(8..).and_then(|l| l.strip_prefix(": ")).unwrap_or(line)
}
/// The lines of a tool that say what went wrong, or its last ones.
fn reasons(output: &str) -> Vec<&str> {
    const HEAD: usize = 6;
    const TAIL: usize = 4;
    let lines: Vec<&str> = output
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .collect();
    let mut found: Vec<&str> = Vec::new();
    for l in &lines {
        let low = l.to_ascii_lowercase();
        let bad = ["error", "fail", "nak", "timeout", "timed out", "could not", "cannot", "unable", "denied"]
            .iter()
            .any(|w| low.contains(w));
        if bad && !found.iter().any(|f| untimed(f) == untimed(l)) {
            found.push(l);
        }
    }
    if found.is_empty() {
        return lines[lines.len().saturating_sub(TAIL)..].to_vec();
    }
    if found.len() > HEAD + TAIL {
        found.drain(HEAD..found.len() - TAIL);
    }
    found
}
/// Why a USB tool failed, in its own words.
pub fn tool(name: &str, status: Option<std::process::ExitStatus>, output: &str) {
    match status {
        Some(s) => event(&format!("tool={name} exit={:?}", s.code())),
        None => event(&format!("tool={name}")),
    }
    let lines = reasons(output);
    if lines.is_empty() {
        event("tool_output=empty");
    }
    for l in lines {
        event(&format!("tool_output={}", scrub(l)));
    }
}
/// The same for a tool that wrote to a file, which may be large.
pub fn tool_file(name: &str, status: Option<std::process::ExitStatus>, log: &Path) {
    let mut bytes = Vec::new();
    let read = File::open(log).and_then(|f| f.take(32 << 20).read_to_end(&mut bytes));
    if let Err(e) = read {
        event(&format!("tool_log={:?}", e.kind()));
    }
    tool(name, status, &String::from_utf8_lossy(&bytes));
}

fn failure(e: &(dyn std::error::Error + 'static)) {
    if let Some(err) = e.downcast_ref::<std::io::Error>() {
        event(&format!(
            "io={:?} win32={:?}",
            err.kind(),
            err.raw_os_error()
        ));
        return;
    }
    let text = e.to_string();
    // The literal prefix is enough for these. Others are written without identifiers.
    let known = [
        "USB 연결 위치를 확인할 수 없습니다",
        "USB 연결 위치나 대상 기기가 바뀌었습니다",
        "다른 USB 기기를 분리하세요",
        "ADB 응답 시간 초과",
        "ADB 연결과 USB 디버깅",
        "Fastboot 조회 실패",
        "대상 모델 불일치",
        "9008 조회 실패",
        "9008 읽기 실패",
        "ZIP 크기가 맞지 않습니다",
        "다운로드 검증 실패",
        "손상된 조각",
        "PC 파일 검사 실패",
        "Missing or changed flasher tools",
        "커널 설치 조건 불일치",
        "부팅 정보 또는 커널 버전 불일치",
        "커널 이미지 검증 실패",
        "설치 기반을 선택하세요",
        "Invalid destination kernel base",
        "No signed kernel target",
        "호환되는 커널을 찾지 못했습니다",
        "Firehose 로더 전송 실패",
        "쓰기 실패",
        "압축 해제 파일이 변경",
        "Unknown flashing profile",
        "No verified firmware selection",
    ];
    match known.iter().find(|k| text.starts_with(**k)) {
        Some(reason) => event(&format!("reason={reason}")),
        None => event(&format!("reason={}", scrub(&text))),
    }
}
pub fn finish(result: &Result<String>, cancelled: bool) -> bool {
    if cancelled {
        event("result=cancelled")
    } else if let Err(e) = result {
        failure(e.as_ref());
        event("result=failed")
    } else {
        event("result=success")
    }
    TRACE.with(|s| {
        s.borrow_mut()
            .take()
            .is_none_or(|t| !t.failed && t.file.sync_data().is_ok())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early_abort_is_logged_without_identifiers() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("file");
        File::create_new(&blocked).unwrap();
        let path = open_in([blocked, dir.path().join("backup")]).unwrap();
        event("stage=usb");
        assert!(finish(
            &Err("USB 연결 위치를 확인할 수 없습니다. SECRET C:\\Users\\test".into()),
            false
        ));
        let text = fs::read_to_string(path).unwrap();
        assert!(
            text.contains("stage=usb")
                && text.contains("reason=USB")
                && text.contains("result=failed")
        );
        assert!(!text.contains("SECRET") && !text.contains("Users"));
    }
    fn logged(work: impl FnOnce()) -> String {
        let d = tempfile::tempdir().unwrap();
        let path = open_in([d.path().to_owned()]).unwrap();
        work();
        assert!(finish(&Ok(String::new()), false));
        fs::read_to_string(path).unwrap()
    }
    #[test]
    fn tool_errors_are_logged_without_identifiers() {
        let output = "Base Version: 19.05.20.21.02\r\n\
            Binary build date: May 20 2019 @ 13:59:17\r\n\
            22:13:35: DEBUG: User set ZLPAWAREHOST to 1\r\n\
            22:13:35: {ERROR: Could not open handle to '\\\\.\\COM5' (Last error 5)}\r\n\
            22:13:35: ERROR: could not open 'C:\\Users\\Jane Roe\\Temp\\live.img' for HA1W23LT\r\n\
            22:13:36: {ERROR: Could not open handle to '\\\\.\\COM5' (Last error 5)}\r\n";
        let text = logged(|| tool("fh_loader", None, output));
        assert!(text.contains(r"Could not open handle to '\\.\COM5' (Last error 5)"), "{text}");
        assert!(text.contains("could not open '[path]' for [id]"), "{text}");
        assert_eq!(text.matches("COM5").count(), 1, "{text}");
        for secret in ["Jane", "Roe", "HA1W23LT", "Binary build"] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
        // Without an error line the last ones are kept.
        let text = logged(|| tool("QSaharaServer", None, "one\n\ntwo\nthree\nfour\nfive\n-----\n"));
        assert!(!text.contains("=one") && text.contains("=two") && text.contains("=five"));
        assert!(!text.contains("---"));
        assert!(logged(|| tool("QSaharaServer", None, "\n")).contains("tool_output=empty"));
        let many: String = (0..500).map(|i| format!("ERROR: line {i}\n")).collect();
        let text = logged(|| tool("fh_loader", None, &many));
        assert_eq!(text.matches("tool_output=").count(), 10);
        assert!(text.contains("line 0\n") && text.contains("line 499\n"));
    }
    #[test]
    fn scrub_hides_people_and_devices_but_keeps_the_cause() {
        let names = ["jane".to_owned(), "PC".to_owned()];
        for (text, want) in [
            (r"Jane: open D:/a b/c.xml", "[name]: open [path]"),
            (r#"at "\\server\share\x" end"#, r#"at "[path]" end"#),
            ("janet 0x80070005 COM12 PC", "janet 0x80070005 COM12 PC"),
            ("serial 0x1a2b3c4d 123456789012", "serial [id] [id]"),
            ("sha 5302a9b3aa11", "sha [id]"),
            ("sd_0_1.img sector 8968 num 16777216", "sd_0_1.img sector 8968 num 16777216"),
            ("현재 시스템과 일치하는 업데이트 경로가 없습니다.", "현재 시스템과 일치하는 업데이트 경로가 없습니다."),
        ] {
            assert_eq!(scrub_names(text, &names), want);
        }
        assert_eq!(scrub(&"가".repeat(900)).chars().count(), 200);
    }
    #[test]
    fn unlisted_reasons_reach_the_log() {
        for (error, want) in [
            ("EDL vbmeta_system read failed", "reason=EDL vbmeta_system read failed"),
            ("EDL size mismatch · C:\\Users\\x\\y", "reason=EDL size mismatch · [path]"),
        ] {
            let d = tempfile::tempdir().unwrap();
            let path = open_in([d.path().to_owned()]).unwrap();
            assert!(finish(&Err(error.into()), false));
            let text = fs::read_to_string(path).unwrap();
            assert!(text.contains(want) && !text.contains("Users"), "{text}");
        }
    }
    #[test]
    fn separate_attempts_and_cancel() {
        let d = tempfile::tempdir().unwrap();
        for (cancel, label) in [(true, "cancelled"), (false, "success")] {
            let path = open_in([d.path().to_owned()]).unwrap();
            assert!(finish(&Ok("private path".into()), cancel));
            let data = fs::read_to_string(path).unwrap();
            assert!(data.contains(label) && !data.contains("private path"));
        }
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
    }
}
