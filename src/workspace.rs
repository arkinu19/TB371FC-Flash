//! The folder the loader tools run in. They see the images as `..\image`.
//! The bundled 2019 loader cannot open a file whose whole path is over 259
//! characters, so a deep package folder gets a short stand-in.
use super::*;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::GENERIC_WRITE,
    Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT},
    System::{Ioctl::FSCTL_SET_REPARSE_POINT, IO::DeviceIoControl},
};

const LIMIT: usize = 240;

pub struct Workspace {
    // Removing a junction never touches what it points to.
    _whole: tempfile::TempDir,
    path: PathBuf,
}
impl Workspace {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn new(firmware: &Path) -> Result<Self> {
        if longest(firmware)? > LIMIT {
            match Self::short(firmware) {
                Ok(work) => {
                    diagnostics::event("workspace=short");
                    return Ok(work);
                }
                Err(_) => diagnostics::event("workspace=short_failed"),
            }
        }
        let whole = tempfile::tempdir_in(firmware)?;
        let path = whole.path().to_owned();
        Ok(Self { _whole: whole, path })
    }
    fn short(firmware: &Path) -> Result<Self> {
        let whole = tempfile::tempdir()?;
        junction(&whole.path().join("image"), &firmware.join("image"))?;
        let path = whole.path().join("work");
        fs::create_dir(&path)?;
        Ok(Self { _whole: whole, path })
    }
}

/// The longest path the loader would open. Counts bytes, which is never too few
/// for names outside ASCII.
fn longest(firmware: &Path) -> Result<usize> {
    let mut name = 0;
    for entry in fs::read_dir(firmware.join("image"))? {
        name = name.max(entry?.file_name().to_string_lossy().len());
    }
    let base = std::path::absolute(firmware)?.to_string_lossy().len();
    Ok(base + r"\.tmpXXXXXX\..\image\".len() + name)
}

/// Makes the folder `link` lead to `target`. Needs no administrator rights.
fn junction(link: &Path, target: &Path) -> Result<()> {
    let real = target.canonicalize()?;
    let shown = real.to_str().and_then(|s| s.strip_prefix(r"\\?\"));
    let shown = shown.filter(|s| s.as_bytes().get(1) == Some(&b':')).ok_or("Not a local folder")?;
    let wide = |s: &str| -> Vec<u8> {
        let text = std::ffi::OsStr::new(s).encode_wide();
        text.flat_map(u16::to_le_bytes).collect()
    };
    let (inner, print) = (wide(&format!(r"\??\{shown}")), wide(shown));
    let mut names = Vec::new();
    for n in [0, inner.len(), inner.len() + 2, print.len()] {
        names.extend(u16::try_from(n)?.to_le_bytes());
    }
    names.extend(inner);
    names.extend([0, 0]);
    names.extend(print);
    names.extend([0, 0]);
    let mut data = 0xA000_0003_u32.to_le_bytes().to_vec(); // IO_REPARSE_TAG_MOUNT_POINT
    data.extend(u16::try_from(names.len())?.to_le_bytes());
    data.extend([0, 0]);
    data.extend(names);

    fs::create_dir(link)?;
    let folder = File::options()
        .access_mode(GENERIC_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(link)?;
    let mut got = 0;
    // The buffer lives through the call and its length is passed with it.
    let ok = unsafe {
        DeviceIoControl(
            folder.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len().try_into()?,
            std::ptr::null_mut(),
            0,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_deep_package_gets_a_short_folder() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str| {
            let root = dir.path().join(name);
            fs::create_dir_all(root.join("image")).unwrap();
            fs::write(root.join("image/rawprogram_kernel_r113.xml"), name).unwrap();
            root
        };
        let near = make("near");
        let work = Workspace::new(&near).unwrap();
        assert_eq!(work.path().parent(), Some(near.as_path()));
        drop(work);
        assert_eq!(fs::read_dir(&near).unwrap().count(), 1);

        for deep in ["d".repeat(150), "\u{d55c}".repeat(60)] {
            let root = make(&format!("{deep} & %TEMP%"));
            let work = Workspace::new(&root).unwrap();
            assert!(!work.path().starts_with(&root));
            let seen = work.path().join(r"..\image\rawprogram_kernel_r113.xml");
            assert!(seen.to_str().unwrap().len() < 200);
            assert_eq!(fs::read_to_string(seen).unwrap(), format!("{deep} & %TEMP%"));
            let gone = work.path().parent().unwrap().to_owned();
            drop(work);
            // Only the stand-in goes away, never the images behind it.
            assert!(!gone.exists());
            assert!(root.join("image/rawprogram_kernel_r113.xml").is_file());
        }
    }
}
