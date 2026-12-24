//! Per-worker diagnostics. Never persist command output, serials, paths or UI history.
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
    // Copy only the literal prefix, never arbitrary tool output.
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
    let reason = known
        .iter()
        .find(|k| text.starts_with(**k))
        .copied()
        .unwrap_or("see last stage and application error");
    event(&format!("reason={reason}"));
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
