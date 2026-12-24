//! Leaves the empty parts of a backup file off the disk. The file keeps its
//! length and reads the same, so the hashes and a restore do not change.
use super::*;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows_sys::Win32::Storage::FileSystem::{
    GetCompressedFileSizeW, GetVolumeInformationW, GetVolumePathNameW,
};
use windows_sys::Win32::System::{
    Ioctl::{FILE_ZERO_DATA_INFORMATION, FSCTL_SET_SPARSE, FSCTL_SET_ZERO_DATA},
    IO::DeviceIoControl,
};

/// NTFS frees a sparse file in units of this size.
const UNIT: usize = 64 * 1024;
const SPARSE_FILES: u32 = 0x40;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
/// Whether the drive of `dir` can leave empty parts out. exFAT and FAT32 cannot.
pub fn supported(dir: &Path) -> bool {
    let (path, mut root, mut flags) = (wide(dir), [0u16; 512], 0);
    // SAFETY: both paths are NUL terminated, root holds the length it is given
    // with, and the outputs that are not wanted are null.
    unsafe {
        GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
            && GetVolumeInformationW(
                root.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut flags,
                std::ptr::null_mut(),
                0,
            )
                != 0
            && flags & SPARSE_FILES != 0
    }
}
/// Bytes a file takes on the disk.
pub fn on_disk(path: &Path) -> u64 {
    let size = fs::metadata(path).map_or(0, |m| m.len());
    let (name, mut high) = (wide(path), 0u32);
    // SAFETY: name is NUL terminated and high is a valid output.
    let low = unsafe { GetCompressedFileSizeW(name.as_ptr(), &mut high) };
    let used = u64::from(high) << 32 | u64::from(low);
    // The largest value of the low half also stands for an error.
    if low == u32::MAX { size } else { used }
}
fn control(file: &File, code: u32, input: Option<&FILE_ZERO_DATA_INFORMATION>) -> bool {
    let (data, len) = input.map_or((std::ptr::null(), 0), |i| {
        (std::ptr::from_ref(i).cast(), size_of::<FILE_ZERO_DATA_INFORMATION>() as u32)
    });
    let mut returned = 0;
    // SAFETY: the handle is open for writing, the input lives through the call,
    // and neither request returns data.
    unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            data,
            len,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        ) != 0
    }
}
/// Hash a finished file and give its empty parts back to the disk. A drive that
/// cannot do that keeps the whole file.
pub fn shrink(path: &Path, bytes: u64, stop: &dyn Fn() -> bool) -> Result<String> {
    let mut file = fs::OpenOptions::new().read(true).write(true).share_mode(1).open(path)?;
    if file.metadata()?.len() != bytes {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    let (mut hash, mut buf) = (Sha256::new(), vec![0; 16 * UNIT]);
    let mut empty: Vec<std::ops::Range<u64>> = Vec::new();
    let mut at = 0;
    while at < bytes {
        if stop() {
            return Err("Cancelled".into());
        }
        let n = (bytes - at).min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        hash.update(&buf[..n]);
        for part in buf[..n].chunks(UNIT) {
            let end = at + part.len() as u64;
            if part.iter().all(|b| *b == 0) {
                match empty.last_mut() {
                    Some(last) if last.end == at => last.end = end,
                    _ => empty.push(at..end),
                }
            }
            at = end;
        }
    }
    let hash = format!("{:x}", hash.finalize());
    if empty.is_empty() || !control(&file, FSCTL_SET_SPARSE, None) {
        return Ok(hash);
    }
    for part in empty {
        let area = FILE_ZERO_DATA_INFORMATION {
            FileOffset: part.start as i64,
            BeyondFinalZero: part.end as i64,
        };
        if !control(&file, FSCTL_SET_ZERO_DATA, Some(&area)) {
            break;
        }
    }
    drop(file);
    // Read it back: leaving parts out must not have changed anything.
    if sha(path, bytes, stop, &mut |_| {})? != hash {
        return Err("Sparse file mismatch".into());
    }
    Ok(hash)
}
