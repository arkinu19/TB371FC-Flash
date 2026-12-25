use super::*;
use serde_json::json;

#[test]
fn offers_only_complete_newer_releases() {
    let manifest = |v: &str| json!({"version":v,"size":1234,"sha256":"a".repeat(64)});
    let o = offer(&manifest("1.10.0"), "1.9.9").unwrap();
    assert_eq!((o.version.as_str(), o.size), ("1.10.0", 1234));
    for v in ["1.9.9", "1.9.8", "0.99.0", "v1.10.0", "1.10", "1.10.0-rc1", "1.10.0.1", "2.+1.0", "2.0.0/../x", ""] {
        assert_eq!(offer(&manifest(v), "1.9.9"), None, "{v}");
    }
    for (key, bad) in [
        ("size", json!(MAX_ZIP + 1)),
        ("size", json!(0)),
        ("size", json!("1234")),
        ("sha256", Value::Null),
        ("sha256", json!("12")),
        ("sha256", json!("../".repeat(22))),
    ] {
        let mut m = manifest("2.0.0");
        m[key] = bad;
        assert_eq!(offer(&m, "1.9.9"), None, "{key}");
    }
    assert_eq!(offer(&json!([]), "1.9.9"), None);
}
#[test]
fn release_cannot_touch_user_files_or_escape() {
    for good in ["TB371FC-Flash.exe", "GITHUB-등록.md", "tools/adb.exe", "driver/serial/amd64/a.sys", "profiles/x.json"] {
        assert!(allowed(good), "{good}");
    }
    for bad in ["", "language.txt", "Language.TXT", "packages/a.zip", "logs/a.log", "KernelMaker.json", "../a.exe",
        "tools/../../a.exe", "tools//a", "/a.exe", "C:/a.exe", "tools\\a.exe", "tools/a:b", ".update/a.txt", "tools/a. "] {
        assert!(!allowed(bad), "{bad}");
    }
}
fn package(dir: &Path, extra: &[&str], skip: &str) -> PathBuf {
    let path = dir.join("p.zip");
    let mut z = zip::ZipWriter::new(File::create(&path).unwrap());
    let opt = zip::write::SimpleFileOptions::default();
    for name in REQUIRED.iter().filter(|n| **n != skip).chain(extra) {
        z.start_file(format!("{PREFIX}{name}"), opt).unwrap();
        z.write_all(format!("new {name}").as_bytes()).unwrap();
    }
    z.finish().unwrap();
    path
}
fn install_old(home: &Path) {
    for name in REQUIRED {
        let p = home.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, format!("old {name}")).unwrap();
    }
    fs::write(home.join("tools/adb.exe"), "new tools/adb.exe").unwrap(); // unchanged
    fs::write(home.join("language.txt"), "English").unwrap();
    fs::create_dir(home.join("packages")).unwrap();
    fs::write(home.join("packages/keep.zip"), "mine").unwrap();
}
#[test]
fn package_is_checked_before_staging_completes() {
    let t = tempfile::tempdir().unwrap();
    for (i, (extra, skip)) in [
        (&["language.txt"][..], ""),
        (&["../evil.exe"][..], ""),
        (&[][..], "tools/fh_loader.exe"),
    ]
    .into_iter()
    .enumerate()
    {
        let stage = t.path().join(i.to_string());
        fs::create_dir(&stage).unwrap();
        assert!(extract(&package(t.path(), extra, skip), &stage).is_err());
    }
    assert!(!t.path().join("evil.exe").exists());
}
#[test]
fn replaces_changed_files_and_keeps_user_files() {
    let (t, stage) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    install_old(t.path());
    let source = tempfile::tempdir().unwrap();
    extract(&package(source.path(), &["tools/new.dll"], ""), stage.path()).unwrap();
    let first = apply(stage.path(), t.path()).unwrap();
    let read = |p: &str| fs::read_to_string(t.path().join(p)).unwrap();
    for name in REQUIRED {
        assert_eq!(read(name), format!("new {name}"));
    }
    assert_eq!(read("tools/new.dll"), "new tools/new.dll");
    assert_eq!(read("language.txt"), "English");
    assert_eq!(read("packages/keep.zip"), "mine");
    assert_eq!(fs::read_to_string(first.join(EXE)).unwrap(), format!("old {EXE}"));
    assert!(!first.join("tools/adb.exe").exists());
    // Only the latest backup remains.
    fs::write(stage.path().join(EXE), "newer").unwrap();
    let second = apply(stage.path(), t.path()).unwrap();
    assert_eq!(read(EXE), "newer");
    assert!(second.exists() && !first.exists());
}
#[test]
fn failure_restores_every_file() {
    let (t, stage) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    install_old(t.path());
    for name in REQUIRED {
        let p = stage.path().join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, format!("new {name}")).unwrap();
    }
    // The program is replaced last; hold it without delete sharing.
    let held = File::options().read(true).share_mode(1).open(t.path().join(EXE)).unwrap();
    assert!(apply(stage.path(), t.path()).is_err());
    drop(held);
    for name in REQUIRED.iter().filter(|n| **n != "tools/adb.exe") {
        assert_eq!(fs::read_to_string(t.path().join(name)).unwrap(), format!("old {name}"));
    }
    assert_eq!(fs::read_dir(t.path().join(".update")).unwrap().count(), 0);
    apply(stage.path(), t.path()).unwrap();
}
#[test]
fn only_a_job_in_another_window_blocks_installation() {
    let t = tempfile::tempdir().unwrap();
    let ms = Duration::from_millis;
    fs::write(t.path().join(EXE), "old").unwrap();
    let window = || Updater { stamp: stamp(t.path()), ..Default::default() };
    let (mut a, mut b) = (window(), window());
    // Open windows without a job.
    lease(t.path(), true, ms(0)).unwrap();
    // Two jobs may run, and both must end first.
    assert!(a.hold_in(t.path(), ms(0)) && b.hold_in(t.path(), ms(0)));
    let blocked = |wait| lease(t.path(), true, wait).is_err_and(|e| in_use(e.as_ref()));
    assert!(blocked(ms(0)));
    let (ctx, mut history) = (egui::Context::default(), History::new());
    a.poll(&ctx, &mut history);
    assert!(a.lease.is_none() && blocked(ms(150)));
    b.poll(&ctx, &mut history);
    lease(t.path(), true, ms(0)).unwrap();
    // A brief lock is waited for.
    let held = lease(t.path(), false, ms(0)).unwrap();
    let release = thread::spawn(move || {
        thread::sleep(ms(300));
        drop(held);
    });
    lease(t.path(), true, ms(5000)).unwrap();
    release.join().unwrap();
    // A folder that cannot be used is no reason to refuse a job.
    let file = t.path().join("file");
    fs::write(&file, "x").unwrap();
    assert!(window().hold_in(&file, ms(0)));
}
#[test]
fn a_window_with_a_replaced_program_starts_no_job_and_installs_nothing_older() {
    let (t, stage) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    install_old(t.path());
    let old = stamp(t.path());
    let window = || Updater { stamp: old, ..Default::default() };
    // While another window is replacing the files.
    let mut w = window();
    let guard = lease(t.path(), true, Duration::ZERO).unwrap();
    assert!(!w.hold_in(t.path(), Duration::ZERO) && w.outdated && w.lease.is_none());
    fs::rename(t.path().join(EXE), t.path().join("gone")).unwrap();
    assert!(!replaced(t.path(), old));
    fs::write(t.path().join(EXE), "a newer release").unwrap();
    drop(guard);
    assert!(replaced(t.path(), old) && !replaced(t.path(), None));
    let mut w = window();
    assert!(!w.hold_in(t.path(), Duration::ZERO) && w.lease.is_none());
    fs::write(stage.path().join(EXE), "an older stage").unwrap();
    assert!(install(Some(stage.path()), t.path(), old).unwrap());
    assert_eq!(fs::read_to_string(t.path().join(EXE)).unwrap(), "a newer release");
    let now = stamp(t.path());
    assert!(!install(None, t.path(), now).unwrap());
    assert!(install(Some(stage.path()), t.path(), now).unwrap());
    assert_eq!(fs::read_to_string(t.path().join(EXE)).unwrap(), "an older stage");
}
#[test]
#[ignore = "downloads a published Flash release"]
fn live_release_is_readable() {
    // Absent before the first self-updating release; never an error.
    println!("{:?}", releases::blob(MANIFEST, 64 << 10, true, 30).unwrap().map(|b| b.len()));
    let t = tempfile::tempdir().unwrap();
    let zip = t.path().join("a.partial");
    let part = download::Part { before: 0, length: 22697959, total: 22697959, index: 1, count: 1 };
    download::Job::default()
        .fetch(&format!("{DOWNLOAD}v1.6.1/{ASSET}"), &zip, part, true)
        .unwrap();
    assert_eq!(digest(&zip).unwrap(), "2d4d822578d2143bf28214cc6eb5e131b83a88ce0026e74da8cb5b1f69de6ccc");
    let stage = t.path().join("s");
    fs::create_dir(&stage).unwrap();
    extract(&zip, &stage).unwrap();
}
fn click(updater: &mut Updater, ctx: &egui::Context, idle: bool, label: &str) -> bool {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1060., 670.));
    let mut at = None;
    let mut closed = false;
    for frame in 0..6 {
        let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        if let Some(pos) = at {
            input.events.push(egui::Event::PointerMoved(pos));
            if frame >= 4 {
                input.events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: frame == 4, modifiers: Default::default(),
                });
            }
        }
        let out = ctx.run(input, |ctx| updater.show(ctx, &|s| s.into(), idle));
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.text() == label {
                    at = Some(t.visual_bounding_rect().center());
                }
            }
        }
        closed |= out.viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Close));
    }
    closed
}
#[test]
fn prompt_buttons_and_busy_state() {
    let ctx = egui::Context::default();
    ctx.set_fonts(crate::load_fonts().unwrap());
    let mut u = Updater::preview();
    assert!(!click(&mut u, &ctx, false, "지금 다시 시작"));
    assert!(u.prompt && !u.restart, "a busy app must not show the prompt");
    assert!(!click(&mut u, &ctx, true, "종료할 때 설치"));
    assert!(!u.prompt && !u.restart);
    u.open();
    assert!(click(&mut u, &ctx, true, "지금 다시 시작"));
    assert!(!u.prompt && u.restart);
}
#[test]
fn brief_locks_do_not_abort_an_update() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("a"), t.path().join("b"));
    fs::write(&a, "x").unwrap();
    let held = File::options().read(true).share_mode(1).open(&a).unwrap();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    rename(&a, &b).unwrap();
    release.join().unwrap();
    assert!(b.is_file() && !a.exists());
    assert!(rename(&a, &b).is_err());
}
#[test]
fn prune_keeps_only_the_wanted_partial() {
    let t = tempfile::tempdir().unwrap();
    for n in ["aa.zip", "aa.partial", "bb.partial", "in-use.lock"] {
        fs::write(t.path().join(n), "x").unwrap();
    }
    prune(t.path(), "aa");
    let mut left: Vec<_> = fs::read_dir(t.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["aa.partial", "in-use.lock"]);
}
#[test]
fn leaving_waits_for_the_background_job_and_drops_its_stage() {
    let t = tempfile::tempdir().unwrap();
    let dir = tempfile::Builder::new().prefix("stage-").tempdir_in(t.path()).unwrap();
    let path = dir.path().to_owned();
    let (tx, rx) = mpsc::channel();
    let mut u = Updater { rx: Some(rx), ..Default::default() };
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        let _ = tx.send(Ok(Some(Stage { dir, version: "9.9.9".into() })));
    });
    u.leave(&|s| s.into());
    assert!(!path.exists());
    assert!(PENDING.lock().unwrap().is_none());
}
