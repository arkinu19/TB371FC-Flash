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

/// Size and the three times Windows keeps for a file.
type Stamp = (u64, i64, i64, i64);
/// What was extracted: each file with its stamp and the SHA-256 of its contents.
type Files = std::collections::BTreeMap<String, (Stamp, String)>;
pub type Hashes = std::collections::HashMap<String, String>;

fn hash(path: &Path) -> Result<String> {
    let mut sum = Sha256::new();
    io::copy(&mut io::BufReader::with_capacity(1 << 20, File::open(path)?), &mut sum)?;
    Ok(format!("{:x}", sum.finalize()))
}
/// Copies an entry and returns the SHA-256 of what was written.
pub fn copy(from: &mut impl io::Read, to: &mut File) -> Result<String> {
    struct Both<'a>(&'a mut File, Sha256);
    impl io::Write for Both<'_> {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let n = self.0.write(data)?;
            self.1.update(&data[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    let mut both = Both(to, Sha256::new());
    io::copy(from, &mut both)?;
    Ok(format!("{:x}", both.1.finalize()))
}

type Stamps = std::collections::BTreeMap<String, Stamp>;
/// The package this folder belongs to, and its files as they are now.
fn snapshot(p: &Value, stage: &Path) -> Result<(Value, Stamps)> {
    let root = stage.join(p["root"].as_str().ok_or("Missing root")?);
    let image = root.join("image");
    for path in [stage, &root, &image] {
        plain(path)?;
    }
    let mut files = Stamps::new();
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
    let package = serde_json::to_value((
        3,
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
    ))?;
    Ok((package, files))
}
const RECEIPT: &str = "ready.dpapi";
fn write(stage: &Path, package: &Value, files: &Files) -> Result<()> {
    let data = protect(&mut serde_json::to_vec(&(package, files))?, true)?;
    // Replaced in one step, so a receipt is never half written.
    let mut new = tempfile::NamedTempFile::new_in(stage)?;
    io::Write::write_all(&mut new, &data)?;
    new.persist(stage.join(RECEIPT))?;
    Ok(())
}
/// `known` holds what was hashed while extracting. Other files are read here.
pub fn save(p: &Value, stage: &Path, known: &Hashes) -> Result<()> {
    let (package, now) = snapshot(p, stage)?;
    let image = stage.join(p["root"].as_str().unwrap()).join("image");
    let mut files = Files::new();
    for (name, stamp) in now {
        let sum = match known.get(&name) {
            Some(sum) => sum.clone(),
            None => hash(&image.join(&name))?,
        };
        files.insert(name, (stamp, sum));
    }
    write(stage, &package, &files)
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

/// Windows itself, such as its virus scan, may move the change time of a file
/// just after it was written. So another time alone only means: look inside.
pub fn valid(p: &Value, root: &Path) -> bool {
    fn check(p: &Value, stage: &Path) -> Result<bool> {
        let path = stage.join(RECEIPT);
        let meta = plain(&path)?;
        if !plain(stage)?.is_dir() || !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
            return Ok(false);
        }
        let saved = protect(&mut fs::read(path)?, false)?;
        let (owner, mut files): (Value, Files) = serde_json::from_slice(&saved)?;
        let (package, now) = snapshot(p, stage)?;
        if owner != package || !now.keys().eq(files.keys()) {
            return Ok(false);
        }
        let image = stage.join(p["root"].as_str().unwrap()).join("image");
        let mut looked = 0;
        for (name, stamp) in now {
            let (old, sum) = files.get_mut(&name).unwrap();
            if *old == stamp {
                continue;
            }
            if old.0 != stamp.0 || hash(&image.join(&name))? != *sum {
                diagnostics::event(&format!("cache_changed={name}"));
                return Ok(false);
            }
            *old = stamp;
            looked += 1;
        }
        if looked > 0 {
            diagnostics::event(&format!("cache_times_moved={looked}"));
            // Only saves reading them again next time.
            let _ = write(stage, &package, &files);
        }
        Ok(true)
    }
    root.parent()
        .is_some_and(|stage| check(p, stage).unwrap_or(false))
}
