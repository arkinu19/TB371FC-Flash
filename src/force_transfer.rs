//! Fixed sector map. The list says which images are meant, never where they go:
//! a package-supplied XML or position is not accepted.
use super::*;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, FILE_SHARE_READ};

type Row = (&'static str, &'static str, u32, u64, u64);
const PROBE: [Row; 3] = [
    ("gpt0.bin", "gpt", 0, 0, 6),
    ("gpt4.bin", "gpt", 4, 0, 6),
    ("lp.bin", "super", 0, 8712, 99),
];
const PLAN: [Row; 14] = [
    (
        "super_qfil_2.img",
        "super",
        0,
        8968,
        393216,
    ),
    (
        "super_qfil_3.img",
        "super",
        0,
        402184,
        393216,
    ),
    (
        "super_qfil_4.img",
        "super",
        0,
        795400,
        393216,
    ),
    (
        "super_qfil_5.img",
        "super",
        0,
        1188616,
        393216,
    ),
    (
        "super_qfil_6.img",
        "super",
        0,
        1581832,
        393216,
    ),
    (
        "super_qfil_7.img",
        "super",
        0,
        1975048,
        393216,
    ),
    (
        "super_qfil_8.img",
        "super",
        0,
        2368264,
        393216,
    ),
    (
        "super_qfil_9.img",
        "super",
        0,
        2761480,
        149772,
    ),
    (
        "super_qfil_1.img",
        "super",
        0,
        8712,
        99,
    ),
    (
        "recovery.img",
        "recovery_a",
        0,
        3154440,
        25600,
    ),
    (
        "dtbo.img",
        "dtbo_a",
        4,
        155466,
        6144,
    ),
    (
        "boot.img",
        "boot_a",
        4,
        130566,
        24576,
    ),
    (
        "vbmeta_system.img",
        "vbmeta_system_a",
        0,
        3205640,
        1,
    ),
    (
        "vbmeta.img",
        "vbmeta_a",
        4,
        155450,
        16,
    ),
];
/// What a package of the list has to look like. Only the images differ, the
/// sector map is shared.
pub(super) struct Release {
    images: Vec<String>,
    /// ro.boot.vbmeta.digest after a normal start.
    pub digest: String,
}
pub(super) fn release(p: &Value) -> Result<Release> {
    let sha = |v: &Value| v.as_str().filter(|s| releases::sha_text(s)).map(str::to_owned);
    let read = || {
        let p = force_catalog::details(p)?;
        let images = p["images"].as_object().filter(|m| m.len() == PLAN.len())?;
        Some(Release {
            images: PLAN.iter().map(|r| sha(images.get(r.0)?)).collect::<Option<_>>()?,
            digest: sha(&p["vbmeta_digest"])?,
        })
    };
    read().ok_or_else(|| "Unknown force package".into())
}
impl Release {
    fn rows(&self) -> impl Iterator<Item = (&'static str, u64, &str)> + '_ {
        PLAN.iter().zip(&self.images).map(|(r, h)| (r.0, r.4, h.as_str()))
    }
}
/// The list only says which files are meant. Whether they belong together, and
/// whether the tablet can start from them, is read from the files themselves.
fn coherent(dir: &Path, digest: &str) -> Result<()> {
    let read = |name: &str| fs::read(dir.join(name));
    let check = || -> Result<()> {
        force_layout::logical(&read("super_qfil_1.img")?)?;
        let (main, system) = (read("vbmeta.img")?, read("vbmeta_system.img")?);
        let (main, system) = (avb::parse(&main)?, avb::parse(&system)?);
        main.chain("vbmeta_system", &system)?;
        for part in ["boot", "dtbo", "recovery"] {
            main.image(part, &read(&format!("{part}.img"))?)?;
        }
        let all = Sha256::new().chain_update(main.signed).chain_update(system.signed);
        if format!("{:x}", all.finalize()) != digest {
            return Err("vbmeta digest".into());
        }
        Ok(())
    };
    check().map_err(|e| format!("강제 업데이트 패키지 구성 오류 · {e}").into())
}

fn locked(path: &Path) -> Result<File> {
    Ok(File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?)
}
fn pin(path: &Path, size: Option<u64>, expected: &str) -> Result<File> {
    pin_checked(path, size, expected, None)
}
struct CheckedReader<'a, R>(R, Option<&'a prewrite::Control>);
impl<R: Read> Read for CheckedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1.is_some_and(prewrite::Control::cancelled) {
            return Err(io::Error::other("Cancelled"));
        }
        self.0.read(buf)
    }
}
fn pin_checked(
    path: &Path,
    size: Option<u64>,
    expected: &str,
    ctl: Option<&prewrite::Control>,
) -> Result<File> {
    let mut file = locked(path)?;
    let len = file.metadata()?.len();
    if size.is_some_and(|s| s != len) || hash(&mut CheckedReader(&mut file, ctl), len)? != expected
    {
        return Err(format!("SHA-256 / size · {}", path.display()).into());
    }
    Ok(file)
}
fn check_images(release: &Release, dir: &Path) -> Result<Vec<File>> {
    release
        .rows()
        .map(|(name, n, h)| pin(&dir.join(name), Some(n * 4096), h))
        .collect()
}
fn recovery_dir() -> Result<PathBuf> {
    let base = home().join("Recovery49");
    fs::create_dir_all(&base)?;
    let path: Vec<u16> = base.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: path is NUL terminated. Only the first optional output is requested.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    if available < 25 * G {
        return Err("Recovery49 · 여유 공간 25 GiB가 필요합니다.".into());
    }
    Ok(base)
}
fn loader() -> PathBuf {
    home().join("tools/fh_loader.exe")
}
const LOADER_HASH: &str = "dea55ec366c9b9a85c6b16b91b6796d8bace3c834850d7307ae17cacb91c5145";
pub(super) fn validate(p: &Value, image: &Path, ctl: &prewrite::Control) -> Result<()> {
    let release = release(p)?;
    recovery_dir()?;
    pin(&loader(), None, LOADER_HASH)?;
    for (name, n, expected) in release.rows() {
        if ctl.cancelled() {
            return Err("Cancelled".into());
        }
        pin_checked(&image.join(name), Some(n * 4096), expected, Some(ctl))?;
    }
    coherent(image, &release.digest)
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Inspect,
    After,
    Program,
    Verify,
}
impl Mode {
    fn rows(self) -> &'static [Row] {
        if matches!(self, Self::Inspect | Self::After) {
            &PROBE
        } else {
            &PLAN
        }
    }
    fn xml(self) -> String {
        let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<data>\n");
        for &(name, label, lun, start, n) in self.rows() {
            let tag = if self == Self::Program {
                format!(
                    r#"program label="{label}" file_sector_offset="0" sparse="false" partofsingleimage="false" readbackverify="false""#
                )
            } else {
                "read".to_owned()
            };
            xml.push_str(&format!(r#"  <{tag} filename="{name}" SECTOR_SIZE_IN_BYTES="4096" physical_partition_number="{lun}" start_sector="{start}" num_partition_sectors="{n}" />"#));
            xml.push('\n');
        }
        xml.push_str("</data>\n");
        xml
    }
}
fn durable(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
fn transfer_label(mode: Mode, phase: &str, fraction: f32) -> String {
    if matches!(mode, Mode::Inspect | Mode::After) {
        return phase.to_owned();
    }
    format!("{phase} · {:.2}%", fraction.clamp(0., 1.) * 100.)
}
struct Session<'a> {
    release: &'a Release,
    root: &'a Path,
    target: &'a edl::Target,
    ctl: &'a prewrite::Control,
    tx: &'a Tx,
}
impl Session<'_> {
    fn send(&self, dir: &Path, mode: Mode, phase: &str, start: f32, end: f32) -> Result<()> {
        let xml = dir.join("transfer.xml");
        let body = mode.xml();
        durable(&xml, body.as_bytes())?;
        let _xml = pin(
            &xml,
            None,
            &format!("{:x}", Sha256::digest(body.as_bytes())),
        )?;
        let mut command = cmd(loader());
        command
            .current_dir(dir)
            .arg(format!(r"--port=\\.\{}", self.target.port))
            .args([
                "--memoryname=ufs",
                "--noprompt",
                "--zlpawarehost=1",
                "--sendxml=transfer.xml",
                "--search_path=.",
                "--showpercentagecomplete",
            ]);
        let log = dir.join("result.log");
        note(self.tx, start, transfer_label(mode, phase, 0.));
        flash_session::before_transfer(self.target)?;
        // Reuse the host ERROR/NAK/finished parser and defer failure until loader exit.
        thread::scope(|scope| {
            let (sender, receiver) = mpsc::channel::<(f32, String)>();
            scope.spawn(move || {
                for (p, _) in receiver {
                    let fraction = ((p - 0.1) / 0.89).clamp(0., 1.);
                    note(
                        self.tx,
                        start + (end - start) * fraction,
                        transfer_label(mode, phase, fraction),
                    );
                }
            });
            if mode == Mode::Inspect {
                self.ctl.run(prewrite::Phase::Read, || {
                    transfer_watch::monitor_transfer(&mut command, &log, &sender, Some(self.ctl))
                })
            } else {
                transfer_watch::write(&mut command, &log, &sender)
            }
        })?;
        for &(name, _, _, _, n) in mode.rows() {
            if dir.join(name).metadata()?.len() != n * 4096 {
                return Err(format!("EDL size mismatch · {name}").into());
            }
        }
        note(self.tx, end, transfer_label(mode, phase, 1.));
        Ok(())
    }
    fn stage(&self, name: &str) -> Result<PathBuf> {
        let dir = self.root.join(name);
        fs::create_dir(&dir)?;
        Ok(dir)
    }
    fn inspect(&self, mode: Mode, name: &str, phase: &str, p: f32) -> Result<[Vec<u8>; 3]> {
        let dir = self.stage(name)?;
        self.send(&dir, mode, phase, p, p + 0.01)?;
        let [a, b, c] = PROBE.map(|r| fs::read(dir.join(r.0)));
        let data = [a?, b?, c?];
        super::force_layout::validate(&data[0], &data[1], &data[2])?;
        Ok(data)
    }
    fn execute(&self, image: &Path, confirm: impl FnOnce() -> Result<()>) -> Result<()> {
        let _loader = pin(&loader(), None, LOADER_HASH)?;
        let original = self.inspect(Mode::Inspect, "preflight", "파티션 배치 확인 중", 0.07)?;
        note(self.tx, 0.08, "설치 이미지 준비 중");
        let write = self.stage("write")?;
        let mut held = Vec::new();
        self.ctl.run(prewrite::Phase::Read, || {
            for (name, n, h) in self.release.rows() {
                let path = write.join(name);
                let mut output = File::create_new(&path)?;
                io::copy(
                    &mut CheckedReader(
                        File::open(image.join(name))?.take(n * 4096 + 1),
                        Some(self.ctl),
                    ),
                    &mut output,
                )?;
                drop(output);
                held.push(pin_checked(&path, Some(n * 4096), h, Some(self.ctl))?);
            }
            Ok(())
        })?;
        confirm()?;
        if self.inspect(Mode::Inspect, "before", "파티션 배치 확인 중", 0.15)? != original {
            return Err("GPT / LP changed before write".into());
        }
        diagnostics::event("stage=partition_write");
        self.send(&write, Mode::Program, "강제 업데이트 기록 중", 0.16, 0.56)?;
        let verify = self.stage("verify")?;
        diagnostics::event("stage=verify_written_delta");
        self.send(&verify, Mode::Verify, "기록 결과 확인 중", 0.56, 0.95)?;
        check_images(self.release, &verify)?;
        let after = self.inspect(Mode::After, "after", "설치 후 배치 확인 중", 0.97)?;
        if after[..2] != original[..2] || after[2] != fs::read(write.join("super_qfil_1.img"))? {
            return Err("GPT / LP readback mismatch".into());
        }
        Ok(())
    }
}
pub(super) fn apply(
    p: &Value,
    image: &Path,
    target: &edl::Target,
    tx: &Tx,
    ctl: &prewrite::Control,
    confirm: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let release = release(p)?;
    let root = tempfile::Builder::new()
        .prefix("force-")
        .tempdir_in(recovery_dir()?)?
        .keep();
    let session = Session {
        release: &release,
        root: &root,
        target,
        tx,
        ctl,
    };
    let result = session.execute(image, confirm);
    // The copies take about 12 GiB. They only help after a write that failed.
    let wrote = diagnostics::seen().iter().any(|s| s == "stage=partition_write");
    if result.is_ok() || !wrote {
        let _ = fs::remove_dir_all(&root);
        return result;
    }
    result.map_err(|e| format!("{e} · Recovery49 {}", root.display()).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_image_check_stops_before_next_chunk() {
        let ctl = prewrite::Control::default();
        let mut reader = CheckedReader(&b"abc"[..], Some(&ctl));
        assert!(ctl
            .run(prewrite::Phase::Check, || {
                assert!(ctl.cancel(prewrite::Phase::Check));
                assert!(hash(&mut reader, 3).is_err());
                Ok(())
            })
            .is_err());
        assert_eq!(reader.0.len(), 3);
    }
    #[test]
    fn force_progress_uses_phase_percent() {
        for (percent, expected) in [
            (0., "0.00%"),
            (0.67, "0.67%"),
            (52.03, "52.03%"),
            (100., "100.00%"),
        ] {
            let p = 0.1_f32 + 0.89 * percent / 100.;
            assert_eq!(
                transfer_label(Mode::Program, "강제 업데이트 기록 중", (p - 0.1) / 0.89),
                format!("강제 업데이트 기록 중 · {expected}")
            );
        }
        assert_eq!(transfer_label(Mode::Inspect, "GPT", 0.), "GPT");
    }
    #[test]
    fn immutable_sector_plan() {
        let xml = Mode::Program.xml();
        assert_eq!(xml.matches("<program ").count(), 14);
        assert_eq!(PLAN.iter().map(|r| r.4 * 4096).sum::<u64>(), 12_118_917_120);
        for (i, &(_, label, lun, start, n)) in PLAN.iter().enumerate() {
            assert!(matches!(
                label,
                "super" | "boot_a" | "dtbo_a" | "recovery_a" | "vbmeta_a" | "vbmeta_system_a"
            ));
            assert!(PLAN[..i]
                .iter()
                .all(|r| r.2 != lun || r.3 + r.4 <= start || start + n <= r.3));
        }
        for mode in [Mode::Inspect, Mode::After, Mode::Verify] {
            assert!(!mode.xml().contains("<program"));
            assert_eq!(mode.xml().matches("<read ").count(), mode.rows().len());
        }
    }
    /// A small set that hangs together the way a real one does.
    fn images(dir: &Path) -> String {
        let write = |name: &str, data: &[u8]| fs::write(dir.join(name), data).unwrap();
        write("super_qfil_1.img", &force_layout::sample());
        let parts = ["boot", "dtbo", "recovery"].map(|n| (n, n.repeat(40).into_bytes()));
        for (name, data) in &parts {
            write(&format!("{name}.img"), data);
        }
        let system = avb::sample(&[], None);
        let main = avb::sample(&parts, Some("vbmeta_system"));
        write("vbmeta_system.img", &system);
        write("vbmeta.img", &main);
        let signed = |b: &[u8]| avb::parse(b).unwrap().signed.to_vec();
        format!("{:x}", Sha256::digest([signed(&main), signed(&system)].concat()))
    }
    #[test]
    fn images_must_belong_together() {
        let dir = tempfile::tempdir().unwrap();
        let digest = images(dir.path());
        let why = |digest: &str| match coherent(dir.path(), digest) {
            Ok(()) => String::new(),
            Err(e) => e.to_string(),
        };
        assert_eq!(why(&digest), "");
        assert!(why(&"0".repeat(64)).contains("vbmeta digest"));
        // A kernel of another build, or any other file that does not fit.
        for (name, word) in [
            ("boot.img", "boot"),
            ("dtbo.img", "dtbo"),
            ("recovery.img", "recovery"),
            ("super_qfil_1.img", "LP"),
            ("vbmeta.img", ""),
            ("vbmeta_system.img", ""),
        ] {
            let path = dir.path().join(name);
            let good = fs::read(&path).unwrap();
            let mut bad = good.clone();
            let at = if name.starts_with("super") { 12300 } else { 30 };
            bad[at] ^= 1;
            fs::write(&path, bad).unwrap();
            let found = why(&digest);
            assert!(found.contains("구성 오류") && found.contains(word), "{name}: {found}");
            fs::write(&path, good).unwrap();
        }
        assert_eq!(why(&digest), "");
    }
    #[test]
    #[ignore = "requires an extracted force package and its list, offline only"]
    fn verify_force_images() {
        let dir = PathBuf::from(std::env::var_os("TB371FC_FORCE").unwrap());
        let list = fs::read(std::env::var_os("TB371FC_FORCE_LIST").unwrap()).unwrap();
        for p in releases::parse(&serde_json::from_slice(&list).unwrap()).unwrap() {
            let release = release(&p).unwrap();
            check_images(&release, &dir).unwrap();
            coherent(&dir, &release.digest).unwrap();
            assert!(coherent(&dir, &"0".repeat(64)).is_err());
        }
    }
    #[test]
    fn a_list_entry_names_every_image() {
        let row = &force_catalog::entries()[0];
        assert_eq!(release(row).unwrap().rows().count(), 14);
        assert!(release(&serde_json::json!({})).is_err());
        let mut bad = Vec::new();
        for (name, value) in [("boot.img", Value::Null), ("boot.img", "A".repeat(64).into()), ("extra.img", "a".repeat(64).into())] {
            let mut p = row.clone();
            p["images"][name] = value;
            bad.push(p);
        }
        let mut p = row.clone();
        p["images"].as_object_mut().unwrap().remove("vbmeta.img");
        bad.push(p);
        for key in ["images", "vbmeta_digest"] {
            let mut p = row.clone();
            p[key] = Value::Null;
            bad.push(p);
        }
        assert!(bad.iter().all(|p| release(p).is_err()));
    }
}
