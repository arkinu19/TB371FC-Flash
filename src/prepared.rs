//! Reuse only completed extractions made by this Windows user.
use super::*;
use std::{
    os::windows::{fs::MetadataExt, io::AsRawHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree, Security::Cryptography::*, Storage::FileSystem::*,
};

fn protect(bytes: &mut [u8], seal: bool) -> Result<Vec<u8>> {
    let src = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI allocates the output. Copy it before returning it to LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if out.pbData.is_null() {
            return Err("Empty receipt".into());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}

fn plain(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("Linked cache entry".into());
    }
    Ok(m)
}

fn snapshot(p: &Value, stage: &Path) -> Result<Vec<u8>> {
    let root = stage.join(p["root"].as_str().ok_or("Missing root")?);
    let image = root.join("image");
    for path in [stage, &root, &image] {
        plain(path)?;
    }
    let mut files = std::collections::BTreeMap::new();
    for entry in fs::read_dir(&image)? {
        let entry = entry?;
        let path = entry.path();
        let m = plain(&path)?;
        if !m.is_file() {
            return Err("Unexpected cache entry".into());
        }
        let file = File::open(path)?;
        let mut info = FILE_BASIC_INFO::default();
        // ChangeTime also changes when a writer restores the original LastWriteTime.
        if unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                (&mut info as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        files.insert(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "Invalid name")?,
            (
                m.len(),
                info.CreationTime,
                info.LastWriteTime,
                info.ChangeTime,
            ),
        );
    }
    for name in kernel_edl::programs(p).split(',') {
        if !files.contains_key(name) {
            return Err("Missing XML".into());
        }
    }
    Ok(serde_json::to_vec(&(
        2,
        &p["stock_routes"],
        &p["boot_lun"],
        &p["programs"],
        kernel_edl::programs(p),
        stage.canonicalize()?,
        kind(p),
        &p["root"],
        &p["file"],
        &p["size"],
        &p["parts"],
        if kind(p) == "kernel_edl" {
            serde_json::json!([p["variant"], p["kernel_index"]])
        } else {
            p["variant"].clone()
        },
        files,
    ))?)
}
const RECEIPT: &str = "ready.dpapi";
pub fn save(p: &Value, stage: &Path) -> Result<()> {
    let data = protect(&mut snapshot(p, stage)?, true)?;
    use std::io::Write;
    File::create_new(stage.join(RECEIPT))?.write_all(&data)?;
    Ok(())
}
pub fn find(p: &Value, dir: &Path) -> Option<PathBuf> {
    let prefix = format!("prepared-{}-", p["file"].as_str()?);
    fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        if !entry.file_name().to_str()?.starts_with(&prefix) {
            return None;
        }
        let stage = entry.path();
        let root = stage.join(p["root"].as_str()?);
        valid(p, &root).then_some(root)
    })
}

pub fn valid(p: &Value, root: &Path) -> bool {
    fn check(p: &Value, stage: &Path) -> Result<bool> {
        let path = stage.join(RECEIPT);
        let meta = plain(&path)?;
        if !plain(stage)?.is_dir() || !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
            return Ok(false);
        }
        let saved = protect(&mut fs::read(path)?, false)?;
        Ok(saved == snapshot(p, stage)?)
    }
    root.parent()
        .is_some_and(|stage| check(p, stage).unwrap_or(false))
}
