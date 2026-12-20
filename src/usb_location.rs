//! Identify a physical USB port within the current transport mode. Keep identifiers out of diagnostics.
use super::*;
use crate::diagnostics::event;

fn reject(reason: &str) -> Box<dyn std::error::Error> {
    event(&format!("USB location rejected reason={reason}"));
    UNKNOWN.into()
}
fn cm(stage: &str, rc: u32) -> Result<()> {
    if rc != CR_SUCCESS {
        return Err(reject(&format!("{stage} cm=0x{rc:08X}")));
    }
    Ok(())
}
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::*,
    Properties::{DEVPKEY_Device_LocationPaths, DEVPROP_TYPE_STRING_LIST},
};

const UNKNOWN: &str =
    "USB 연결 위치를 확인할 수 없습니다. 대상 기기만 같은 포트에 다시 연결하세요.";

#[derive(Clone, PartialEq, Eq)]
pub struct Location(Vec<String>);

#[cfg(test)]
pub fn fixture(n: u32) -> Location {
    Location(vec![format!("PCIROOT(0)#PCI(1400)#USBROOT(0)#USB({n})")])
}

fn strings(data: &[u16]) -> Result<Vec<String>> {
    // CM may leave extra zero padding if the list shrank after the size query.
    if !data.ends_with(&[0, 0]) {
        return Err(reject("multi_sz_terminator"));
    }
    let end = data
        .iter()
        .rposition(|&c| c != 0)
        .ok_or_else(|| reject("multi_sz_empty"))?;
    data[..=end]
        .split(|&c| c == 0)
        .map(|s| {
            if s.is_empty() {
                return Err(reject("multi_sz_entry_empty"));
            }
            String::from_utf16(s).map_err(|_| reject("multi_sz_encoding"))
        })
        .collect()
}

struct Usb<'a> {
    hardware: String,
    instance: &'a str,
    interface: bool,
}

fn usb(id: &str) -> Option<Usb<'_>> {
    let (bus, rest) = id.split_once('\\')?;
    let (device, instance) = rest.split_once('\\')?;
    if !bus.eq_ignore_ascii_case("USB") || instance.is_empty() || instance.contains('\\') {
        return None;
    }
    let device = device.to_ascii_uppercase();
    let mut fields = device.split('&');
    let vid = fields.next()?.strip_prefix("VID_")?;
    let pid = fields.next()?.strip_prefix("PID_")?;
    let hex = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex(vid, 4) || !hex(pid, 4) {
        return None;
    }
    let interface = match fields.next() {
        None => false,
        Some(mi) if hex(mi.strip_prefix("MI_")?, 2) && fields.next().is_none() => true,
        _ => return None,
    };
    Some(Usb {
        hardware: format!("{vid}:{pid}"),
        instance,
        interface,
    })
}

fn adb_id(serial: &str, ids: &[u16]) -> Result<String> {
    // Reject network endpoints and Windows-generated instance IDs such as 5&...&0&1.
    if serial.is_empty()
        || !serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(reject("adb_transport_not_usb_serial"));
    }
    let mut found = None;
    let mut physical = 0;
    let mut matches = 0;
    let mut interfaces = 0;
    let mut exact = false;
    for id in strings(ids)? {
        let Some(device) = usb(&id) else { continue };
        if device.interface {
            interfaces += 1;
            continue;
        }
        physical += 1;
        if device.instance.eq_ignore_ascii_case(serial) {
            matches += 1;
            exact |= device.instance == serial;
            found = Some(id);
        }
    }
    event(&format!("USB adb_lookup physical={physical} interfaces={interfaces} matches={matches} exact_case={exact}"));
    if matches > 1 {
        return Err(reject("adb_multiple_physical_matches"));
    }
    found.ok_or_else(|| reject("adb_no_physical_match"))
}

fn device_id(node: u32) -> Result<String> {
    let mut data = [0u16; MAX_DEVICE_ID_LEN as usize];
    // SAFETY: the output length is in UTF-16 units and includes room for the terminator.
    cm("CM_Get_Device_IDW", unsafe {
        CM_Get_Device_IDW(node, data.as_mut_ptr(), data.len() as u32, 0)
    })?;
    let end = data
        .iter()
        .position(|&c| c == 0)
        .ok_or_else(|| reject("device_id_terminator"))?;
    String::from_utf16(&data[..end]).map_err(|_| reject("device_id_encoding"))
}

fn location(data: &[u16]) -> Result<Location> {
    // Keep full controller and hub paths. Windows can supply alternate ACPI paths too.
    let mut paths = Vec::new();
    let mut first_chain = None;
    for path in strings(data)? {
        let path = path.to_ascii_uppercase();
        let Some((host, chain)) = path.split_once("#USBROOT(") else {
            continue;
        };
        // Host aliases can differ, but they must describe the same root and port chain.
        if first_chain.get_or_insert_with(|| chain.to_owned()).as_str() != chain {
            return Err(reject("conflicting_port_chains"));
        }
        let (root, ports) = chain
            .split_once(")#")
            .ok_or_else(|| reject("missing_port_chain"))?;
        if host.is_empty()
            || root.parse::<u32>().is_err()
            || !ports.split('#').all(|part| {
                part.strip_prefix("USB(")
                    .and_then(|n| n.strip_suffix(')'))
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_some_and(|n| n > 0)
            })
        {
            return Err(reject("invalid_port_chain"));
        }
        paths.push(path);
    }
    paths.sort_unstable();
    paths.dedup();
    if paths.is_empty() {
        return Err(reject("no_usb_root_path"));
    }
    // Preserve the entire PCI controller path. A redundant ACPI alias may be
    // present in one enumeration only. Never compare port numbers in isolation.
    let pci = paths.iter().filter(|p| p.starts_with("PCIROOT(")).count();
    event(&format!(
        "USB location paths={} pci_paths={pci}",
        paths.len()
    ));
    if pci > 1 {
        return Err(reject("conflicting_pci_controllers"));
    }
    if pci == 1 {
        paths.retain(|p| !p.starts_with("ACPI("));
    }
    Ok(Location(paths))
}

fn physical_location(node: u32, expected_id: &str) -> Result<Location> {
    let mut data = [0u16; 4096];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    let mut kind = 0;
    // SAFETY: the aligned output array is writable for the supplied byte count.
    // Treat a larger property as unavailable, never compare a truncated path.
    let rc = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_LocationPaths,
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut bytes,
            0,
        )
    };
    cm("CM_Get_DevNode_PropertyW.LocationPaths", rc)?;
    if kind != DEVPROP_TYPE_STRING_LIST || bytes % 2 != 0 {
        return Err(reject(&format!(
            "invalid_property type={kind} bytes={bytes}"
        )));
    }
    if !device_id(node)?.eq_ignore_ascii_case(expected_id) {
        return Err(reject("device_changed"));
    }
    location(
        data.get(..bytes as usize / 2)
            .ok_or_else(|| reject("location_oversized"))?,
    )
}

pub fn for_adb(serial: &str) -> Result<Location> {
    let ids = edl::device_ids().inspect_err(|_| event("USB enumeration failed"))?;
    let id = adb_id(serial, &ids)?;
    let wide: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut node = 0;
    // SAFETY: wide is NUL-terminated and node is writable. No phantom nodes.
    cm("CM_Locate_DevNodeW", unsafe {
        CM_Locate_DevNodeW(&mut node, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL)
    })?;
    physical_location(node, &id)
}

pub fn for_node(node: u32) -> Result<Location> {
    let id = device_id(node)?;
    let device = usb(&id).ok_or_else(|| reject("edl_invalid_device"))?;
    if !device.interface {
        return physical_location(node, &id);
    }
    // Only ascend from a composite interface to its physical device, never to a hub.
    let mut parent = 0;
    // SAFETY: parent is a live writable DEVINST.
    cm("CM_Get_Parent", unsafe {
        CM_Get_Parent(&mut parent, node, 0)
    })?;
    let parent_id = device_id(parent)?;
    let physical = usb(&parent_id).ok_or_else(|| reject("edl_invalid_parent"))?;
    if physical.interface
        || physical.hardware != device.hardware
        || !device_id(node)?.eq_ignore_ascii_case(&id)
    {
        return Err(reject("edl_parent_mismatch"));
    }
    physical_location(parent, &parent_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<u16> {
        items
            .iter()
            .flat_map(|s| s.encode_utf16().chain([0]))
            .chain([0])
            .collect()
    }

    #[test]
    fn diagnostic_identifies_usb_failure_without_serial() {
        let (tx, _rx) = mpsc::channel();
        let file = diagnostics::begin(1, None, &tx).unwrap();
        let err = adb_id("PRIVATE_SERIAL", &list(&[r"USB\VID_1234&PID_5678\OTHER"])).unwrap_err();
        assert!(diagnostics::finish(&Err(err), false));
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("adb_no_physical_match")
                && text.contains("matches=0")
                && text.contains("result=failed")
        );
        assert!(!text.contains("PRIVATE_SERIAL") && !text.contains("OTHER"));
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn exact_unique_physical_instance() {
        let parent = r"USB\VID_17EF&PID_0001\ABC123";
        let child = r"USB\VID_17EF&PID_0001&MI_01\ABC123";
        let other = r"USB\VID_1234&PID_0002\ABC123";
        let ids = list(&[child, parent, r"USB\VID_17EF&PID_0001\ABC1234"]);
        assert!(adb_id("ABC123", &ids).unwrap() == parent);
        assert_eq!(adb_id("abc123", &ids).unwrap(), parent);
        for bad in ["ABC", "", "5&0&1", "host:5555"] {
            assert!(adb_id(bad, &ids).is_err());
        }
        assert!(adb_id("ABC123", &list(&[child])).is_err());
        assert!(adb_id("ABC123", &list(&[parent, other])).is_err());
        assert!(adb_id("ABC123", &list(&[parent, &other.to_lowercase()])).is_err());
        assert!(usb(child).unwrap().interface);
        assert!(usb(child).unwrap().hardware == usb(parent).unwrap().hardware);
        assert!(usb(r"USB\ROOT_HUB30\ABC123").is_none());
        assert!(adb_id("5&0&1", &list(&[r"USB\VID_17EF&PID_0001\5&0&1"])).is_err());
        assert!(adb_id("host:5555", &list(&[r"USB\VID_17EF&PID_0001\host:5555"])).is_err());
    }

    #[test]
    fn pci_alias_requires_same_controller_and_ports() {
        let pci = "PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(3)";
        let other = "PCIROOT(0)#PCI(1500)#USBROOT(0)#USB(3)";
        let acpi = "ACPI(_SB_)#ACPI(XHC_)#USBROOT(0)#USB(3)";
        let both = location(&list(&[pci, acpi])).unwrap();
        assert!(both == fixture(3));
        assert!(both != location(&list(&[other, acpi])).unwrap());
        assert!(location(&list(&[pci, other])).is_err());
        assert!(location(&list(&[pci, &acpi.replace("USB(3)", "USB(1)")])).is_err());
    }
    #[test]
    fn compare_full_port_chain() {
        let path = "PCIROOT(0)#PCI(1400)#USBROOT(0)#USB(3)";
        let port = location(&list(&["ACPI(_SB_)#ACPI(XHC_)", &path.to_lowercase()])).unwrap();
        assert!(port == fixture(3));
        assert!(port != fixture(2));
        assert!(port != location(&list(&[&format!("{path}#USB(3)")])).unwrap());
        assert!(port != location(&list(&[&path.replace("1400", "1200")])).unwrap());
        for bad in [
            "",
            "USB(3)",
            "PCI(0)#USBROOT(0)",
            "PCI(0)#USBROOT(0)#USB(0)",
        ] {
            assert!(location(&list(&[bad])).is_err());
        }
        assert!(location(&list(&[&format!("{path}#USBMI(1)")])).is_err());
        assert!(location(&list(&[path, &path.replace("USB(3)", "USB(4)")])).is_err());
        let alias = "ACPI(_SB_)#ACPI(XHC_)#USBROOT(0)#USB(3)";
        assert!(
            location(&list(&[path, alias])).unwrap() == location(&list(&[alias, path])).unwrap()
        );
        assert!(location(&list(&[path, "", path])).is_err());
        let mut broken = list(&[path]);
        broken.pop();
        assert!(location(&broken).is_err());
    }
}
