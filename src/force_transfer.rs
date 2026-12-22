//! Fixed R12 078 / #49 sector map. Never accept a package-supplied XML.
use super::*;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, FILE_SHARE_READ};

type Row = (&'static str, &'static str, u32, u64, u64, &'static str);
const PROBE: [Row; 3] = [
    ("gpt0.bin", "gpt", 0, 0, 6, ""),
    ("gpt4.bin", "gpt", 4, 0, 6, ""),
    ("lp.bin", "super", 0, 8712, 99, ""),
];
const PLAN: [Row; 14] = [
    (
        "super_qfil_2.img",
        "super",
        0,
        8968,
        393216,
        "47456f631c7c34c439c68d9cf4967c4b1c007f0b32cffde137cbf7f58f86dd91",
    ),
    (
        "super_qfil_3.img",
        "super",
        0,
        402184,
        393216,
        "cbc26d8448196efa94cebd214d5a4f84b08b3e1e8356b816140096b046822ae5",
    ),
    (
        "super_qfil_4.img",
        "super",
        0,
        795400,
        393216,
        "fe71260089306d1439fcfd4d525298637c064a1dcee97379cbf7fca721a63b36",
    ),
    (
        "super_qfil_5.img",
        "super",
        0,
        1188616,
        393216,
        "ec36b2b03fa69d77b71c2fc3c027a291aa26a7d79753257b1f943ed94f9185a0",
    ),
    (
        "super_qfil_6.img",
        "super",
        0,
        1581832,
        393216,
        "5f4c5d7c19b578b71f16a09116ae7ba1d750549b6da6ded7d7607484bb3d1d91",
    ),
    (
        "super_qfil_7.img",
        "super",
        0,
        1975048,
        393216,
        "9f312ec243046252dcb706850e306768d4bdbd6ab66002219b10f67f24a74f9c",
    ),
    (
        "super_qfil_8.img",
        "super",
        0,
        2368264,
        393216,
        "01a252369cfa391f8e7713c83c055c1f6c1e2ec8de5ffabd39188739c795fb26",
    ),
    (
        "super_qfil_9.img",
        "super",
        0,
        2761480,
        149772,
        "265a9ac083e356024296d9ab47682bd1321e285be4520ece6d491830d8ffa8cc",
    ),
    (
        "super_qfil_1.img",
        "super",
        0,
        8712,
        99,
        "e9c6f52d4350688c5ca9652a06ef87572e475ffa0cdfac957b6df7170effc910",
    ),
    (
        "recovery.img",
        "recovery_a",
        0,
        3154440,
        25600,
        "b09152f46059aebe7d88830ccc2c13abec1674ff10b5d56be51395d8452a9b30",
    ),
    (
        "dtbo.img",
        "dtbo_a",
        4,
        155466,
        6144,
        "dfc018c74eb6aadb975cc3a5ad9c147d52db9bcf3f0e6c4e17fbbb38fe8d78be",
    ),
    (
        "boot.img",
        "boot_a",
        4,
        130566,
        24576,
        "19a4b8484f3a9fe554eccba24c8286d3a29cacd3274f4f8e8217406180588d33",
    ),
    (
        "vbmeta_system.img",
        "vbmeta_system_a",
        0,
        3205640,
        1,
        "5302a9b3dec305c98a747d2243defca8e5959641475ed3a60f73c455d769ea5b",
    ),
    (
        "vbmeta.img",
        "vbmeta_a",
        4,
        155450,
        16,
        "26b06e95d465c13fbf424291511c6a5b0ef70dd3e0050f290d357b5f1de03db7",
    ),
];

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
fn check_images(dir: &Path) -> Result<Vec<File>> {
    PLAN.iter()
        .map(|&(name, _, _, _, n, h)| pin(&dir.join(name), Some(n * 4096), h))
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
pub(super) fn validate(image: &Path, ctl: &prewrite::Control) -> Result<()> {
    recovery_dir()?;
    pin(&loader(), None, LOADER_HASH)?;
    for (name, _, _, _, n, expected) in PLAN {
        if ctl.cancelled() {
            return Err("Cancelled".into());
        }
        pin_checked(&image.join(name), Some(n * 4096), expected, Some(ctl))?;
    }
    Ok(())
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
        for &(name, label, lun, start, n, _) in self.rows() {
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
        for &(name, _, _, _, n, _) in mode.rows() {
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
            for (name, _, _, _, n, h) in PLAN {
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
        self.send(&write, Mode::Program, "강제 업데이트 기록 중", 0.16, 0.56)?;
        let verify = self.stage("verify")?;
        self.send(&verify, Mode::Verify, "기록 결과 확인 중", 0.56, 0.95)?;
        check_images(&verify)?;
        let after = self.inspect(Mode::After, "after", "설치 후 배치 확인 중", 0.97)?;
        if after[..2] != original[..2] || after[2] != fs::read(write.join("super_qfil_1.img"))? {
            return Err("GPT / LP readback mismatch".into());
        }
        Ok(())
    }
}
pub(super) fn apply(
    image: &Path,
    target: &edl::Target,
    tx: &Tx,
    ctl: &prewrite::Control,
    confirm: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let root = tempfile::Builder::new()
        .prefix("force-")
        .tempdir_in(recovery_dir()?)?
        .keep();
    let session = Session {
        root: &root,
        target,
        tx,
        ctl,
    };
    session
        .execute(image, confirm)
        .map_err(|e| format!("{e} · Recovery49 {}", root.display()).into())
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
        for (i, &(_, label, lun, start, n, sha)) in PLAN.iter().enumerate() {
            assert!(matches!(
                label,
                "super" | "boot_a" | "dtbo_a" | "recovery_a" | "vbmeta_a" | "vbmeta_system_a"
            ));
            assert_eq!(sha.len(), 64);
            assert!(PLAN[..i]
                .iter()
                .all(|r| r.2 != lun || r.3 + r.4 <= start || start + n <= r.3));
        }
        for mode in [Mode::Inspect, Mode::After, Mode::Verify] {
            assert!(!mode.xml().contains("<program"));
            assert_eq!(mode.xml().matches("<read ").count(), mode.rows().len());
        }
    }
    #[test]
    #[ignore = "requires extracted R12 images, offline only"]
    fn verify_force_images() {
        check_images(Path::new("../r12-force49/image")).unwrap();
    }
}
