//! Match a physical USB port across re-enumeration. Keep identifiers out of diagnostics.
use super::*;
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
        return Err(UNKNOWN.into());
    }
    let end = data.iter().rposition(|&c| c != 0).ok_or(UNKNOWN)?;
    data[..=end]
        .split(|&c| c == 0)
        .map(|s| {
            if s.is_empty() {
                return Err(UNKNOWN.into());
            }
            String::from_utf16(s).map_err(|_| UNKNOWN.into())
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
        return Err(UNKNOWN.into());
    }
    let mut found = None;
    for id in strings(ids)? {
        let Some(device) = usb(&id) else { continue };
        if !device.interface && device.instance.eq_ignore_ascii_case(serial) {
            if found.is_some() || device.instance != serial {
                return Err(UNKNOWN.into());
            }
            found = Some(id);
        }
    }
    found.ok_or_else(|| UNKNOWN.into())
}

fn device_id(node: u32) -> Result<String> {
    let mut data = [0u16; MAX_DEVICE_ID_LEN as usize];
    // SAFETY: the output length is in UTF-16 units and includes room for the terminator.
    if unsafe { CM_Get_Device_IDW(node, data.as_mut_ptr(), data.len() as u32, 0) } != CR_SUCCESS {
        return Err(UNKNOWN.into());
    }
    let end = data.iter().position(|&c| c == 0).ok_or(UNKNOWN)?;
    String::from_utf16(&data[..end]).map_err(|_| UNKNOWN.into())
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
            return Err(UNKNOWN.into());
        }
        let (root, ports) = chain.split_once(")#").ok_or(UNKNOWN)?;
        if host.is_empty()
            || root.parse::<u32>().is_err()
            || !ports.split('#').all(|part| {
                part.strip_prefix("USB(")
                    .and_then(|n| n.strip_suffix(')'))
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_some_and(|n| n > 0)
            })
        {
            return Err(UNKNOWN.into());
        }
        paths.push(path);
    }
    paths.sort_unstable();
    paths.dedup();
    if paths.is_empty() {
        return Err(UNKNOWN.into());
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
    if rc != CR_SUCCESS
        || kind != DEVPROP_TYPE_STRING_LIST
        || bytes % 2 != 0
        || device_id(node)? != expected_id
    {
        return Err(UNKNOWN.into());
    }
    location(data.get(..bytes as usize / 2).ok_or(UNKNOWN)?)
}

pub fn for_adb(serial: &str) -> Result<Location> {
    let id = adb_id(serial, &edl::device_ids()?)?;
    let wide: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut node = 0;
    // SAFETY: wide is NUL-terminated and node is writable. No phantom nodes.
    if unsafe { CM_Locate_DevNodeW(&mut node, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) }
        != CR_SUCCESS
    {
        return Err(UNKNOWN.into());
    }
    physical_location(node, &id)
}

pub fn for_node(node: u32) -> Result<Location> {
    let id = device_id(node)?;
    let device = usb(&id).ok_or(UNKNOWN)?;
    if !device.interface {
        return physical_location(node, &id);
    }
    // Only ascend from a composite interface to its physical device, never to a hub.
    let mut parent = 0;
    // SAFETY: parent is a live writable DEVINST.
    if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
        return Err(UNKNOWN.into());
    }
    let parent_id = device_id(parent)?;
    let physical = usb(&parent_id).ok_or(UNKNOWN)?;
    if physical.interface || physical.hardware != device.hardware || device_id(node)? != id {
        return Err(UNKNOWN.into());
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
    fn exact_unique_physical_instance() {
        let parent = r"USB\VID_17EF&PID_0001\ABC123";
        let child = r"USB\VID_17EF&PID_0001&MI_01\ABC123";
        let other = r"USB\VID_1234&PID_0002\ABC123";
        let ids = list(&[child, parent, r"USB\VID_17EF&PID_0001\ABC1234"]);
        assert!(adb_id("ABC123", &ids).unwrap() == parent);
        for bad in ["ABC", "abc123", "", "5&0&1", "host:5555"] {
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
