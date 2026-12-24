//! The speed Windows agreed on with the tablet. This asks only the USB hub of
//! the PC, never the tablet, and only once for each connection.
use super::*;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows_sys::Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*};
use windows_sys::Win32::System::IO::DeviceIoControl;

/// From usbioctl.h: IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX and its _V2.
const CONNECTION: u32 = 0x22_0448;
const PROTOCOLS: u32 = 0x22_045C;
const HUB: &str = "#{f18a0e88-c30c-11d0-8815-00a0c906bed8}";
const EDL: &str = r"USB\VID_05C6&PID_9008";
/// ADB and Fastboot share this interface class.
const ANDROID: &str = "CLASS_FF&SUBCLASS_42";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Full,
    High,
    Super,
    Plus,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub speed: Speed,
    /// The tablet offers USB 3, but the connection fell back to USB 2.0.
    pub slower: bool,
}
impl Link {
    pub fn label(self) -> &'static str {
        match self.speed {
            Speed::Full => "USB 1.1 · 12Mbps",
            Speed::High => "USB 2.0 · 480Mbps",
            Speed::Super => "USB 3 · 5Gbps",
            Speed::Plus => "USB 3 · 10Gbps",
        }
    }
    /// `flags` of the V2 answer win: the older field stays at High for USB 3.
    fn read(speed: u8, flags: u32) -> Option<Self> {
        let speed = match (flags, speed) {
            (f, _) if f & 4 != 0 => Speed::Plus,
            (f, _) if f & 1 != 0 => Speed::Super,
            (_, 3) => Speed::Super,
            (_, 2) => Speed::High,
            (_, 0 | 1) => Speed::Full,
            _ => return None,
        };
        let slower = flags & 2 != 0 && matches!(speed, Speed::Full | Speed::High);
        Some(Self { speed, slower })
    }
}

fn property(node: u32, kind: u32) -> Option<Vec<u8>> {
    let mut data = vec![0u8; 4096];
    let mut size = data.len() as u32;
    // SAFETY: size is the length of data in bytes, and both live through the call.
    let rc = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            kind,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    data.truncate(size as usize);
    (rc == CR_SUCCESS).then_some(data)
}
fn parent(node: u32) -> Option<u32> {
    let mut up = 0;
    // SAFETY: up is a valid output.
    (unsafe { CM_Get_Parent(&mut up, node, 0) } == CR_SUCCESS).then_some(up)
}
fn name(node: u32) -> Option<String> {
    let mut id = [0u16; 512];
    // SAFETY: the length is that of the buffer, in characters.
    let rc = unsafe { CM_Get_Device_IDW(node, id.as_mut_ptr(), id.len() as u32, 0) };
    let end = id.iter().position(|c| *c == 0)?;
    (rc == CR_SUCCESS).then(|| String::from_utf16_lossy(&id[..end]).to_ascii_uppercase())
}
/// Tells two connections of the same tablet apart.
fn arrival(node: u32) -> u64 {
    let (mut kind, mut data, mut size) = (0, [0u8; 8], 8);
    // SAFETY: the buffer has the size given with it, and all outputs are valid.
    let rc = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_LastArrivalDate,
            &mut kind,
            data.as_mut_ptr(),
            &mut size,
            0,
        )
    };
    if rc == CR_SUCCESS { u64::from_le_bytes(data) } else { 0 }
}
fn is_tablet(id: &str, compatible: &str) -> bool {
    id.starts_with(EDL) || compatible.to_ascii_uppercase().contains(ANDROID)
}
/// The one connected tablet. With two candidates nothing is shown.
fn tablet() -> Option<u32> {
    let mut found = Vec::new();
    for id in edl::device_ids().ok()?.split_inclusive(|c| *c == 0) {
        if id.len() < 2 {
            continue;
        }
        let mut node = 0;
        // SAFETY: id ends with NUL and node is a valid output.
        let rc = unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        if rc != CR_SUCCESS {
            continue;
        }
        let id = String::from_utf16_lossy(&id[..id.len() - 1]).to_ascii_uppercase();
        let words: Vec<u16> = property(node, CM_DRP_COMPATIBLEIDS)
            .unwrap_or_default()
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if is_tablet(&id, &String::from_utf16_lossy(&words)) {
            // An interface belongs to the device above it.
            found.push(if id.contains("&MI_") { parent(node)? } else { node });
        }
    }
    found.sort_unstable();
    found.dedup();
    (found.len() == 1).then(|| found[0])
}
fn ask(hub: &File, code: u32, data: &mut [u8]) -> bool {
    let (size, mut returned) = (data.len() as u32, 0);
    let place = data.as_mut_ptr().cast();
    // SAFETY: input and output are the same buffer of the given size, which
    // these requests allow, and the handle is open.
    unsafe {
        DeviceIoControl(
            hub.as_raw_handle(),
            code,
            place,
            size,
            place,
            size,
            &mut returned,
            std::ptr::null_mut(),
        ) != 0
    }
}
fn number(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn measure(node: u32, id: &str) -> Option<Link> {
    let port: [u8; 4] = property(node, CM_DRP_ADDRESS)?.try_into().ok()?;
    let path = format!(r"\\?\{}{HUB}", name(parent(node)?)?.replace('\\', "#"));
    // No access rights are needed to ask, so nothing can be changed.
    let hub = fs::OpenOptions::new().access_mode(0).share_mode(3).open(path).ok()?;
    // Index, device descriptor (18), configuration, speed, and more.
    let mut old = [0u8; 1024];
    old[..4].copy_from_slice(&port);
    if !ask(&hub, CONNECTION, &mut old) {
        return None;
    }
    // Another device may have taken the port since the list was made.
    let seen = [12, 14].map(|at| u16::from_le_bytes([old[at], old[at + 1]]));
    if !id.starts_with(&format!(r"USB\VID_{:04X}&PID_{:04X}", seen[0], seen[1])) {
        return None;
    }
    // Index, length, protocols asked about, flags.
    let mut new = [0u8; 16];
    new[..4].copy_from_slice(&port);
    new[4] = 16;
    new[8] = 7;
    let flags = if ask(&hub, PROTOCOLS, &mut new) { number(&new, 12) } else { 0 };
    Link::read(old[23], flags)
}
pub fn current() -> Option<Link> {
    type Known = (String, u64, Option<Link>);
    static LAST: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let found = tablet().and_then(|node| Some((node, name(node)?, arrival(node))));
    let Some((node, id, at)) = found else {
        *last = None;
        return None;
    };
    if let Some((old, when, link)) = &*last {
        if *old == id && *when == at && link.is_some() {
            return *link;
        }
    }
    let link = measure(node, &id);
    *last = Some((id, at, link));
    link
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speeds_as_windows_reports_them() {
        let read = |speed, flags| Link::read(speed, flags).map(|l| (l.speed, l.slower));
        // Seen with a TB371FC: 9008 on USB 2.0, Android on USB 2.0 and on USB 3.
        assert_eq!(read(2, 2), Some((Speed::High, true)));
        assert_eq!(read(2, 10), Some((Speed::High, true)));
        assert_eq!(read(2, 15), Some((Speed::Plus, false)));
        assert_eq!(read(2, 3), Some((Speed::Super, false)));
        // A device or a PC without USB 3, and a hub that knows only the old question.
        assert_eq!(read(2, 0), Some((Speed::High, false)));
        assert_eq!(read(3, 0), Some((Speed::Super, false)));
        assert_eq!(read(1, 0), Some((Speed::Full, false)));
        assert_eq!(read(9, 0), None);
    }
    #[test]
    fn only_android_and_9008_count_as_a_tablet() {
        assert!(is_tablet(r"USB\VID_05C6&PID_9008\5&1", ""));
        assert!(is_tablet(r"USB\VID_17EF&PID_7E31&MI_01\6", "USB\\Class_ff&SubClass_42&Prot_01\0"));
        assert!(is_tablet(r"USB\VID_18D1&PID_D00D\X", "USB\\Class_FF&SubClass_42&Prot_03\0"));
        assert!(!is_tablet(r"USB\VID_17EF&PID_608D\5", "USB\\Class_03&SubClass_01&Prot_02\0"));
    }
    #[test]
    #[ignore = "reads the USB state of this PC; nothing is sent to a tablet"]
    fn live_speed() {
        let start = std::time::Instant::now();
        let link = current();
        println!("{link:?} {:?} {:?}", link.map(Link::label), start.elapsed());
        let start = std::time::Instant::now();
        assert_eq!(current(), link);
        println!("again {:?}", start.elapsed());
    }
}
