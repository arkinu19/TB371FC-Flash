//! Bind the approved transport before preparing files, then validate again at
//! each hand-off. This state is deliberately never formatted or persisted.
use super::*;
use usb_location::Location;

const ADB_REQUIRED: &str = "ADB 연결과 USB 디버깅 승인을 확인하세요.";
const ADB_FAILURE: &str = "ADB 응답 시간 초과 또는 명령 실패 · 기기 상태를 확인하세요.";

pub fn adb(args: &[&str]) -> Result<String> {
    monitor::query(tool("adb.exe").args(args), Duration::from_secs(10))
        .map(|s| s.trim().to_owned())
        .map_err(|_| ADB_FAILURE.into())
}

#[derive(PartialEq, Eq)]
enum Android {
    Absent,
    Inactive(String),
    Authorized(String),
}

// Count unauthorized and offline devices as well. Only an isolated, authorized
// transport may be used to request a reboot.
fn classify(adb: &str, fast: &str) -> Result<Android> {
    if !fast.trim().is_empty() {
        return Err(edl::MULTIPLE.into());
    }
    let mut lines = adb.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some("List of devices attached") {
        return Err(ADB_FAILURE.into());
    }
    let Some(row) = lines.next() else {
        return Ok(Android::Absent);
    };
    if lines.next().is_some() {
        return Err(edl::MULTIPLE.into());
    }
    let mut cols = row.split_whitespace();
    let id = cols.next().ok_or(ADB_FAILURE)?;
    match cols.next() {
        Some("device") => Ok(Android::Authorized(id.to_owned())),
        Some("offline" | "unauthorized") => Ok(Android::Inactive(id.to_owned())),
        _ => Err(ADB_REQUIRED.into()),
    }
}

fn android() -> Result<Android> {
    diagnostics::event("stage=adb_enumerate");
    let a = adb(&["devices"])?;
    diagnostics::event("stage=fastboot_enumerate");
    let _guard = monitor::fastboot_guard();
    let f = monitor::list(tool("fastboot.exe").arg("devices")).map_err(|_| "Fastboot 조회 실패")?;
    diagnostics::event(&format!(
        "adb_count={} fastboot_count={}",
        a.lines().skip(1).filter(|l| !l.trim().is_empty()).count(),
        f.lines().filter(|l| !l.trim().is_empty()).count()
    ));
    classify(&a, &f)
}

pub fn require_adb() -> Result<String> {
    match android()? {
        Android::Authorized(id) => Ok(id),
        _ => Err(ADB_REQUIRED.into()),
    }
}

#[derive(PartialEq, Eq)]
pub enum Plan {
    Automatic(String, Location),
    Attached(edl::Target),
    Manual(Option<Location>),
}

fn choose(
    android: Android,
    port: Option<edl::Target>,
    adb_only: bool,
    locate: impl FnOnce(&str) -> Result<Location>,
) -> Result<Plan> {
    match (android, port) {
        (Android::Authorized(id), None) => {
            let loc = locate(&id)?;
            Ok(Plan::Automatic(id, loc))
        }
        (Android::Inactive(id), None) if !adb_only => Ok(Plan::Manual(Some(locate(&id)?))),
        (Android::Absent, None) if !adb_only => Ok(Plan::Manual(None)),
        (Android::Absent, Some(t)) if !adb_only => Ok(Plan::Attached(t)),
        (Android::Authorized(_) | Android::Inactive(_), Some(_)) => Err(edl::MULTIPLE.into()),
        _ => Err(ADB_REQUIRED.into()),
    }
}

pub fn requires_adb(k: &str) -> bool {
    matches!(k, "stock_kernel" | "kernel_edl")
}

// Only an already enumerated 9008 target can use signed kernel recovery.
fn needs_android(profile: &str, attached: bool) -> bool {
    requires_adb(profile) && !(attached && profile == "kernel_edl")
}

// Resolve the same destination for Android and an already attached 9008 device.
pub fn destination(p: &Value, choice: Option<&str>) -> Result<String> {
    match kind(p) {
        "kernel_edl" => kernel_edl::select_program(p, choice),
        "stock_kernel" => stock_kernel::select_program(p, choice),
        _ => Ok(rom_programs(p)),
    }
}
impl Plan {
    pub fn capture(profile: &str) -> Result<Self> {
        diagnostics::event("stage=edl_driver_probe");
        let port = edl::preflight()?;
        diagnostics::event(&format!("edl_attached={}", port.is_some()));
        let android = android()?;
        diagnostics::event(match &android {
            Android::Authorized(_) => "adb=authorized",
            Android::Inactive(_) => "adb=inactive",
            Android::Absent => "adb=absent",
        });
        diagnostics::event("stage=usb_location");
        let adb_only = needs_android(profile, port.is_some());
        choose(android, port, adb_only, usb_location::for_adb)
    }

    fn unchanged(&self, current: &Self) -> Result<()> {
        if self != current {
            diagnostics::event("transport_changed_before_reboot=true");
            return Err(edl::CHANGED.into());
        }
        Ok(())
    }

    pub fn connect(
        self,
        p: &Value,
        tx: &Tx,
        recovery: Option<&str>,
        ctl: &prewrite::Control,
    ) -> Result<(edl::Target, String, bool)> {
        let k = kind(p);

        self.unchanged(&Self::capture(k)?)?;
        let program = destination(p, recovery)?;
        let (target, late) = match &self {
            Self::Automatic(id, _) => {
                diagnostics::event("stage=device_eligibility");
                if k == "edl_force49" {
                    for (key, val) in [("ro.product.vendor.device","TB371FC"), ("ro.product.board","spinel"),
                        ("ro.boot.slot_suffix","_a"), ("sys.boot_completed","1"), ("sys.powerctl","")] {
                        if adb(&["-s",id,"shell","getprop",key])? != val {
                            return Err(format!("TB371FC · {key}").into());
                        }
                    }
                    let nodes = adb(&["-s",id,"shell","ls","/dev/block/mapper"])?.to_ascii_lowercase();
                    if nodes.contains("-cow") || nodes.contains("snapshot") {
                        return Err("OTA snapshot".into());
                    }
                } else if k == "kernel_edl" {
                    kernel_edl::preflight(id)?;
                    if let Some(rom) = kernel_edl::recovery_rom(p) {
                        let data = adb(&["-s", id, "shell", "cat", "/sdcard/OTA/current_version.json"])?;
                        let installed: Value = serde_json::from_str(&data)?;
                        if installed["version_code"] != p["edl_recovery"]["min_rom"]
                            || installed["version_name"] != rom
                        {
                            return Err(format!("ROM mismatch · {rom}").into());
                        }
                    }
                } else if k == "stock_kernel" {
                    let (checked, path) = stock_kernel::preflight(p, recovery)?;
                    if &checked != id || path != program {
                        return Err(edl::CHANGED.into());
                    }
                } else if !adb(&["-s", id, "shell", "getprop", "ro.product.device"])?
                    .eq_ignore_ascii_case("TB371FC")
                {
                    return Err("대상 모델 불일치".into());
                }
                self.unchanged(&Self::capture(k)?)?;
                note(tx, 0., edl_prompt(true));
                diagnostics::event("stage=reboot_edl");
                adb(&["-s", id, "reboot", "edl"])?;
                diagnostics::event("stage=wait_9008");
                edl::wait(tx, ctl)?
            }
            Self::Attached(t) => (t.clone(), false),
            Self::Manual(_) => {
                note(tx, 0., edl_prompt(false));
                diagnostics::event("stage=wait_9008");
                edl::wait(tx, ctl)?
            }
        };
        // Firmware mode changes can enumerate on a different controller path.
        // Only recheck the acquired 9008 target within that mode.
        diagnostics::event("stage=edl_target_acquired");
        Ok((target, program, late))
    }
}

fn force_booted(id: &str, digest: &str) -> bool {
    require_adb().ok().as_deref() == Some(id) &&
        [("sys.boot_completed","1"), ("ro.boot.slot_suffix","_a"),
         ("ro.boot.vbmeta.digest",digest)].iter().all(|(key,val)|
            adb(&["-s",id,"shell","getprop",key]).ok().as_deref() == Some(*val))
}

pub fn verify_force_boot(id:&str, digest:&str, prompts:&Sender<manual_port::Prompt>, tx:&Tx) -> Result<String> {
    note(tx,0.99,"새 ROM 부팅 확인 중");
    let until = std::time::Instant::now() + Duration::from_secs(180);
    while std::time::Instant::now() < until {
        thread::sleep(Duration::from_secs(5));
        if !force_booted(id, digest) { continue; }
        note(tx,0.99,"새 ROM 부팅 확인 완료");
        if !manual_port::offer_cleanup(prompts) {
            return Ok("새 ROM 부팅 확인 완료".into());
        }
        let shell = |s:&str| adb(&["-s",id,"shell",s]);
        if !force_booted(id, digest) || shell("am get-current-user")? != "0"
            || shell("cmd user is-user-unlocked")? != "true"
            || shell("ls -A /sdcard/OTA")?.to_ascii_lowercase().lines()
                .any(|s| s.ends_with(".zip") || s == "rollback") {
            return Err("OTA 폴더와 기본 사용자 잠금 해제 상태를 확인하세요.".into());
        }
        if shell("cd /sdcard/OTA && set -C && : > rollback && echo READY")? != "READY" {
            return Err("OTA 폴더와 기본 사용자 잠금 해제 상태를 확인하세요.".into());
        }
        adb(&["-s",id,"reboot"])?;
        return Ok("OTA 패치 제거 요청 완료 · 재부팅 후 확인하세요.".into());
    }
    Ok("기록 완료 · 부팅 미확인".into())
}

pub fn before_transfer(target: &edl::Target) -> Result<()> {
    if android()? != Android::Absent {
        return Err(edl::MULTIPLE.into());
    }
    diagnostics::event("stage=recheck_9008");
    edl::recheck(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use usb_location::fixture;
    // Optional read-only smoke check. Never invoke connect or start a transfer.
    #[test]
    #[ignore = "requires the bundled tools beside the test binary and one authorized TB371FC"]
    fn verify_connected_usb_location_if_requested() {
        assert!(
            std::env::var_os("TB371FC_QA_READ_ONLY_USB").is_some(),
            "Set TB371FC_QA_READ_ONLY_USB to opt in"
        );
        let (tx, _rx) = mpsc::channel();
        let path = diagnostics::begin(1, None, &tx).unwrap();
        let plan = Plan::capture("oneui_full").unwrap();
        assert!(matches!(plan, Plan::Automatic(..)));
        plan.unchanged(&Plan::capture("oneui_full").unwrap())
            .unwrap();
        // End the probe here and exercise the no-write failure report.
        diagnostics::event("qa=simulated_stop_before_reboot");
        assert!(diagnostics::finish(&Err(edl::CHANGED.into()), false));
        let report = fs::read_to_string(&path).unwrap();
        assert!(report.contains("result=failed") && report.matches("matches=1").count() >= 2);
        if let Plan::Automatic(id, _) = plan {
            assert!(!report.contains(&id));
        }
        println!("USB location matched twice and simulated stop was logged without raw serial");
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires one previously attached 9008 device, enumeration only"]
    fn verify_attached_9008_diagnostics() {
        assert!(std::env::var_os("TB371FC_QA_READ_ONLY_USB").is_some());
        let (tx, _rx) = mpsc::channel();
        let path = diagnostics::begin(1, None, &tx).unwrap();
        let plan = Plan::capture("kernel_edl").unwrap();
        assert!(matches!(plan, Plan::Attached(..)));
        plan.unchanged(&Plan::capture("kernel_edl").unwrap())
            .unwrap();
        diagnostics::event("qa=simulated_stop_before_transfer");
        assert!(diagnostics::finish(&Err("test stop".into()), false));
        let report = fs::read_to_string(&path).unwrap();
        assert!(
            report.contains("result=failed") && report.matches("edl_attached=true").count() == 2
        );
        assert!(!report.contains("VID_") && !report.contains("PCIROOT"));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn reject_mixed_transports_and_ambiguous_adb() {
        let single = "List of devices attached\nfirst\tdevice\n";
        assert!(classify(single, "").unwrap() == Android::Authorized("first".into()));
        assert!(classify(single, "second\tfastboot").is_err());
        for extra in ["device", "offline", "unauthorized"] {
            assert!(classify(&format!("{single}second\t{extra}"), "").is_err());
        }
        assert!(classify("", "").is_err());
        assert!(
            classify("List of devices attached\nx unauthorized", "").unwrap()
                == Android::Inactive("x".into())
        );
    }
    #[test]
    fn attached_kernel_requires_an_existing_port_and_no_android() {
        assert!(!needs_android("kernel_edl", true));
        assert!(needs_android("kernel_edl", false));
        assert!(needs_android("stock_kernel", true));
        assert!(choose(
            Android::Absent,
            None,
            needs_android("kernel_edl", false),
            |_| unreachable!()
        )
        .is_err());
    }
    #[test]
    fn never_downgrade_auto_or_stock_restore_to_manual() {
        assert!(requires_adb("kernel_edl") && requires_adb("stock_kernel"));
        assert!(!requires_adb("oneui_full"));
        let authorized = || Android::Authorized("first".into());
        let original = choose(authorized(), None, false, |_| Ok(fixture(1))).unwrap();
        assert!(choose(authorized(), None, false, |_| Err("unmapped".into())).is_err());
        assert!(choose(Android::Absent, None, true, |_| unreachable!()).is_err());
        let inactive = || Android::Inactive("pending".into());
        assert!(choose(inactive(), None, true, |_| unreachable!()).is_err());
        assert!(choose(inactive(), None, false, |_| Err("unmapped".into())).is_err());
        assert!(
            choose(inactive(), None, false, |_| Ok(fixture(7))).unwrap()
                == Plan::Manual(Some(fixture(7)))
        );
        assert!(
            choose(Android::Absent, None, false, |_| unreachable!()).unwrap() == Plan::Manual(None)
        );
        for other in [
            Plan::Manual(None),
            Plan::Automatic("other".into(), fixture(1)),
            Plan::Automatic("first".into(), fixture(2)),
        ] {
            assert!(original.unchanged(&other).is_err());
        }
        assert!(original.unchanged(&original).is_ok());
    }
}
