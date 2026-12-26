//! Mark slot A as booted successfully after every completed EDL write.
//! Some One UI images never report a successful boot themselves. The bootloader
//! then counts every start as a failed attempt and disables the slot after seven.
use super::*;
use force_layout::{crc32, u32_at, u64_at};
use std::process::Stdio;

const SECTOR: usize = 4096;
const PRIMARY: u64 = 6;
const BACKUP: u64 = 5;
const HEADER: usize = 4 * SECTOR;
const ROW: usize = 128;
const FLAGS: usize = 54;
const ACTIVE: u8 = 0x04;
// Priority 3, active, seven attempts left, successful, not unbootable.
const READY: u8 = 0x7f;

#[derive(Debug, PartialEq)]
enum Outcome {
    Marked,
    Already,
}
#[derive(Debug)]
enum Failure {
    /// The table on the device is the one that was there before this step.
    Unchanged(String),
    /// The table could not be verified. Both original copies are returned.
    Unverified(String, Vec<u8>),
}
impl From<Box<dyn std::error::Error>> for Failure {
    fn from(e: Box<dyn std::error::Error>) -> Self {
        Self::Unchanged(e.to_string())
    }
}

trait Disk {
    fn read(&mut self, start: u64, sectors: u64) -> Result<Vec<u8>>;
    fn write(&mut self, start: u64, data: &[u8]) -> Result<()>;
}

fn label(row: &[u8]) -> String {
    let raw: Vec<_> = row[56..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&raw)
        .trim_end_matches('\0')
        .to_owned()
}

fn put(data: &mut [u8], pos: usize, value: u32) {
    data[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
}

fn header_crc(data: &[u8], header: usize) -> u32 {
    let mut h = data[header..header + 92].to_vec();
    h[16..20].fill(0);
    crc32(&h)
}

// The primary copy is validated by force_layout. The backup must describe the
// same disk and partitions. Only the slot flags may differ.
fn check_backup(primary: &[u8], backup: &[u8], entries: usize) -> Result<()> {
    let (a, b) = (&primary[SECTOR..SECTOR + 92], &backup[HEADER..HEADER + 92]);
    let end = u64_at(a, 32);
    let same = |x: &[u8], y: &[u8]| {
        x.chunks_exact(ROW)
            .zip(y.chunks_exact(ROW))
            .all(|(x, y)| x[..FLAGS] == y[..FLAGS] && x[FLAGS + 1..] == y[FLAGS + 1..])
    };
    if header_crc(backup, HEADER) != u32_at(b, 16)
        || crc32(&backup[..entries]) != u32_at(b, 88)
        || a[..16] != b[..16]
        || a[20..24] != b[20..24]
        || u64_at(b, 24) != end
        || u64_at(b, 32) != 1
        || a[40..72] != b[40..72]
        || u64_at(b, 72) != end - 4
        || a[80..88] != b[80..88]
        || !same(
            &primary[2 * SECTOR..2 * SECTOR + entries],
            &backup[..entries],
        )
    {
        return Err("Unexpected backup GPT".into());
    }
    Ok(())
}

/// Return both updated copies, or None if slot A already carries the mark.
fn plan(primary: &[u8], backup: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let flags = force_layout::boot_flags(primary)?;
    if backup.len() != BACKUP as usize * SECTOR {
        return Err("GPT read length".into());
    }
    let entries = u32_at(primary, SECTOR + 80) as usize * ROW;
    check_backup(primary, backup, entries)?;
    diagnostics::event(&format!(
        "slot_flags boot_a=0x{:02x} boot_b=0x{:02x}",
        flags.0, flags.1
    ));
    if flags.1 & ACTIVE != 0 {
        return Err("Slot B is active".into());
    }
    let live = 2 * SECTOR..2 * SECTOR + entries;
    let marked = flags.0 & 0xc4 == 0x44;
    if marked && primary[live.clone()] == backup[..entries] {
        return Ok(None);
    }
    let (mut a, mut b) = (primary.to_vec(), backup.to_vec());
    if !marked {
        for row in a[live.clone()].chunks_exact_mut(ROW) {
            let name = label(row);
            if name == "boot_a" {
                row[FLAGS] = READY;
            } else if flags.0 & ACTIVE == 0 && name.ends_with("_a") {
                // A full install leaves no active slot. The bootloader would
                // set the same bit on its first start.
                row[FLAGS] |= ACTIVE;
            }
        }
    }
    b[..entries].copy_from_slice(&a[live.clone()]);
    let sum = crc32(&a[live]);
    for (data, header) in [(&mut a, SECTOR), (&mut b, HEADER)] {
        put(data, header + 88, sum);
        let crc = header_crc(data, header);
        put(data, header + 16, crc);
    }
    Ok(Some((a, b)))
}

fn store(disk: &mut impl Disk, start: u64, primary: &[u8], backup: &[u8]) -> Result<()> {
    // One intact copy always remains on the device while the other is written.
    disk.write(start, backup)?;
    if disk.read(start, BACKUP)? != backup {
        return Err("Backup GPT readback mismatch".into());
    }
    disk.write(1, &primary[SECTOR..])?;
    if disk.read(0, PRIMARY)? != primary {
        return Err("Primary GPT readback mismatch".into());
    }
    Ok(())
}

fn mark(disk: &mut impl Disk) -> std::result::Result<Outcome, Failure> {
    let primary = disk.read(0, PRIMARY)?;
    force_layout::boot_flags(&primary).map_err(Failure::Unchanged)?;
    let start = u64_at(&primary, SECTOR + 32) - 4;
    let backup = disk.read(start, BACKUP)?;
    let Some((a, b)) = plan(&primary, &backup)? else {
        return Ok(Outcome::Already);
    };
    let Err(error) = store(disk, start, &a, &b) else {
        return Ok(Outcome::Marked);
    };
    diagnostics::event("slot_mark=restore");
    if store(disk, start, &primary, &backup).is_ok() {
        return Err(Failure::Unchanged(error.to_string()));
    }
    Err(Failure::Unverified(
        error.to_string(),
        [primary, backup].concat(),
    ))
}

struct Edl<'a> {
    tools: &'a Path,
    target: &'a edl::Target,
}
impl Edl<'_> {
    fn send(&self, dir: &Path, tag: &str, start: u64, sectors: u64) -> Result<()> {
        fs::write(dir.join("slot.xml"), xml(tag, start, sectors))?;
        flash_session::before_transfer(self.target)?;
        let mut command = cmd(self.tools.join("fh_loader.exe"));
        command
            .current_dir(dir)
            .arg(format!(r"--port=\\.\{}", self.target.port))
            .args([
                "--memoryname=ufs",
                "--noprompt",
                "--zlpawarehost=1",
                "--sendxml=slot.xml",
                "--search_path=.",
            ]);
        // Strict host error, NAK and completion checks. Its progress is not shown.
        transfer_watch::write(&mut command, &dir.join("slot.log"), &mpsc::channel().0)
    }
}
fn xml(tag: &str, start: u64, sectors: u64) -> String {
    let extra = if tag == "program" {
        r#" file_sector_offset="0" label="GPT" partofsingleimage="false" readbackverify="false" sparse="false""#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" ?><data><{tag} SECTOR_SIZE_IN_BYTES="4096" filename="slot.bin" physical_partition_number="4" num_partition_sectors="{sectors}" start_sector="{start}"{extra} /></data>"#
    )
}
impl Disk for Edl<'_> {
    fn read(&mut self, start: u64, sectors: u64) -> Result<Vec<u8>> {
        let dir = tempfile::tempdir()?;
        self.send(dir.path(), "read", start, sectors)?;
        let data = fs::read(dir.path().join("slot.bin"))?;
        if data.len() != sectors as usize * SECTOR {
            return Err("GPT read length".into());
        }
        Ok(data)
    }
    fn write(&mut self, start: u64, data: &[u8]) -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("slot.bin"), data)?;
        let sectors = (data.len() / SECTOR) as u64;
        self.send(dir.path(), "program", start, sectors)
    }
}

const CHECK: &str = "슬롯 A 부팅 성공 표시 확인 중";
const MARKED: &str = "슬롯 A 부팅 성공 표시 완료";
const ALREADY: &str = "슬롯 A 부팅 성공 표시가 이미 있습니다.";
pub(super) const SKIPPED: &str = "슬롯 A 부팅 성공 표시를 하지 못했습니다. 설치는 완료됐습니다.";
pub(super) const UNVERIFIED: &str =
    "슬롯 표시 기록을 확인할 수 없어 자동 재부팅을 중단했습니다. 9008 연결을 유지하세요.";
pub(super) const RESET_FAILED: &str =
    "설치는 완료됐지만 재부팅 명령을 보내지 못했습니다. 전원 버튼을 길게 눌러 다시 시작하세요.";

// The partitions are already written. A table that cannot be handled is left
// alone and never turns a finished installation into a failure.
fn apply(tools: &Path, target: &edl::Target, dir: &Path, tx: &Tx) -> Result<()> {
    note(tx, 0.99, CHECK);
    diagnostics::event("stage=slot_mark");
    let result = mark(&mut Edl { tools, target });
    diagnostics::event(&match &result {
        Ok(outcome) => format!("slot_mark={outcome:?}"),
        Err(Failure::Unchanged(e)) => format!("slot_mark=skipped {}", diagnostics::scrub(e)),
        Err(Failure::Unverified(e, _)) => format!("slot_mark=unverified {}", diagnostics::scrub(e)),
    });
    match result {
        Ok(Outcome::Marked) => note(tx, 0.99, MARKED),
        Ok(Outcome::Already) => note(tx, 0.99, ALREADY),
        Err(Failure::Unchanged(e)) => note(tx, 0.99, format!("{SKIPPED} · {e}")),
        Err(Failure::Unverified(_, original)) => {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            let path = dir.join(format!("slot-gpt4-{seconds}.bin"));
            fs::write(&path, original)?;
            return Err(format!("{UNVERIFIED} · {}", path.display()).into());
        }
    }
    Ok(())
}

pub fn reset(tools: &Path, target: &edl::Target, root: &Path) -> Result<()> {
    flash_session::before_transfer(target)?;
    let mut command = cmd(tools.join("fh_loader.exe"));
    command
        .current_dir(root)
        .arg(format!(r"--port=\\.\{}", target.port))
        .args([
            "--memoryname=ufs",
            "--noprompt",
            "--zlpawarehost=1",
            "--reset",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Without a file for the output the tablet is restarted all the same.
    let output = tempfile::NamedTempFile::new().ok();
    if let Some(Ok(file)) = output.as_ref().map(|f| f.as_file().try_clone()) {
        if let Ok(copy) = file.try_clone() {
            command.stdout(file).stderr(copy);
        }
    }
    let output = output.as_ref().map_or(Path::new("NUL"), |f| f.path());
    let mut raw = tool_log::ToolLog::start(&command, output);
    let mut child = raw.spawned(command.spawn())?;
    let status = prewrite::wait(&mut child, &mut raw)?;
    if !status.success() {
        diagnostics::tool_file(output);
        return Err(format!("재부팅 명령 실패 ({status})").into());
    }
    Ok(())
}

/// Last step of every EDL route: mark slot A, then restart the tablet.
pub fn complete(
    tools: &Path,
    target: &edl::Target,
    root: &Path,
    dir: &Path,
    tx: &Tx,
) -> Result<()> {
    apply(tools, target, dir, tx)?;
    diagnostics::event("stage=reset");
    reset(tools, target, root).map_err(|e| format!("{RESET_FAILED} · {e}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const END: u64 = 524287;
    fn row(name: &str, start: u64, sectors: u64, flags: u8) -> [u8; ROW] {
        let mut r = [0; ROW];
        r[..32].fill(name.len() as u8);
        r[32..40].copy_from_slice(&start.to_le_bytes());
        r[40..48].copy_from_slice(&(start + sectors - 1).to_le_bytes());
        r[FLAGS] = flags;
        r[FLAGS + 1] = 0x10;
        for (i, c) in name.encode_utf16().enumerate() {
            r[56 + i * 2..58 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        r
    }
    fn seal(a: &mut [u8], b: &mut [u8]) {
        for (data, header, at) in [(a, SECTOR, 2 * SECTOR), (b, HEADER, 0)] {
            let sum = crc32(&data[at..at + 32 * ROW]);
            put(data, header + 88, sum);
            let crc = header_crc(data, header);
            put(data, header + 16, crc);
        }
    }
    fn tables(boot_a: u8, others: u8, boot_b: u8) -> (Vec<u8>, Vec<u8>) {
        let mut a = vec![0; PRIMARY as usize * SECTOR];
        let mut b = vec![0; BACKUP as usize * SECTOR];
        for (i, r) in [
            row("abl_a", 6, 256, others),
            row("boot_a", 130566, 24576, boot_a),
            row("vbmeta_a", 155450, 16, others),
            row("dtbo_a", 155466, 6144, others),
            row("boot_b", 300000, 24576, boot_b),
            row("devinfo", 400000, 1, 0),
        ]
        .iter()
        .enumerate()
        {
            a[2 * SECTOR + i * ROW..][..ROW].copy_from_slice(r);
            b[i * ROW..][..ROW].copy_from_slice(r);
        }
        for (data, header, own, other, table) in [
            (&mut a, SECTOR, 1, END, 2),
            (&mut b, HEADER, END, 1, END - 4),
        ] {
            let h = &mut data[header..];
            h[..8].copy_from_slice(b"EFI PART");
            put(h, 8, 65536);
            put(h, 12, 92);
            for (pos, n) in [(24, own), (32, other), (40, 6), (48, END - 5), (72, table)] {
                h[pos..pos + 8].copy_from_slice(&u64::to_le_bytes(n));
            }
            h[56..72].fill(7);
            put(h, 80, 32);
            put(h, 84, 128);
        }
        seal(&mut a, &mut b);
        (a, b)
    }
    fn flags(data: &[u8], at: usize) -> Vec<u8> {
        (0..6).map(|i| data[at + i * ROW + FLAGS]).collect()
    }

    struct Fake {
        disk: Vec<u8>,
        writes: Vec<u64>,
        // Corrupt this many of the next writes.
        bad: usize,
    }
    impl Fake {
        fn new(a: &[u8], b: &[u8]) -> Self {
            let mut disk = vec![0; (END as usize + 1) * SECTOR];
            disk[..a.len()].copy_from_slice(a);
            let end = disk.len();
            disk[end - b.len()..].copy_from_slice(b);
            Self {
                disk,
                writes: vec![],
                bad: 0,
            }
        }
        fn copies(&self) -> (&[u8], &[u8]) {
            (
                &self.disk[..PRIMARY as usize * SECTOR],
                &self.disk[self.disk.len() - BACKUP as usize * SECTOR..],
            )
        }
    }
    impl Disk for Fake {
        fn read(&mut self, start: u64, sectors: u64) -> Result<Vec<u8>> {
            let at = start as usize * SECTOR;
            Ok(self.disk[at..at + sectors as usize * SECTOR].to_vec())
        }
        fn write(&mut self, start: u64, data: &[u8]) -> Result<()> {
            self.writes.push(start);
            let at = start as usize * SECTOR;
            self.disk[at..at + data.len()].copy_from_slice(data);
            if self.bad > 0 {
                self.bad -= 1;
                self.disk[at] ^= 1;
            }
            Ok(())
        }
    }

    #[test]
    fn fresh_install_gets_active_slot_a_and_the_mark() {
        let (a, b) = tables(0, 0, 0);
        let mut d = Fake::new(&a, &b);
        assert_eq!(mark(&mut d).unwrap(), Outcome::Marked);
        assert_eq!(d.writes, [END - 4, 1]);
        let (x, y) = d.copies();
        assert_eq!(flags(x, 2 * SECTOR), [4, READY, 4, 4, 0, 0]);
        assert_eq!(flags(y, 0), flags(x, 2 * SECTOR));
        assert_eq!(force_layout::boot_flags(x).unwrap(), (READY, 0));
        check_backup(x, y, 32 * ROW).unwrap();
        // Everything except flags and checksums stays as it was.
        let only_flags = |old: &[u8], new: &[u8], header: usize, at: usize| {
            old.iter()
                .zip(new)
                .enumerate()
                .filter(|(_, (p, q))| p != q)
                .all(|(i, _)| {
                    (header + 16..header + 20).contains(&i)
                        || (header + 88..header + 92).contains(&i)
                        || (i >= at && i < at + 32 * ROW && (i - at) % ROW == FLAGS)
                })
        };
        assert!(only_flags(&a, x, SECTOR, 2 * SECTOR));
        assert!(only_flags(&b, y, HEADER, 0));
        d.writes.clear();
        assert_eq!(mark(&mut d).unwrap(), Outcome::Already);
        assert!(d.writes.is_empty());
    }
    #[test]
    fn installed_and_exhausted_slots_change_only_boot_a() {
        for before in [0x3f, 0x1f, 0x07, 0x87, 0x84, 0xc7] {
            let (a, b) = tables(before, 0x44, 0);
            let (x, y) = plan(&a, &b).unwrap().unwrap();
            assert_eq!(flags(&x, 2 * SECTOR), [0x44, READY, 0x44, 0x44, 0, 0]);
            assert_eq!(flags(&y, 0), flags(&x, 2 * SECTOR));
        }
        // A mark set by Android keeps its own retry count.
        let (a, b) = tables(0x5f, 0x44, 0);
        assert!(plan(&a, &b).unwrap().is_none());
        // A stale backup follows the valid primary copy.
        let (_, old) = tables(0x1f, 0x44, 0);
        assert_eq!(plan(&a, &old).unwrap().unwrap(), (a, b));
    }
    #[test]
    fn slot_b_and_unknown_tables_are_never_written() {
        let (a, b) = tables(0x3f, 0x44, 0x7f);
        let mut d = Fake::new(&a, &b);
        assert!(matches!(mark(&mut d), Err(Failure::Unchanged(e)) if e.contains("Slot B")));
        assert!(d.writes.is_empty());
        for (primary, at) in [
            (true, SECTOR),
            (true, 2 * SECTOR + 32),
            (true, SECTOR + 88),
            (false, HEADER + 24),
            (false, HEADER + 72),
            (false, 40),
        ] {
            let (mut a, mut b) = tables(0x3f, 0x44, 0);
            (if primary { &mut a } else { &mut b })[at] ^= 1;
            let mut d = Fake::new(&a, &b);
            assert!(matches!(mark(&mut d), Err(Failure::Unchanged(_))), "{at}");
            assert!(d.writes.is_empty());
            // Valid checksums do not make a different layout acceptable.
            if at != SECTOR + 88 {
                seal(&mut a, &mut b);
                let mut d = Fake::new(&a, &b);
                assert!(matches!(mark(&mut d), Err(Failure::Unchanged(_))), "{at}");
                assert!(d.writes.is_empty());
            }
        }
    }
    #[test]
    fn failed_write_restores_the_original_or_reports_it() {
        let (a, b) = tables(0x3f, 0x44, 0);
        let mut d = Fake::new(&a, &b);
        d.bad = 1;
        assert!(matches!(mark(&mut d), Err(Failure::Unchanged(_))));
        assert_eq!(d.copies(), (&a[..], &b[..]));
        // The primary copy was not touched while the backup was unverified.
        assert_eq!(d.writes, [END - 4, END - 4, 1]);
        let mut d = Fake::new(&a, &b);
        d.bad = 2;
        let Err(Failure::Unverified(_, saved)) = mark(&mut d) else {
            panic!()
        };
        assert_eq!(saved, [a.clone(), b].concat());
        assert_eq!(d.copies().0, a);
    }
    #[test]
    fn transfer_is_limited_to_the_lun4_tables() {
        for tag in ["read", "program"] {
            let body = xml(tag, 524283, 5);
            assert_eq!(body.matches("filename=").count(), 1);
            for part in [
                format!("<{tag} ").as_str(),
                r#"physical_partition_number="4""#,
                r#"start_sector="524283""#,
                r#"num_partition_sectors="5""#,
            ] {
                assert!(body.contains(part));
            }
        }
    }
    #[test]
    fn messages_are_translated() {
        let table = Languages::parse(include_str!("languages.txt")).unwrap();
        for lang in 1..7 {
            for text in [CHECK, MARKED, ALREADY, SKIPPED, UNVERIFIED, RESET_FAILED] {
                assert!(!table
                    .translate(lang, text)
                    .chars()
                    .any(|c| ('가'..='힣').contains(&c)));
            }
        }
    }
    #[test]
    #[ignore = "requires captured gpt-primary.bin and gpt-backup.bin of LUN 4"]
    fn captured_tables() {
        let dir = PathBuf::from(std::env::var_os("TB371FC_QA_GPT").unwrap());
        let a = fs::read(dir.join("gpt-primary.bin")).unwrap();
        let b = fs::read(dir.join("gpt-backup.bin")).unwrap();
        let result = plan(&a, &b).unwrap();
        let flags = force_layout::boot_flags(&a);
        println!("{flags:02x?} write={}", result.is_some());
        if let Some((x, y)) = result {
            assert!(plan(&x, &y).unwrap().is_none());
            fs::write(dir.join("out-primary.bin"), x).unwrap();
            fs::write(dir.join("out-backup.bin"), y).unwrap();
        }
    }
    // Restarts one authorized TB371FC into EDL and writes only the slot flags.
    #[test]
    #[ignore = "writes to a connected device, requires the bundled tools beside the test binary"]
    fn mark_connected_device() {
        assert!(std::env::var_os("TB371FC_QA_WRITE_SLOT_FLAGS").is_some());
        let (tx, rx) = mpsc::channel();
        let ctl = prewrite::Control::default();
        let p = serde_json::json!({"kind":"edl_full","model":"TB371FC","boot_lun":1});
        let root = tempfile::tempdir().unwrap();
        installed_tools(root.path()).unwrap();
        let tools = root.path().join("tools");
        let session = flash_session::Plan::capture("edl_full").unwrap();
        let (target, _, _) = session.connect(&p, &tx, None, &ctl).unwrap();
        flash_session::before_transfer(&target).unwrap();
        let loader = format!("13:{}", Path::new("tools").join(LOADER).display());
        transfer_watch::sahara(
            cmd(tools.join("QSaharaServer.exe"))
                .current_dir(root.path())
                .args(["-p", &format!(r"\\.\{}", target.port), "-s", &loader]),
            &tx,
            &ctl,
        )
        .unwrap();
        thread::sleep(Duration::from_secs(2));
        let started = std::time::Instant::now();
        let result = complete(&tools, &target, root.path(), &std::env::temp_dir(), &tx);
        println!("mark and reset took {:?}", started.elapsed());
        for (_, line) in rx.try_iter() {
            println!("{line}");
        }
        result.unwrap();
    }
}
