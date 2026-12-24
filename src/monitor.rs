use super::*;
pub type State = [std::result::Result<String, String>; 3];
fn adb_status(s: &str) -> String {
    s.lines()
        .filter_map(|line| -> Option<String> {
            let mut w = line.split_whitespace();
            w.next()?;
            match w.next()? {
                "device" => Some(
                    if w.any(|x| {
                        ["model:TB371FC", "device:TB371FC"]
                            .iter()
                            .any(|key| x.eq_ignore_ascii_case(key))
                    }) {
                        "TB371FC"
                    } else {
                        "USB"
                    }
                    .into(),
                ),
                "unauthorized" => Some("승인 필요".into()),
                "offline" => Some("Offline".into()),
                "recovery" | "sideload" => Some("USB".into()),
                _ => None,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
pub struct Snapshot {
    pub devices: State,
    pub driver: edl::Driver,
    pub manual: bool,
    pub usb: Option<usb_speed::Link>,
}
pub const PERIOD: Duration = Duration::from_secs(1);

pub fn log_changes(history: &mut History, old: Option<&State>, new: &State) {
    for (i, k) in ["ADB", "FASTBOOT", "EDL 9008"].iter().enumerate() {
        if old.map(|s| &s[i]) != Some(&new[i]) {
            history.push(
                k,
                match &new[i] {
                    Ok(s) if s.is_empty() => "미연결",
                    Ok(s) | Err(s) => s,
                },
            );
        }
    }
}

// A stalled USB tool must not stop all subsequent refreshes. Only enumerate
// devices here, never run shell commands on newly attached devices.
pub(crate) fn list(c: &mut Command) -> std::result::Result<String, String> {
    query(c, Duration::from_secs(3))
}

pub(crate) fn query(c: &mut Command, timeout: Duration) -> std::result::Result<String, String> {
    use std::process::Stdio;
    let error = || "조회 실패".to_owned();
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|_| error())?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut text = String::new();
                child
                    .stdout
                    .take()
                    .unwrap()
                    .read_to_string(&mut text)
                    .map_err(|_| error())?;
                return Ok(text);
            }
            Ok(Some(_)) => return Err(error()),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error());
            }
        }
    }
}

pub fn fastboot_guard() -> std::sync::MutexGuard<'static, ()> {
    static GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn scan(refresh: bool) -> Receiver<Snapshot> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let adb =
            thread::spawn(|| list(tool("adb.exe").args(["devices", "-l"])).map(|s| adb_status(&s)));
        let fast = thread::spawn(|| {
            let _guard = fastboot_guard();
            list(tool("fastboot.exe").arg("devices")).map(|s| {
                s.lines()
                    .filter(|l| l.split_whitespace().nth(1) == Some("fastboot"))
                    .map(|_| "USB")
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        });
        let (edl, driver) = edl::scan(refresh);
        let _ = tx.send(Snapshot {
            devices: [
                adb.join().unwrap_or(Err("ADB".into())),
                fast.join().unwrap_or(Err("Fastboot".into())),
                edl,
            ],
            driver,
            manual: refresh,
            usb: usb_speed::current(),
        });
    });
    rx
}
#[test]
#[ignore = "checks installed tools and the current Windows USB state"]
fn polling_reports_missing_tools_and_recovers_on_next_scan() {
    for manual in [false, true] {
        let snapshot = scan(manual).recv_timeout(Duration::from_secs(8)).unwrap();
        assert_eq!(snapshot.manual, manual);
        let state = sn::display_devices(snapshot.devices, 0);
        for (index, tool) in ["adb.exe", "fastboot.exe"].iter().enumerate() {
            assert_eq!(
                state[index].is_ok(),
                home().join("tools").join(tool).is_file()
            );
        }
        println!("manual={manual} {state:?} {:?}", snapshot.driver);
    }
}

#[test]
fn adb_modes() {
    assert_eq!(
        adb_status("List of devices attached\nx device product:x model:TB371FC transport_id:1"),
        "TB371FC"
    );
    assert_eq!(adb_status("x unauthorized"), "승인 필요");
    assert_eq!(adb_status("x offline"), "Offline");
    assert_eq!(adb_status("List of devices attached"), "");
}

#[test]
fn log_only_changes_and_hide_ids() {
    let mut h = History::new();
    let mut state = sn::display_devices(
        [
            Ok(adb_status("PRIVATE device device:TB371FC")),
            Ok(String::new()),
            Ok(String::new()),
        ],
        0,
    );
    log_changes(&mut h, None, &state);
    log_changes(&mut h, Some(&state), &state);
    assert_eq!(h.lines.len(), 3);
    let old = state.clone();
    state[0] = Ok(String::new());
    state[2] = Ok("COM7".into());
    log_changes(&mut h, Some(&old), &state);
    assert_eq!(h.lines.len(), 5);
    assert!(h.lines[3].contains("미연결") && h.lines[4].contains("COM7"));
    assert!(!h.lines.iter().any(|line| line.contains("PRIVATE")));
}
