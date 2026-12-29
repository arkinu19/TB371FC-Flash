//! Read Windows PnP state without opening the serial port or starting PowerShell.
use super::*;
use std::time::Instant;
use usb_location::Location;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;

const HARDWARE: &str = r"USB\VID_05C6&PID_9008";
pub const INSTALL: &str =
    "9008 드라이버가 없습니다. 상단의 ‘9008 드라이버 설치’를 누르고 관리자 권한을 승인하세요.";
pub const REPAIR: &str =
    "9008 포트를 사용할 수 없습니다. USB를 다시 연결하고 장치 관리자에서 드라이버를 확인하세요.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Ready,
    Missing,
    Problem,
    Unknown,
}
impl Driver {
    pub fn message(self) -> &'static str {
        match self {
            Self::Ready => "9008 드라이버 설치됨",
            Self::Missing => INSTALL,
            Self::Problem => REPAIR,
            Self::Unknown => "9008 드라이버 조회 실패",
        }
    }
}

fn inf_text(bytes: &[u8]) -> String {
    if let Some(data) = bytes.strip_prefix(&[0xff, 0xfe]) {
        String::from_utf16_lossy(
            &data
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

// With no device present, look for a published serial driver that actually
// lists this hardware ID. The bundled INF beside the app is not evidence.
fn supports_9008(text: &str) -> bool {
    let (mut ports, mut matched) = (false, false);
    let mut x86 = false;
    for line in text.lines() {
        let line = line.split(';').next().unwrap().trim();
        if line.starts_with('[') {
            x86 = line.to_ascii_lowercase().contains(".ntx86");
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("Class") {
            ports |= value.trim().trim_matches('"').eq_ignore_ascii_case("Ports");
        } else if !x86 {
            matched |= value
                .split(',')
                .skip(1)
                .any(|id| id.trim().trim_matches('"').eq_ignore_ascii_case(HARDWARE));
        }
    }
    ports && matched
}

/// The driver programs an INF starts, and those of them it brings along.
fn programs(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut started, mut shipped) = (Vec::new(), Vec::new());
    let mut files = false;
    for line in text.lines() {
        let line = line.split(';').next().unwrap().trim().to_ascii_lowercase();
        if line.starts_with('[') {
            files = line.starts_with("[sourcedisksfiles") && !line.contains(".x86");
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim().trim_matches('"'), value.trim().trim_matches('"'));
        if files && key.ends_with(".sys") {
            shipped.push(key.to_owned());
        } else if key == "servicebinary" {
            let name = value.rsplit(['\\', '/']).next().unwrap_or_default();
            if name.ends_with(".sys") {
                started.push(name.to_owned());
            }
        }
    }
    shipped.retain(|name| started.contains(name));
    (started, shipped)
}

/// Whether a folder of the driver store holds this file with something in it.
fn holds(dir: &Path, name: &str, depth: usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| match entry.metadata() {
        Ok(meta) if meta.is_dir() => depth > 0 && holds(&entry.path(), name, depth - 1),
        Ok(meta) => meta.len() > 0 && entry.file_name().to_string_lossy().eq_ignore_ascii_case(name),
        Err(_) => false,
    })
}

/// An INF alone starts nothing. The driver itself has to be in the store, or in
/// the Windows folder when the INF uses one that comes with Windows.
fn complete(text: &str, store: &Path, windows: &Path) -> bool {
    let (started, shipped) = programs(text);
    if shipped.is_empty() {
        started.iter().any(|name| holds(windows, name, 0))
    } else {
        shipped.iter().any(|name| holds(store, name, 4))
    }
}

/// The folder Windows keeps the package of a published INF in, if it still does.
fn store_folder(inf: &Path) -> std::result::Result<Option<PathBuf>, u32> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    const NOT_FOUND: u32 = 1168;
    let name: Vec<u16> = inf.as_os_str().encode_wide().chain([0]).collect();
    let mut path = [0u16; 1024];
    let mut size = 0;
    // SAFETY: name is terminated, the length is the buffer's, in UTF-16 units.
    let found = unsafe {
        SetupGetInfDriverStoreLocationW(
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            path.as_mut_ptr(),
            path.len() as u32,
            &mut size,
        )
    };
    if found == 0 {
        // SAFETY: only reads the error of the call above.
        return match unsafe { windows_sys::Win32::Foundation::GetLastError() } {
            NOT_FOUND | 2 | 3 => Ok(None),
            code => Err(code),
        };
    }
    let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
    let path = PathBuf::from(std::ffi::OsString::from_wide(&path[..end]));
    Ok(path.parent().map(Path::to_owned))
}

/// Read what the store holds, not only what the published copy says.
fn usable(text: &str, inf: &Path, windows: &Path) -> Driver {
    match store_folder(inf) {
        Ok(Some(dir)) if complete(text, &dir, windows) => Driver::Ready,
        Ok(found) => {
            diagnostics::event(&format!("edl_driver_store=incomplete folder={}", found.is_some()));
            Driver::Missing
        }
        Err(code) => {
            diagnostics::event(&format!("edl_driver_store=failed code={code}"));
            Driver::Unknown
        }
    }
}

fn inf_folder() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("SystemRoot")?).join("INF"))
}

fn published_driver() -> Driver {
    let Some(folder) = inf_folder() else {
        return Driver::Unknown;
    };
    let windows = folder.with_file_name("System32").join("drivers");
    let Ok(entries) = fs::read_dir(&folder) else {
        return Driver::Unknown;
    };
    let mut result = Driver::Missing;
    for entry in entries {
        let Ok(entry) = entry else {
            result = Driver::Unknown;
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("oem") || !name.ends_with(".inf") {
            continue;
        }
        match fs::read(entry.path()) {
            Ok(data) => {
                let text = inf_text(&data);
                if supports_9008(&text) {
                    match usable(&text, &entry.path(), &windows) {
                        Driver::Ready => return Driver::Ready,
                        Driver::Unknown => result = Driver::Unknown,
                        _ => {}
                    }
                }
            }
            Err(_) => result = Driver::Unknown,
        }
    }
    result
}

fn port_name(name: &str) -> Option<String> {
    let (_, end) = name.rsplit_once("(COM")?;
    let n = end.strip_suffix(')')?;
    if !n.bytes().all(|b| b.is_ascii_digit()) || n.parse::<u16>().ok()? == 0 {
        return None;
    }
    Some(format!("COM{n}"))
}

pub(crate) fn device_ids() -> Result<Vec<u16>> {
    let filter = windows_sys::core::w!("USB");
    let flags = CM_GETIDLIST_FILTER_PRESENT | CM_GETIDLIST_FILTER_ENUMERATOR;
    for _ in 0..3 {
        let mut size = 0;
        // SAFETY: filter is a static terminated string, size is in UTF-16 units.
        let rc = unsafe { CM_Get_Device_ID_List_SizeW(&mut size, filter, flags) };
        if rc != CR_SUCCESS {
            diagnostics::event(&format!("CM_Get_Device_ID_List_SizeW cm=0x{rc:08X}"));
            break;
        }
        let mut ids = vec![0u16; size as usize];
        match unsafe { CM_Get_Device_ID_ListW(filter, ids.as_mut_ptr(), size, flags) } {
            CR_SUCCESS => return Ok(ids),
            CR_BUFFER_SMALL => {
                diagnostics::event("usb_enumeration=hotplug_retry");
                continue;
            }
            rc => {
                diagnostics::event(&format!("CM_Get_Device_ID_ListW cm=0x{rc:08X}"));
                break;
            }
        }
    }
    Err("9008 조회 실패".into())
}

fn registered_port(node: u32) -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let mut key = std::ptr::null_mut();
    // Open only this present device's existing hardware key, read-only.
    if unsafe {
        CM_Open_DevNode_Key(
            node,
            KEY_QUERY_VALUE,
            0,
            RegDisposition_OpenExisting,
            &mut key,
            CM_REGISTRY_HARDWARE,
        )
    } != CR_SUCCESS
    {
        return None;
    }
    let mut data = [0u16; 32];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    // SAFETY: key was opened above, both pointers remain valid for this call.
    let rc = unsafe {
        let rc = RegGetValueW(
            key,
            std::ptr::null(),
            windows_sys::core::w!("PortName"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        );
        RegCloseKey(key);
        rc
    };
    if rc != 0 {
        return None;
    }
    Some(
        String::from_utf16(&data)
            .ok()?
            .trim_end_matches('\0')
            .to_ascii_uppercase(),
    )
}

fn active_port(
    status: u32,
    problem: u32,
    name: &str,
    registered: Option<&str>,
) -> std::result::Result<String, Driver> {
    if status & DN_HAS_PROBLEM != 0 && problem == CM_PROB_FAILED_INSTALL {
        return Err(Driver::Missing);
    }
    if status & (DN_STARTED | DN_HAS_PROBLEM) != DN_STARTED {
        return Err(Driver::Problem);
    }
    port_name(name)
        .filter(|port| Some(port.as_str()) == registered)
        .ok_or(Driver::Problem)
}

pub const CHANGED: &str = "USB 연결 위치나 대상 기기가 바뀌었습니다. 처음부터 다시 확인하세요.";
pub const LINK_LOST: &str = "Windows에서 9008 포트를 찾을 수 없습니다. USB 연결과 드라이버를 확인하고 9008에 다시 진입하세요.";
pub const MULTIPLE: &str = "다른 USB 기기를 분리하세요.";
const QUERY: &str = "9008 조회 실패";

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub port: String,
    pub location: Location,
    // Never log the Windows device instance ID.
    instance: String,
}

#[cfg(test)]
pub fn fixture(port: &str, location: u32) -> Target {
    Target {
        port: port.into(),
        location: usb_location::fixture(location),
        instance: "instance".into(),
    }
}

enum Probe {
    Empty,
    Pending(Driver),
    Multiple,
    Connected(Target),
}

fn match_id(id: &str) -> bool {
    let Some((model, serial)) = id.rsplit_once('\\') else {
        return false;
    };
    if serial.is_empty() {
        return false;
    }
    let Some(suffix) = model.strip_prefix(HARDWARE) else {
        return false;
    };
    suffix.is_empty()
        || suffix
            .strip_prefix("&MI_")
            .is_some_and(|n| n.len() == 2 && n.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn probe() -> Result<Probe> {
    let ids = device_ids()?;
    let mut nodes = Vec::new();
    let mut parents = Vec::new();
    for id in ids.split_inclusive(|&c| c == 0) {
        if id.last() != Some(&0) {
            return Err(QUERY.into());
        }
        let instance = String::from_utf16_lossy(&id[..id.len() - 1]).to_ascii_uppercase();
        if !match_id(&instance) {
            continue;
        }
        let mut node = 0;
        // SAFETY: id includes the NUL terminator and output pointers are live.
        if unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) }
            != CR_SUCCESS
        {
            return Err(QUERY.into());
        }
        if instance.starts_with(&format!("{HARDWARE}&MI_")) {
            let mut parent = 0;
            if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
                return Err(QUERY.into());
            }
            parents.push(parent);
        }
        nodes.push((node, instance));
    }
    // The composite parent and its interface describe one physical device.
    // Never choose between two candidate interfaces or devices.
    nodes.retain(|(n, _)| !parents.contains(n));
    if nodes.len() > 1 {
        return Ok(Probe::Multiple);
    }
    let Some((node, instance)) = nodes.pop() else {
        return Ok(Probe::Empty);
    };
    let (mut status, mut problem) = (0, 0);
    if unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) } != CR_SUCCESS {
        return Err(QUERY.into());
    }
    let mut name = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&name) as u32;
    // SAFETY: buffer length is in bytes, label conversion stays inside the array.
    let rc = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            CM_DRP_FRIENDLYNAME,
            std::ptr::null_mut(),
            name.as_mut_ptr().cast(),
            &mut bytes,
            0,
        )
    };
    let label = if rc == CR_SUCCESS {
        String::from_utf16_lossy(&name)
    } else {
        String::new()
    };
    match active_port(
        status,
        problem,
        label.trim_end_matches('\0'),
        registered_port(node).as_deref(),
    ) {
        Ok(port) => Ok(Probe::Connected(Target {
            port,
            location: usb_location::for_node(node)?,
            instance,
        })),
        Err(d) => Ok(Probe::Pending(d)),
    }
}

fn single(state: Probe) -> Result<Option<Target>> {
    match state {
        Probe::Connected(t) => Ok(Some(t)),
        Probe::Empty => Ok(None),
        Probe::Multiple => Err(MULTIPLE.into()),
        Probe::Pending(d) => Err(d.message().into()),
    }
}

pub fn ports() -> Result<Vec<String>> {
    Ok(single(probe()?)?.into_iter().map(|t| t.port).collect())
}

// Recheck on the worker. The UI's cached status never authorizes a reboot.
fn checked(state: Probe, published: impl FnOnce() -> Driver) -> Result<Option<Target>> {
    let current = single(state)?;
    if current.is_none() {
        let d = published();
        if d != Driver::Ready {
            return Err(d.message().into());
        }
    }
    Ok(current)
}

pub fn preflight() -> Result<Option<Target>> {
    let state = probe()?;
    match &state {
        Probe::Pending(d) => diagnostics::event(&format!("edl_pending={d:?}")),
        Probe::Multiple => diagnostics::event("edl_multiple=true"),
        Probe::Connected(_) => diagnostics::event("edl_driver=connected"),
        Probe::Empty => {}
    }
    checked(state, || {
        let d = published_driver();
        diagnostics::event(&format!("edl_driver={d:?}"));
        d
    })
}

pub fn recheck(target: &Target) -> Result<()> {
    verify_snapshot(target, probe()?)
}

fn verify_snapshot(target: &Target, state: Probe) -> Result<()> {
    match single(state)? {
        None => {
            diagnostics::event("edl_recheck=missing");
            Err(LINK_LOST.into())
        }
        Some(current) if &current != target => {
            diagnostics::event("edl_recheck=changed");
            Err(CHANGED.into())
        }
        Some(_) => Ok(()),
    }
}

pub fn scan(refresh: bool) -> (std::result::Result<String, String>, Driver) {
    let driver = match probe() {
        Ok(Probe::Empty) => None,
        Ok(Probe::Connected(t)) => return (Ok(t.port), Driver::Ready),
        Ok(Probe::Multiple) => {
            return (
                Err("9008 장치가 여러 대입니다. 한 대만 연결하세요.".into()),
                Driver::Unknown,
            )
        }
        Ok(Probe::Pending(d)) => Some(d),
        Err(e) => return (Err(e.to_string()), Driver::Unknown),
    };
    let driver = driver.unwrap_or_else(|| {
        type Seen = (Instant, Option<std::time::SystemTime>, Driver);
        static CACHE: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        // Adding or removing a driver changes this folder.
        let changed = inf_folder().and_then(|dir| fs::metadata(dir).ok()?.modified().ok());
        if let Some((at, seen, value)) = *cache {
            if !refresh && seen == changed && at.elapsed() < Duration::from_secs(30) {
                return value;
            }
        }
        let value = published_driver();
        *cache = Some((Instant::now(), changed, value));
        value
    });
    let status = match driver {
        Driver::Missing => "설치 필요".into(),
        Driver::Problem => "포트 오류".into(),
        _ => String::new(),
    };
    (Ok(status), driver)
}

/// The same tablet after a reset of its 9008 state, which may give it another COM
/// port. None if it does not come back.
pub fn again(old: &Target, ctl: &prewrite::Control) -> Result<Option<Target>> {
    // Windows may still list the old connection for a moment.
    thread::sleep(Duration::from_secs(2));
    let start = Instant::now();
    while !ctl.cancelled() && start.elapsed() < Duration::from_secs(30) {
        if let Some(target) = came_back(old, probe())? {
            return Ok(Some(target));
        }
        thread::sleep(Duration::from_millis(400));
    }
    Ok(None)
}

/// Nobody is asked here, so only the same USB port counts as the same tablet.
fn came_back(old: &Target, state: Result<Probe>) -> Result<Option<Target>> {
    match state {
        Ok(Probe::Multiple) => Err(MULTIPLE.into()),
        Ok(Probe::Connected(t)) if t.location != old.location => Err(CHANGED.into()),
        Ok(Probe::Connected(t)) => Ok(Some(t)),
        _ => Ok(None),
    }
}

const RECONFIRM_AFTER: Duration = Duration::from_secs(90);
const SLOW: &str = "Windows에서 9008 포트를 준비 중입니다. USB 연결을 유지하세요.";

// A late device requires an explicit COM-port confirmation before transfer.
fn poll(state: Result<Probe>, elapsed: Duration) -> Result<Option<(Target, bool)>> {
    match state {
        Ok(Probe::Multiple) => Err(MULTIPLE.into()),
        Ok(Probe::Connected(t)) => Ok(Some((t, elapsed >= RECONFIRM_AFTER))),
        _ => Ok(None),
    }
}

pub fn wait(tx: &Tx, ctl: &prewrite::Control) -> Result<(Target, bool)> {
    ctl.run(prewrite::Phase::Wait, || wait_for_device(tx, ctl))
}

fn wait_for_device(tx: &Tx, ctl: &prewrite::Control) -> Result<(Target, bool)> {
    let start = Instant::now();
    let mut warned = false;
    let mut reported = false;
    loop {
        if ctl.cancelled() { return Err("Cancelled".into()); }
        let state = probe();
        let elapsed = start.elapsed();
        if !warned
            && elapsed >= Duration::from_secs(5)
            && matches!(state, Err(_) | Ok(Probe::Pending(_)))
        {
            note(tx, 0., SLOW);
            warned = true;
        }
        if !reported && elapsed >= Duration::from_secs(15) {
            if let Some(reason) = match &state {
                Ok(Probe::Pending(driver)) => Some(driver.message()),
                Err(_) => Some(QUERY),
                _ => None,
            } {
                note(tx, 0., format!("대기를 중단한 후 확인하세요. · {reason}"));
                reported = true;
            }
        }
        if let Some(target) = poll(state, elapsed)? {
            return Ok(target);
        }
        thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_serial_inf_and_matching_hardware() {
        let sample = format!(
            "[Version]\nClass = Ports\n[Q.NTamd64]\n%name% = install, {HARDWARE} ; QDLoader"
        );
        assert!(supports_9008(&inf_text(sample.as_bytes())));
        let wide = format!("\u{feff}{sample}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert!(supports_9008(&inf_text(&wide)));
        for invalid in [
            sample.replace("Ports", "USB"),
            sample.replace("9008", "900E"),
            sample.replace("NTamd64", "NTx86"),
            sample.replace("%name%", ";%name%"),
        ] {
            assert!(!supports_9008(&invalid));
        }
    }

    #[test]
    fn an_inf_without_its_driver_is_not_installed() {
        let own = "[SourceDisksFiles.x86]\nold.sys = 1\n[SourceDisksFiles.amd64]\n\
            QCUSBSER.sys = 1001\nextra.sys = 1\n[S]\nServiceBinary = %12%\\qcusbser.sys ; x\n";
        assert_eq!(programs(own), (vec!["qcusbser.sys".into()], vec!["qcusbser.sys".into()]));
        let temp = tempfile::tempdir().unwrap();
        let (store, windows) = (temp.path().join("store"), temp.path().join("drivers"));
        let deep = store.join("serial").join("amd64");
        // The package is gone from the store.
        assert!(!complete(own, &store, &windows));
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(&windows).unwrap();
        // The INF is left, the driver is not. A copy elsewhere does not count.
        fs::write(store.join("qcser.inf"), own).unwrap();
        fs::write(deep.join("extra.sys"), "x").unwrap();
        fs::write(windows.join("qcusbser.sys"), "x").unwrap();
        assert!(!complete(own, &store, &windows));
        fs::write(deep.join("qcusbser.sys"), "").unwrap();
        assert!(!complete(own, &store, &windows));
        fs::write(deep.join("qcusbser.sys"), "x").unwrap();
        assert!(complete(own, &store, &windows));

        // An INF may also start the serial driver that comes with Windows.
        let inbox = "[S]\nServiceBinary = %12%\\usbser.sys\n";
        assert!(!complete(inbox, &store, &windows));
        fs::write(windows.join("usbser.sys"), "x").unwrap();
        assert!(complete(inbox, &store, &windows));
        assert!(!complete("[Version]\nClass = Ports\n", &store, &windows));
    }

    #[test]
    fn a_published_name_that_is_not_there_has_no_store_folder() {
        let inf = inf_folder().unwrap().join("oem99999.inf");
        assert_eq!(store_folder(&inf), Ok(None));
    }

    #[test]
    fn attached_device_needs_healthy_com_port() {
        let label = "Qualcomm HS-USB QDLoader 9008 (COM12)";
        assert_eq!(
            active_port(DN_STARTED, 0, label, Some("COM12")),
            Ok("COM12".into())
        );
        assert_eq!(
            active_port(DN_STARTED, 0, label, Some("COM14")),
            Err(Driver::Problem)
        );
        assert_eq!(
            active_port(DN_STARTED, 0, label, None),
            Err(Driver::Problem)
        );
        assert_eq!(
            active_port(DN_HAS_PROBLEM, 28, "QUSB_BULK", None),
            Err(Driver::Missing)
        );
        assert_eq!(
            active_port(DN_HAS_PROBLEM, 10, label, Some("COM12")),
            Err(Driver::Problem)
        );
        for bad in ["QUSB_BULK", "(COM0)", "(COM12a)", "(COM-1)"] {
            assert_eq!(active_port(DN_STARTED, 0, bad, None), Err(Driver::Problem));
        }
    }

    #[test]
    fn composite_hardware_id_boundary() {
        assert!(match_id(r"USB\VID_05C6&PID_9008\TEST"));
        assert!(match_id(r"USB\VID_05C6&PID_9008&MI_00\TEST"));
        assert!(!match_id(r"USB\VID_05C6&PID_90080\TEST"));
        assert!(!match_id(r"USB\VID_05C6&PID_9008&MI_ZZ\TEST"));
    }

    fn target(n: u32) -> Target {
        fixture("COM5", n)
    }

    #[test]
    fn driver_required_even_before_edl_is_present() {
        for state in [Driver::Missing, Driver::Problem, Driver::Unknown] {
            assert!(checked(Probe::Empty, || state).is_err());
            assert!(checked(Probe::Pending(state), || Driver::Ready).is_err());
        }
        assert!(checked(Probe::Empty, || Driver::Ready).unwrap().is_none());
        assert!(checked(Probe::Connected(target(1)), || panic!())
            .unwrap()
            .is_some());
        assert!(checked(Probe::Multiple, || Driver::Ready).is_err());
    }

    #[test]
    fn delayed_driver_and_transient_pnp_do_not_expire() {
        for (t, s) in [
            (0, Ok(Probe::Empty)),
            (6, Ok(Probe::Pending(Driver::Missing))),
            (30, Err(QUERY.into())),
            (60, Ok(Probe::Pending(Driver::Problem))),
        ] {
            assert!(poll(s, Duration::from_secs(t)).unwrap().is_none());
        }
        assert!(
            poll(Ok(Probe::Connected(target(1))), Duration::from_secs(89))
                .unwrap()
                .is_some()
        );
        for state in [
            Ok(Probe::Empty),
            Ok(Probe::Pending(Driver::Missing)),
            Err(QUERY.into()),
        ] {
            assert!(poll(state, Duration::from_secs(600)).unwrap().is_none());
        }
        assert!(poll(Ok(Probe::Connected(target(1))), Duration::from_secs(600)).unwrap().unwrap().1);
    }

    #[test]
    fn a_reset_tablet_is_found_at_its_usb_port_only() {
        let back = Target { port: "COM9".into(), instance: "other".into(), ..target(1) };
        assert!(came_back(&target(1), Ok(Probe::Connected(back.clone()))).unwrap() == Some(back));
        assert!(came_back(&target(1), Ok(Probe::Connected(target(2)))).is_err());
        assert!(came_back(&target(1), Ok(Probe::Multiple)).is_err());
        for state in [Ok(Probe::Empty), Ok(Probe::Pending(Driver::Problem)), Err(QUERY.into())] {
            assert!(came_back(&target(1), state).unwrap().is_none());
        }
    }

    #[test]
    fn capture_single_edl_target_at_any_usb_location() {
        for connected in [target(1), target(2)] {
            let captured = poll(Ok(Probe::Connected(connected.clone())), Duration::ZERO).unwrap();
            assert!(captured == Some((connected, false)));
        }
        assert!(poll(Ok(Probe::Multiple), Duration::ZERO).is_err());
    }

    #[test]
    fn refuse_replacement_before_write() {
        let original = target(1);
        assert!(verify_snapshot(&original, Probe::Connected(target(1))).is_ok());
        for changed in [
            Target {
                instance: "other".into(),
                ..target(1)
            },
            Target {
                port: "COM7".into(),
                ..target(1)
            },
            target(2),
        ] {
            assert!(verify_snapshot(&original, Probe::Connected(changed)).is_err());
        }
        assert_eq!(verify_snapshot(&original, Probe::Empty).unwrap_err().to_string(), LINK_LOST);
        assert!(verify_snapshot(&original, Probe::Multiple).is_err());
    }

    #[test]
    #[ignore = "checks the current Windows PnP and driver state"]
    fn windows_probe() {
        let (ports, driver) = scan(true);
        println!("EDL {ports:?} driver {driver:?}");
        assert!(ports.is_ok());
    }
}
