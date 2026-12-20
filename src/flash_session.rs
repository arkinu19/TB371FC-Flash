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
    let a = adb(&["devices"])?;
    let _guard = monitor::fastboot_guard();
    let f = monitor::list(tool("fastboot.exe").arg("devices")).map_err(|_| "Fastboot 조회 실패")?;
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

impl Plan {
    pub fn capture(profile: &str) -> Result<Self> {
        let port = edl::preflight()?;
        let android = android()?;
        let adb_only = needs_android(profile, port.is_some());
        choose(android, port, adb_only, usb_location::for_adb)
    }

    fn unchanged(&self, current: &Self) -> Result<()> {
        if self != current {
            return Err(edl::CHANGED.into());
        }
        Ok(())
    }

    pub fn connect(
        self,
        p: &Value,
        tx: &Tx,
        recovery: Option<&str>,
    ) -> Result<(edl::Target, String)> {
        let k = kind(p);

        self.unchanged(&Self::capture(k)?)?;
        let mut program = rom_programs(p);
        let target = match &self {
            Self::Automatic(id, _) => {
                if k == "kernel_edl" {
                    program = kernel_edl::preflight(id, p, recovery)?;
                } else if k == "stock_kernel" {
                    let (checked, path) = stock_kernel::preflight(p)?;
                    if &checked != id {
                        return Err(edl::CHANGED.into());
                    }
                    program = path.to_owned();
                } else if !adb(&["-s", id, "shell", "getprop", "ro.product.device"])?
                    .eq_ignore_ascii_case("TB371FC")
                {
                    return Err("대상 모델 불일치".into());
                }
                self.unchanged(&Self::capture(k)?)?;
                note(tx, 0., edl_prompt(true));
                adb(&["-s", id, "reboot", "edl"])?;
                edl::wait(tx)?
            }
            Self::Attached(t) => {
                // No default XML for a kernel. Resolve one after reading both partitions.
                if k == "kernel_edl" {
                    program.clear();
                }
                t.clone()
            }
            Self::Manual(_) => {
                note(tx, 0., edl_prompt(false));
                edl::wait(tx)?
            }
        };
        Ok((target, program))
    }
}

pub fn before_transfer(target: &edl::Target) -> Result<()> {
    if android()? != Android::Absent {
        return Err(edl::MULTIPLE.into());
    }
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
        let plan = Plan::capture("oneui_full").unwrap();
        assert!(matches!(plan, Plan::Automatic(..)));
        plan.unchanged(&Plan::capture("oneui_full").unwrap())
            .unwrap();
        println!("USB location matched across two ADB enumerations");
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
