use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

type Names = &'static [(&'static str, u64, u8)];
const UNITS: [(u8, Names); 3] = [
    (
        0,
        &[
            ("persist", 2, 0),
            ("misc", 1, 0),
            ("keystore", 1, 0),
            ("frp", 1, 0),
            ("super", 160, 0),
            ("metadata", 3, 0),
            ("proinfo", 2, 0),
            ("userdata", 200, 0),
        ],
    ),
    (
        4,
        &[
            ("abl_a", 2, 0),
            ("boot_a", 3, 0x44),
            ("vbmeta_a", 1, 0),
            ("dtbo_a", 1, 0),
            ("boot_b", 3, 0),
            ("abl_b", 2, 0),
            ("devinfo", 1, 0),
        ],
    ),
    (1, &[("xbl_a", 2, 0)]),
];
// A table that only names its unit. The real parser has tests of its own.
fn toy(data: &[u8], lun: u8) -> std::result::Result<Parts, String> {
    if data.len() != 6 * SECTOR as usize || data[0] != lun || data[1] != 7 {
        return Err("toy".into());
    }
    let names = UNITS.iter().find(|u| u.0 == lun).ok_or("unit")?.1;
    let mut at = 6;
    let mut parts = HashMap::new();
    for &(name, n, flags) in names {
        let boot = name.starts_with("boot");
        let flags = if boot { flags ^ data[2] } else { flags };
        parts.insert(name.to_owned(), (at, n, flags));
        at += n;
    }
    Ok(parts)
}
struct Tablet {
    units: RefCell<HashMap<u8, Vec<u8>>>,
    fail_at: Cell<usize>,
    calls: Cell<usize>,
    batch: Cell<u64>,
    written: RefCell<Vec<String>>,
}
impl Tablet {
    fn new() -> Self {
        let mut units = HashMap::new();
        for (lun, names) in UNITS {
            let sectors = 6 + names.iter().map(|n| n.1).sum::<u64>();
            let mut data: Vec<u8> = (0..sectors * SECTOR)
                .map(|i| (i / 7 + i / SECTOR * 13 + lun as u64) as u8)
                .collect();
            data[..3].copy_from_slice(&[lun, 7, 0]);
            units.insert(lun, data);
        }
        let me = Self {
            units: RefCell::new(units),
            fail_at: Cell::new(usize::MAX),
            calls: Cell::new(0),
            batch: Cell::new(BATCH),
            written: Default::default(),
        };
        me.fill(0, "misc", 0);
        me.name("TESTTAB1");
        me
    }
    /// A `devinfo` as the bootloader writes it, with this serial.
    fn name(&self, serial: &str) {
        let start = self.at(4, "devinfo").start;
        self.fill(4, "devinfo", 0);
        let mut units = self.units.borrow_mut();
        let area = &mut units.get_mut(&4).unwrap()[start..];
        area[..13].copy_from_slice(b"ANDROID-BOOT!");
        area[3500..3500 + serial.len()].copy_from_slice(serial.as_bytes());
    }
    fn lock(&self, value: u8) {
        let at = self.at(4, "devinfo").start + 145;
        self.units.borrow_mut().get_mut(&4).unwrap()[at] = value;
    }
    fn at(&self, lun: u8, name: &str) -> std::ops::Range<usize> {
        let gpt = self.units.borrow()[&lun][..6 * SECTOR as usize].to_vec();
        let (s, n, _) = toy(&gpt, lun).unwrap()[name];
        (s * SECTOR) as usize..((s + n) * SECTOR) as usize
    }
    fn fill(&self, lun: u8, name: &str, value: u8) {
        let range = self.at(lun, name);
        self.units.borrow_mut().get_mut(&lun).unwrap()[range].fill(value);
    }
    fn get(&self, lun: u8, name: &str) -> Vec<u8> {
        let range = self.at(lun, name);
        self.units.borrow()[&lun][range].to_vec()
    }
    fn untouched(&self) -> bool {
        self.written.borrow().is_empty()
    }
}
impl Wire for Tablet {
    fn batch(&self) -> u64 {
        self.batch.get()
    }
    fn send(
        &self,
        dir: &Path,
        rows: &[Piece],
        write: bool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<()> {
        self.calls.set(self.calls.get() + 1);
        if self.calls.get() == self.fail_at.get() {
            return Err("pulled".into());
        }
        for p in rows {
            let range = (p.start * SECTOR) as usize..((p.start + p.sectors) * SECTOR) as usize;
            let mut units = self.units.borrow_mut();
            let unit = units.get_mut(&p.lun).ok_or("NAK")?;
            if write {
                unit[range].copy_from_slice(&fs::read(dir.join(&p.file))?);
                self.written.borrow_mut().push(p.label.clone());
            } else {
                fs::write(dir.join(&p.file), &unit[range])?;
            }
        }
        progress(1.);
        Ok(())
    }
}
fn say(tx: &Tx) -> Say<'_> {
    Say { tx, lang: 0 }
}
fn saved(tablet: &Tablet) -> (tempfile::TempDir, Result<u64>) {
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel();
    let ctl = prewrite::Control::default();
    let result = save(tablet, toy, dir.path(), &|| None, &ctl, &say(&tx));
    (dir, result)
}
fn back(tablet: &Tablet, dir: &Path) -> std::result::Result<(), String> {
    answered(tablet, dir, &|parts| panic!("asked about {parts:?}"))
}
fn answered(
    tablet: &Tablet,
    dir: &Path,
    agree: &dyn Fn(&[&str]) -> Result<bool>,
) -> std::result::Result<(), String> {
    let (tx, _rx) = mpsc::channel();
    let ctl = Default::default();
    restore(tablet, toy, dir, &ctl, &say(&tx), agree).map_err(|e| e.to_string())
}
fn text(key: &'static str, with: &[&str]) -> std::result::Result<(), String> {
    Err(linear::fill(0, key, with))
}

#[test]
fn a_backup_comes_back_and_factory_data_stays() {
    let tablet = Tablet::new();
    let before = tablet.units.borrow().clone();
    let (dir, result) = saved(&tablet);
    assert!(result.unwrap() > 0);
    assert_eq!(*tablet.units.borrow(), before);
    assert!(tablet.untouched());
    assert!(!dir.path().join("backup_manifest.partial").exists());
    let mut left = fs::read_dir(dir.path()).unwrap();
    assert!(left.all(|e| e.unwrap().path().is_file()));

    let own = [(0, "persist"), (0, "keystore"), (0, "proinfo"), (1, "xbl_a"), (4, "abl_b")];
    let user = [
        (0, "userdata"),
        (0, "super"),
        (0, "metadata"),
        (0, "frp"),
        (4, "boot_a"),
        (4, "vbmeta_a"),
        (4, "dtbo_a"),
    ];
    for (lun, name) in own.into_iter().chain(user) {
        tablet.fill(lun, name, 0xee);
    }
    // Another lock state is still the same tablet.
    tablet.lock(1);
    let state = tablet.get(4, "devinfo");
    back(&tablet, dir.path()).unwrap();
    assert!(state == tablet.get(4, "devinfo") && state[145] == 1);
    for (lun, name) in user {
        let range = tablet.at(lun, name);
        assert_eq!(tablet.get(lun, name), before[&lun][range], "{name}");
    }
    // Calibration, lock state and boot firmware are never written back.
    for (lun, name) in own {
        assert!(tablet.get(lun, name).iter().all(|b| *b == 0xee), "{name}");
    }
    let written = tablet.written.borrow();
    let never = |n: &String| n == "gpt" || n == "proinfo" || n == "devinfo" || n.starts_with("abl");
    assert!(!written.iter().any(never));
    // Only these are left in the backup folder, so it can be used again.
    let mut left = fs::read_dir(dir.path()).unwrap();
    assert!(left.all(|e| e.unwrap().path().is_file()));
}
/// Writing any of these could lock the tablet out or lose its factory data.
#[test]
fn security_partitions_are_never_written() {
    for name in [
        "persist", "keystore", "proinfo", "rawdump", "ssd", "gpt", "devinfo", "secdata",
        "storsec", "keymaster_a", "tz_a", "hyp_a", "abl_a", "abl_b", "xbl_a", "modemst1",
        "modemst2", "fsg", "fsc", "a_partition_nobody_knows",
    ] {
        for lun in 0..6 {
            assert_ne!(role(lun, name), Role::Write, "{lun} {name}");
        }
    }
    for lun in EXTRA {
        for name in ["boot_a", "super", "userdata", "metadata", "frp"] {
            assert_ne!(role(lun, name), Role::Write, "{lun} {name}");
        }
    }
}
#[test]
fn a_wrong_tablet_state_stops_before_writing() {
    let tablet = Tablet::new();
    let (dir, result) = saved(&tablet);
    result.unwrap();
    let other = Tablet::new();
    other.name("TESTTAB2");
    assert_eq!(back(&other, dir.path()), text("@se_other", &[]));
    let slot = Tablet::new();
    slot.units.borrow_mut().get_mut(&4).unwrap()[2] = 4;
    assert_eq!(back(&slot, dir.path()), text("@se_slot", &[]));
    assert!(saved(&slot).1.is_err());
    assert!(other.untouched() && slot.untouched());
    // The serial decides, not an area that may be empty or rewritten.
    let same = Tablet::new();
    same.fill(0, "proinfo", 0);
    back(&same, dir.path()).unwrap();
}
#[test]
fn other_firmware_needs_a_yes_and_is_not_written() {
    let tablet = Tablet::new();
    let (dir, result) = saved(&tablet);
    result.unwrap();
    let system = tablet.get(0, "super");
    let firmware = Tablet::new();
    firmware.fill(4, "abl_a", 3);
    firmware.fill(0, "super", 9);
    let asked = RefCell::new(Vec::new());
    let say = |answer: Result<bool>| {
        let answer = RefCell::new(Some(answer));
        answered(&firmware, dir.path(), &|parts| {
            asked.borrow_mut().push(parts.join(","));
            answer.take().unwrap()
        })
    };
    assert_eq!(say(Ok(false)), text("@se_firmware", &["abl_a"]));
    assert_eq!(say(Err("moved".into())), Err("moved".into()));
    assert!(firmware.untouched());
    say(Ok(true)).unwrap();
    assert_eq!(*asked.borrow(), ["abl_a"; 3]);
    assert_eq!(firmware.get(0, "super"), system);
    assert!(firmware.get(4, "abl_a").iter().all(|b| *b == 3));

    // A yes cannot be given for another tablet or slot B: nobody is asked.
    firmware.written.borrow_mut().clear();
    firmware.name("TESTTAB2");
    assert_eq!(back(&firmware, dir.path()), text("@se_other", &[]));
    firmware.name("TESTTAB1");
    firmware.units.borrow_mut().get_mut(&4).unwrap()[2] = 4;
    assert_eq!(back(&firmware, dir.path()), text("@se_slot", &[]));
    assert!(firmware.untouched());
}
/// A real tablet had an empty `proinfo`, so that area cannot decide.
#[test]
fn a_tablet_that_cannot_be_named_is_never_written() {
    let tablet = Tablet::new();
    tablet.fill(0, "proinfo", 0);
    let (dir, result) = saved(&tablet);
    result.unwrap();
    let list = fs::read_to_string(dir.path().join(MANIFEST)).unwrap();
    assert!(!list.contains("TESTTAB1"));
    let other = Tablet::new();
    other.fill(0, "proinfo", 0);
    other.name("TESTTAB2");
    assert_eq!(back(&other, dir.path()), text("@se_other", &[]));
    for blank in [0, 0xff, b'A'] {
        other.fill(4, "devinfo", blank);
        assert_eq!(back(&other, dir.path()), text("@se_unknown", &[]));
        // A backup nobody could restore is not started either.
        let (_dir, none) = saved(&other);
        assert_eq!(none.map(|_| ()).map_err(|e| e.to_string()), text("@se_serial", &[]));
    }
    for bad in ["", "ABC", "AAAAAAAA", "unknown", "AB CD EF"] {
        other.name(bad);
        assert_eq!(back(&other, dir.path()), text("@se_unknown", &[]), "{bad}");
    }
    assert!(other.untouched());

    // A backup whose own `devinfo` was changed is damaged, not trusted.
    let gpt = tablet.units.borrow()[&4][..6 * SECTOR as usize].to_vec();
    let own = devinfo(&toy(&gpt, 4).unwrap()).unwrap().file;
    other.name("TESTTAB2");
    fs::write(dir.path().join(&own), other.get(4, "devinfo")).unwrap();
    assert_eq!(back(&other, dir.path()), text("@se_file", &[&own]));
    assert!(inspect(dir.path(), 0).is_err());
    assert!(other.untouched());
}
/// Reads only the position of the serial in a real `devinfo`. Prints nothing.
#[test]
#[ignore = "requires TB371FC_DEVINFO with devinfo files, separated by ;"]
fn a_real_devinfo_names_its_tablet() {
    let list = std::env::var("TB371FC_DEVINFO").unwrap();
    let files: Vec<_> = list.split(';').map(|p| fs::read(p).unwrap()).collect();
    assert!(!files.is_empty());
    assert!(files.iter().all(|f| serial(f).is_some_and(|s| s.len() == 8)));
}
#[test]
fn a_damaged_backup_is_refused() {
    let tablet = Tablet::new();
    let (dir, result) = saved(&tablet);
    result.unwrap();
    let gpt = tablet.units.borrow()[&4][..6 * SECTOR as usize].to_vec();
    let all = pieces(4, &toy(&gpt, 4).unwrap());
    let name = all.into_iter().find(|p| p.label == "boot_a").unwrap().file;
    let path = dir.path().join(&name);
    let good = fs::read(&path).unwrap();
    let mut bad = good.clone();
    bad[100] ^= 1;
    // The check of the whole backup, without which a restore cannot start.
    let whole = || {
        let (tx, _rx) = mpsc::channel();
        let saved = load(dir.path(), toy, &say(&tx)).map_err(|e| e.to_string())?;
        let rows: Vec<_> = saved.files.iter().collect();
        let ctl = Default::default();
        check_files(dir.path(), &rows, &ctl, &say(&tx)).map_err(|e| e.to_string())
    };
    whole().unwrap();
    fs::write(&path, &bad).unwrap();
    assert_eq!(whole(), text("@se_file", &[&name]));
    // If a file changes after that check, reading the tablet back still tells.
    let late = Tablet::new();
    assert_eq!(back(&late, dir.path()), text("@se_verify", &["boot_a"]));
    fs::write(&path, &good[1..]).unwrap();
    assert_eq!(back(&tablet, dir.path()), text("@se_file", &[&name]));
    fs::remove_file(&path).unwrap();
    assert_eq!(back(&tablet, dir.path()), text("@se_file", &[&name]));
    assert!(tablet.untouched());
    assert!(inspect(dir.path(), 0).is_err());
}
#[test]
fn an_unfinished_backup_leaves_no_list_and_is_removed() {
    // 1 reads the tables, 2 the serial, 3 to 6 the small units, 7 the data, 8 the
    // tables again.
    for call in [1, 2, 7, 8] {
        let tablet = Tablet::new();
        tablet.fail_at.set(call);
        let (dir, result) = saved(&tablet);
        assert!(result.is_err(), "call {call}");
        assert!(!dir.path().join(MANIFEST).exists());
        discard(dir.path());
        assert!(!dir.path().exists(), "call {call}");
    }
    // A unit the tablet does not offer is left out.
    let tablet = Tablet::new();
    tablet.fail_at.set(3);
    let (dir, result) = saved(&tablet);
    result.unwrap();
    assert!(!dir.path().join("gpt1.bin").exists());
    back(&tablet, dir.path()).unwrap();

    let (tx, _rx) = mpsc::channel();
    let dir = tempfile::tempdir().unwrap();
    let ctl = prewrite::Control::default();
    let tight = save(&Tablet::new(), toy, dir.path(), &|| Some(10), &ctl, &say(&tx));
    assert_eq!(tight.map(|_| ()).map_err(|e| e.to_string()), text("@se_space_most", &["0.5 GiB"]));
}
#[test]
fn a_waiting_recovery_command_is_not_restored() {
    let tablet = Tablet::new();
    tablet.fill(0, "misc", 0x62);
    let (dir, result) = saved(&tablet);
    result.unwrap();
    tablet.fill(0, "misc", 0);
    back(&tablet, dir.path()).unwrap();
    assert!(tablet.get(0, "misc").iter().all(|b| *b == 0));
}
#[test]
fn real_sizes_split_into_files_the_loader_can_take() {
    let mut parts = Parts::new();
    parts.insert("super".into(), (8712, 3145728, 0));
    parts.insert("userdata".into(), (3308072, 27385299, 0));
    let all = pieces(0, &parts);
    assert_eq!(total(&all), (3145728 + 27385299) * SECTOR);
    assert!(all.windows(2).all(|w| w[0].file < w[1].file));
    assert!(all.iter().all(|p| p.sectors <= CHUNK && p.file.len() < 48));
    let runs = batches(&all, BATCH);
    assert!(runs.iter().all(|r| total(&all[r.clone()]) <= 8 * G));
    assert_eq!(runs.last().unwrap().end, all.len());
    assert!(runs.windows(2).all(|w| w[0].end == w[1].start));
}
/// The loader keeps the file open and says nothing while it reads.
#[test]
fn reading_shows_how_much_has_arrived() {
    let dir = tempfile::tempdir().unwrap();
    let mut parts = Parts::new();
    parts.insert("super".into(), (8712, 200, 0));
    parts.insert("userdata".into(), (9000, 200, 0));
    let rows = pieces(0, &parts);
    let place = dir.path().to_owned();
    let names: Vec<_> = rows.iter().map(|p| p.file.clone()).collect();
    let (sender, receiver) = mpsc::channel();
    let loader = thread::spawn(move || {
        for name in names {
            let mut file = File::create(place.join(name)).unwrap();
            for _ in 0..2 {
                io::Write::write_all(&mut file, &vec![7; 100 * SECTOR as usize]).unwrap();
                thread::sleep(Duration::from_millis(1200));
            }
        }
        // Its only percentage, for the first file, must not move the bar back.
        sender.send((0.1, String::new())).unwrap();
    });
    let mut seen = Vec::new();
    follow(&receiver, false, dir.path(), &rows, &mut |f| seen.push(f));
    loader.join().unwrap();
    assert_eq!(seen, [0.25, 0.5, 0.75, 1.]);

    let (sender, receiver) = mpsc::channel();
    for p in [0.1, 0.545, 0.99] {
        sender.send((p, String::new())).unwrap();
    }
    drop(sender);
    let mut seen = Vec::new();
    follow(&receiver, true, dir.path(), &rows, &mut |f| seen.push(f));
    assert!(seen.len() == 3 && seen[0] == 0. && (seen[1] - 0.5).abs() < 0.001 && seen[2] == 1.);
}
/// Free space of a small drive that only holds this backup.
fn drive(dir: &Path, size: u64) -> impl Fn() -> Option<u64> + '_ {
    move || Some(MARGIN + size.saturating_sub(used(dir)))
}
#[test]
fn empty_parts_take_no_room_and_come_back() {
    let tablet = Tablet::new();
    tablet.batch.set(16); // The two large partitions arrive one after the other.
    tablet.fill(0, "super", 0);
    let user = tablet.at(0, "userdata");
    {
        // Data at both ends, an odd edge, and one byte in an otherwise empty part.
        let mut units = tablet.units.borrow_mut();
        let area = &mut units.get_mut(&0).unwrap()[user.clone()];
        area[70_001..780_000].fill(0);
        area[400_000] = 1;
    }
    let before = tablet.units.borrow().clone();
    let whole: u64 = before.values().map(|v| v.len() as u64).sum();
    let dir = tempfile::tempdir().unwrap();
    assert!(sparse::supported(dir.path()), "these tests need a temporary folder on NTFS");
    let (tx, _rx) = mpsc::channel();
    // Enough for the data and the largest piece, not for everything at full size.
    let space = drive(dir.path(), 1_200_000);
    assert!(whole > 1_500_000);
    let ctl = prewrite::Control::default();
    let bytes = save(&tablet, toy, dir.path(), &space, &ctl, &say(&tx)).unwrap();
    let info = load(dir.path(), toy, &say(&tx)).unwrap().info;
    assert!(info.bytes >= bytes && info.disk < info.bytes / 2, "{info:?}");

    // The files read as if nothing was left out.
    let gpt = before[&0][..6 * SECTOR as usize].to_vec();
    for p in pieces(0, &toy(&gpt, 0).unwrap()) {
        let range = (p.start * SECTOR) as usize..((p.start + p.sectors) * SECTOR) as usize;
        assert!(fs::read(dir.path().join(&p.file)).unwrap() == before[&0][range], "{}", p.file);
    }
    // Old data on the tablet is overwritten by the empty parts too.
    tablet.fill(0, "super", 0xee);
    tablet.fill(0, "userdata", 0xee);
    back(&tablet, dir.path()).unwrap();
    for name in ["super", "userdata"] {
        assert!(tablet.get(0, name) == before[&0][tablet.at(0, name)], "{name}");
    }
}
#[test]
fn a_drive_that_fills_up_stops_the_backup() {
    let tablet = Tablet::new(); // Nothing on it is empty.
    tablet.batch.set(16);
    let dir = tempfile::tempdir().unwrap();
    let (tx, _rx) = mpsc::channel();
    let space = drive(dir.path(), 1_200_000);
    let ctl = prewrite::Control::default();
    let full = save(&tablet, toy, dir.path(), &space, &ctl, &say(&tx));
    assert_eq!(full.map(|_| ()).map_err(|e| e.to_string()), text("@se_space_most", &["0.5 GiB"]));
    assert!(tablet.calls.get() > 7, "it stopped before reading");
    assert!(!dir.path().join(MANIFEST).exists());
    discard(dir.path());
    assert!(!dir.path().exists());
}
/// The bundled loader reads our lists without a port, so no device is touched.
#[test]
#[ignore = "requires TB371FC_FH_LOADER with the path of the bundled fh_loader.exe"]
fn the_loader_accepts_our_lists() {
    let tool = std::env::var_os("TB371FC_FH_LOADER").unwrap();
    let tablet = Tablet::new();
    let (dir, result) = saved(&tablet);
    result.unwrap();
    let gpt = tablet.units.borrow()[&4][..6 * SECTOR as usize].to_vec();
    let rows = pieces(4, &toy(&gpt, 4).unwrap());
    for (write, name) in [(true, "."), (false, "read")] {
        let place = dir.path().join(name);
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join("transfer.xml"), xml(&rows, write)).unwrap();
        let out = cmd(&tool)
            .current_dir(&place)
            .args([
                "--simulate",
                "--memoryname=ufs",
                "--noprompt",
                "--zlpawarehost=1",
                "--sendxml=transfer.xml",
                "--search_path=.",
                "--showpercentagecomplete",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{text}");
        assert!(text.contains("COM PORT NOT OPENED"), "{text}");
        assert!(text.contains("{All Finished Successfully}"), "{text}");
        assert!(!text.contains("{ERROR"), "{text}");
    }
}
