//! Presses the real buttons, screen by screen. Nothing is drawn on the desktop
//! and no job runs: in tests a start is only written down.
use super::{
    flow::*,
    render_tests::{app, choose, state},
    words::w,
    *,
};
use egui::{Event, PointerButton, Pos2, Rect, Shape};

struct Hand {
    app: App,
    ctx: egui::Context,
    words: Vec<(String, Rect)>,
    time: f64,
    copied: String,
}
impl Hand {
    fn new() -> Self {
        let fonts = load_fonts().unwrap();
        let ctx = egui::Context::default();
        ctx.set_fonts(localized_fonts(fonts.clone(), 0));
        theme(&ctx);
        STARTED.take();
        let app = app(&fonts, 0);
        let mut me = Self { app, ctx, words: Vec::new(), time: 0., copied: String::new() };
        me.rest();
        me
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, DESIGN.into())),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run(input, |ctx| {
            let languages = app.languages.clone();
            let tr = |s: &str| languages.translate(0, s).to_string();
            app.workspace(ctx, &tr, 0);
        });
        fn walk(shape: Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Vec(all) => all.into_iter().for_each(|s| walk(s, clip, out)),
                Shape::Text(t) => {
                    let area = t.galley.rect.translate(t.pos.to_vec2());
                    if clip.contains(area.center()) {
                        out.push((t.galley.text().to_owned(), area));
                    }
                }
                _ => {}
            }
        }
        for c in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = c {
                self.copied = text;
            }
        }
        self.words.clear();
        for s in output.shapes {
            walk(s.shape, s.clip_rect, &mut self.words);
        }
    }
    /// Let the layout settle.
    fn rest(&mut self) {
        (0..14).for_each(|_| self.frame(Vec::new()));
    }
    fn sees(&self, key: &'static str) -> bool {
        self.words.iter().any(|(s, _)| s == w(0, key))
    }
    /// The last one drawn is on top.
    fn press(&mut self, label: &str) {
        let found = self.words.iter().rev().find(|(s, _)| s == label);
        let at = found.unwrap_or_else(|| panic!("no {label:?} in {:?}", self.words)).1.center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![Event::PointerGone]);
        self.rest();
    }
    fn tap(&mut self, key: &'static str) {
        self.press(w(0, key));
    }
    fn on(&self, step: Step) {
        assert_eq!(self.app.flow.step, step);
    }
    fn tick_all(&mut self) {
        for key in self.app.check_keys() {
            if !self.app.flow.checks.contains(key) {
                let label = self.app.check_label(key, 0);
                self.press(&label);
                assert!(self.app.flow.checks.contains(key), "{key}");
            }
        }
    }
}

#[test]
fn a_full_install_is_pressed_through_to_the_start() {
    let mut h = Hand::new();
    h.tap("@full");
    assert_eq!(h.app.flow.goal, Some(Goal::Full));
    h.tap("@next_file");
    h.on(Step::Pick); // Nothing is chosen yet.
    let first = h.app.options(Goal::Full).remove(0);
    h.app.flow.ready.insert(file(&first).to_owned());
    h.press(&presentation::title(&first, 0));
    assert_eq!(h.app.flow.chosen.as_ref(), Some(&first));
    h.tap("@next_file");
    h.on(Step::File);
    h.tap("@next_link");
    h.on(Step::Link);
    h.tap("@next_check");
    h.on(Step::Link); // No tablet.
    h.app.state = Some(state("TB371FC", "", ""));
    h.rest();
    h.tap("@next_check");
    h.on(Step::Check);
    let left = words::f(0, "@left", &["3"]);
    h.press(&format!("{} \u{b7} {left}", w(0, "@start")));
    assert!(STARTED.take().is_empty(), "started without the confirmations");
    h.tick_all();
    h.tap("@start");
    assert_eq!(STARTED.take(), ["1"]);
    assert_eq!(h.app.items[h.app.pick], first);

    // A tablet that goes away takes the start with it.
    h.app.state = Some(state("", "", ""));
    h.rest();
    h.tap("@start");
    assert!(STARTED.take().is_empty());
    h.tap("@prev");
    h.on(Step::Link);
    h.tap("@home");
    assert_eq!(h.app.flow.goal, None);
}
#[test]
fn a_dead_tablet_is_connected_with_the_guide() {
    let mut h = Hand::new();
    choose(&mut h.app, Goal::Kernel);
    h.app.flow.step = Step::Link;
    h.rest();
    h.tap("@l_guide");
    assert!(h.sees("@g_power"));
    h.tap("@g_off");
    assert!(h.sees("@g_vol") && h.sees("@g_cable"));
    h.app.state = Some(state("", "", "COM5"));
    h.rest();
    // An install takes the port without a question. The ticks still come first.
    assert!(!h.sees("@g_yes") && h.app.passed(Step::Link));
    assert_eq!(h.app.flow.port.as_deref(), Some("COM5"));
    h.tap("@next_check");
    h.on(Step::Check);
    assert!(!h.app.flow.checks.contains("@ck_one") && !h.app.can_start());
    h.tick_all();
    // Another port is another tablet until it is confirmed too.
    h.app.state = Some(state("", "", "COM9"));
    h.rest();
    assert_eq!(h.app.flow.port, None);
    assert!(!h.app.can_start());

    // Back on the connection step the new port is taken, and is ticked again.
    h.app.go(Step::Link);
    h.rest();
    assert_eq!(h.app.flow.port.as_deref(), Some("COM9"));
    assert!(!h.app.flow.checks.contains("@ck_one") && !h.app.can_start());
}
#[test]
fn a_backup_still_asks_about_the_port() {
    let mut h = Hand::new();
    h.app.begin(Goal::Backup);
    h.app.flow.step = Step::Link;
    h.app.state = Some(state("", "", "COM5"));
    h.rest();
    assert!(h.sees("@g_yes") && !h.app.passed(Step::Link));
    h.tap("@g_yes");
    assert_eq!(h.app.flow.port.as_deref(), Some("COM5"));
    h.app.state = Some(state("", "", "COM9"));
    h.rest();
    assert!(!h.app.passed(Step::Link), "an unconfirmed port was used");
    h.tap("@g_cancel");
    h.on(Step::File);
}
#[test]
fn a_backup_and_a_restore_reach_the_start() {
    let mut h = Hand::new();
    h.tap("@backup");
    h.tap("@next_place");
    h.on(Step::File);
    h.tap("@next_link");
    h.on(Step::File); // No folder.
    let dir = tempfile::tempdir().unwrap();
    h.app.flow.folder = dir.path().display().to_string();
    h.app.state = Some(state("TB371FC", "", ""));
    h.rest();
    h.tap("@next_link");
    h.tap("@next_check_bk");
    h.on(Step::Check);
    h.tick_all();
    h.tap("@start_save");
    assert_eq!(STARTED.take(), ["Save"]);

    h.tap("@home");
    h.tap("@backup");
    h.tap("@bk_restore");
    assert!(h.app.flow.restore && h.app.flow.folder.is_empty());
    h.tap("@next_inspect");
    // An empty folder is not a backup and leads nowhere.
    h.app.flow.folder = dir.path().display().to_string();
    h.rest();
    assert!(h.sees("@saved_bad"));
    h.tap("@next_link");
    h.on(Step::File);
    h.app.flow.saved = Some(Ok(crate::backup::Info { created: "now".into(), bytes: 1, disk: 1 }));
    h.rest();
    h.tap("@next_link");
    h.on(Step::File); // Not checked yet.
    h.tap("@saved_check");
    assert_eq!(STARTED.take(), ["Inspect"]);
    let key = h.app.backup_key();
    h.app.flow.ready.insert(key);
    h.rest();
    h.tap("@next_link");
    h.tap("@next_check_bk");
    h.tick_all();
    h.tap("@start_restore");
    assert_eq!(STARTED.take(), ["Restore"]);
}
#[test]
fn a_restore_opens_the_newest_usual_backup() {
    let home = tempfile::tempdir().unwrap();
    let usual = home.path().join("TB371FC_Backups");
    crate::backup::USUAL.set(Some(usual.clone()));
    let mut h = Hand::new();
    // Nothing saved yet: a backup may go there, a restore has to ask.
    h.tap("@backup");
    h.tap("@next_place");
    assert_eq!(h.app.flow.folder, usual.display().to_string());
    assert!(h.sees("@place_usual") && h.app.save_folder_ok() && !usual.exists());
    h.tap("@prev");
    h.tap("@bk_restore");
    h.tap("@next_inspect");
    assert!(h.app.flow.folder.is_empty() && h.sees("@open_sub") && h.sees("@pick_folder"));

    // The other tool's folder sorts last, but is no backup of this app.
    for (name, format) in [
        ("TB371FC-Backup-20261224-1844", "TB371FC-Backup"),
        ("TB371FC-Backup-20261225-0900", "TB371FC-Backup"),
        ("TB371FC_EDL_Backup_20261226_101010", "other"),
    ] {
        std::fs::create_dir_all(usual.join(name)).unwrap();
        let list = serde_json::json!({ "format": format }).to_string();
        std::fs::write(usual.join(name).join("backup_manifest.json"), list).unwrap();
    }
    h.tap("@prev");
    h.tap("@bk_save");
    h.tap("@bk_restore");
    h.tap("@next_inspect");
    assert!(h.app.flow.folder.ends_with("TB371FC-Backup-20261225-0900"), "{}", h.app.flow.folder);
    assert!(h.sees("@open_usual") && h.sees("@pick_other"));
    // Opening it is not enough: it still has to be complete and checked.
    assert!(h.sees("@saved_bad") && !h.app.passed(Step::File));
    crate::backup::USUAL.set(None);
}
#[test]
fn a_relock_needs_the_word_and_fastboot() {
    let mut h = Hand::new();
    h.tap("@boot");
    h.tap("@relock");
    assert_eq!(h.app.lock_choice, 4);
    h.app.state = Some(state("", "USB", ""));
    h.rest();
    h.tap("@next_link");
    h.tap("@next_check");
    h.on(Step::Check);
    assert!(h.sees("@ck_relock_one"));
    h.tick_all();
    assert!(!h.app.can_start());
    h.app.confirm = "LOCK".into();
    h.app.state = Some(state("", "USB, OTHER", ""));
    assert!(!h.app.can_start());
    h.app.state = Some(state("", "USB", ""));
    h.rest();
    h.tap("@start_lock");
    assert_eq!(STARTED.take(), ["4"]);
}
#[test]
fn relock_results_do_not_prompt_for_a_second_lock() {
    for (message, end, title) in [
        (relock::ALREADY_LOCKED, End::Done, "@d_locked"),
        (relock::LOCK_SENT, End::Done, "@d_confirm_lock"),
        (relock::UNCONFIRMED, End::Failed, "@x_lock_unknown"),
    ] {
        let mut h = Hand::new();
        h.app.begin(Goal::Boot);
        h.app.lock_choice = 4;
        h.app.flow.step = Step::Run;
        h.app.flow.end = Some(Finish {
            job: Job::Task(4), end, message: message.into(), wrote: false, switched: false,
        });
        h.rest();
        assert!(h.sees(title) && !h.sees("@retry"));
        assert_eq!(h.sees("@d_boot_next"), message == relock::LOCK_SENT);
        h.tap("@home");
        assert_eq!(h.app.flow.goal, None);
        assert!(STARTED.take().is_empty());
    }
}
#[test]
fn a_force_update_lists_its_packages_at_once() {
    let mut h = Hand::new();
    h.tap("@force");
    let p = h.app.options(Goal::Force).remove(0);
    let name = presentation::title(&p, 0);
    assert!(h.sees("@force_head") && h.sees("@force_body"));
    assert!(!name.contains("\u{bbf8}\u{ac80}\u{c99d}"), "{name}");
    h.press(&name);
    assert_eq!(h.app.flow.chosen, Some(p));
    assert!(!h.app.check_keys().contains(&"@ck_backup"));
}
#[test]
fn kernels_are_listed_by_kind_and_version() {
    let mut h = Hand::new();
    super::render_tests::kernels(&mut h.app, 6);
    h.tap("@kernel");
    for (i, family) in presentation::FAMILIES.into_iter().enumerate() {
        h.press(family);
        assert_eq!((h.app.flow.family, h.app.flow.chosen.is_none()), (i, true));
        // All seven fit on one page, the newest first.
        let mut seen: Vec<_> = h.words.iter().filter(|(s, _)| s.ends_with("\u{cd5c}\u{c801}\u{d654}")).collect();
        seen.sort_by_key(|(_, r)| (r.top() as i32, r.left() as i32));
        let seen: Vec<_> = seen.into_iter().map(|(s, _)| s.split(' ').next().unwrap()).collect();
        assert_eq!(seen, ["V6", "V5", "V4", "V3", "V2", "V1"]);
        assert_eq!(h.words.iter().filter(|(s, _)| *s == w(0, "@o_newest")).count(), 1);
        h.press("V4 \u{b7} \u{cd5c}\u{c801}\u{d654}");
        let p = h.app.flow.chosen.clone().unwrap();
        assert_eq!((presentation::is_ksu(&p) as usize, presentation::version(&p)), (i, Some(4)));
    }
    // A hidden choice would be installed unseen, so changing the tab drops it.
    h.press(presentation::FAMILIES[0]);
    assert!(h.app.flow.chosen.is_none() && !h.app.passed(Step::Pick));
}
#[test]
fn a_recovery_kernel_uses_rom_check_and_skips_manual_base() {
    let mut h = Hand::new();
    super::render_tests::kernels(&mut h.app, 3);
    let item = h.app.items.iter_mut()
        .find(|p| p["variant"] == "nonroot" && p["display_version"] == 3).unwrap();
    item["edl_recovery"] = serde_json::json!({"rom":"R99.9"});
    let first = item.clone();
    let other = h
        .app
        .options(Goal::Kernel)
        .into_iter()
        .find(|p| p != &first)
        .unwrap();

    assert!(bases(&first).is_empty());

    h.tap("@kernel");
    h.press(presentation::FAMILIES[presentation::is_ksu(&first) as usize]);
    assert!(h.words.iter().any(|(s, _)| s.contains("R99.9")));
    h.app.flow.ready.insert(file(&first).to_owned());
    h.press(&presentation::version_title(&first, 0));
    assert_eq!(h.app.flow.chosen.as_ref(), Some(&first));
    assert!(h.app.flow.base.is_none() && !h.app.needs_base());

    h.tap("@next_file");
    h.on(Step::File);
    h.tap("@next_link");
    h.on(Step::Link);
    h.app.state = Some(state("", "", "COM5"));
    h.rest();
    h.tap("@next_check");
    h.on(Step::Check);

    assert!(!h.sees("@base_q"));
    let auto_note = words::f(0, "@c_rom_auto", &["R99.9"]);
    assert!(h.words.iter().any(|(s, _)| s == &auto_note));
    assert_eq!(
        h.app.check_keys(),
        ["@ck_one", "@ck_slot", "@ck_rom", "@ck_backup"]
    );
    for key in ["@ck_one", "@ck_slot", "@ck_backup"] {
        h.tap(key);
    }
    assert_eq!(h.app.remaining(), 1);
    assert!(!h.app.can_start());
    let left = words::f(0, "@left", &["1"]);
    h.press(&format!("{} \u{b7} {left}", w(0, "@start")));
    assert!(STARTED.take().is_empty(), "started without the ROM confirmation");

    let rom_check = h.app.check_label("@ck_rom", 0);
    h.press(&rom_check);
    assert!(h.app.can_start());
    h.tap("@start");
    assert_eq!(STARTED.take(), ["1"]);
    assert!(h.app.kernel_base.is_none() && h.app.ack);

    // Changing the selected package or EDL port clears the confirmation.
    h.app.choose(other);
    assert!(h.app.flow.checks.is_empty() && !h.app.ack);
    h.app.choose(first);
    h.app.go(Step::Check);
    h.rest();
    h.tick_all();
    assert!(h.app.can_start());
    h.app.state = Some(state("", "", "COM9"));
    h.rest();
    assert!(
        h.app.flow.port.is_none()
            && !h.app.flow.checks.contains("@ck_one")
            && !h.app.flow.checks.contains("@ck_rom")
            && !h.app.can_start()
    );
}
#[test]
fn the_driver_button_installs_only_what_is_missing() {
    let mut h = Hand::new();
    // Installed already: the settings open, and only the button there installs again.
    h.press("9008 드라이버 설치됨");
    assert!(STARTED.take().is_empty() && h.app.flow.dialog == Some(Dialog::Settings));
    h.press("9008 드라이버 재설치");
    assert_eq!(STARTED.take(), ["6"]);
    assert!(h.app.flow.dialog.is_none());
    for (driver, label) in [
        (edl::Driver::Missing, "9008 드라이버 설치"),
        (edl::Driver::Problem, "9008 드라이버 재설치"),
    ] {
        h.app.driver = Some(driver);
        h.rest();
        h.press(label);
        assert_eq!(STARTED.take(), ["6"], "{label}");
    }
    h.app.driver = Some(edl::Driver::Unknown);
    h.rest();
    h.press("9008 드라이버 조회 실패");
    assert!(STARTED.take().is_empty() && h.app.manual_scan);
}
#[test]
fn the_driver_button_leaves_the_open_page_alone() {
    let mut h = Hand::new();
    h.app.flow.goal = Some(Goal::Boot);
    h.app.driver = Some(edl::Driver::Problem);
    h.app.flow.step = Step::Run;
    h.app.flow.end = Some(Finish {
        job: Job::Task(4),
        end: End::Failed,
        message: "why".into(),
        wrote: false,
        switched: false,
    });
    h.rest();
    h.press("9008 드라이버 재설치");
    assert_eq!(STARTED.take(), ["6"]);
    assert!(h.app.flow.end.is_some(), "the result is gone");

    // The same while the confirmations are open.
    let (tx, rx) = mpsc::channel();
    h.app.flow.end = None;
    h.app.flow.step = Step::Check;
    h.app.flow.running = Some(Job::Task(6));
    h.app.worker = Some(rx);
    h.app.after_launch();
    h.on(Step::Check);

    // Why it did not work is shown at once.
    drop(tx);
    h.app.worker = None;
    h.app.progress = -1.;
    h.rest();
    h.on(Step::Check);
    assert_eq!(h.app.flow.dialog, Some(Dialog::Log));
}
#[test]
fn a_restored_backup_is_not_the_place_for_the_next_one() {
    let mut h = Hand::new();
    h.tap("@backup");
    h.app.flow.restore = true;
    h.app.flow.folder = r"D:\TB371FC-Backup-20261224-1530".into();
    h.app.flow.usual = Some(false);
    h.tap("@home");
    h.tap("@backup");
    assert_eq!(h.app.flow.folder, "");
    // A folder chosen for saving is kept, and still counts as a choice.
    h.app.flow.folder = r"D:\Mine".into();
    h.app.flow.usual = Some(false);
    h.tap("@home");
    h.tap("@backup");
    assert_eq!((h.app.flow.folder.as_str(), h.app.flow.usual), (r"D:\Mine", Some(false)));
}
#[test]
fn a_package_that_is_nowhere_is_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hand::new();
    h.app.dir = dir.path().display().to_string();
    let item = h.app.options(Goal::Full).remove(0);
    let have = h.app.options(Goal::Full).len();
    let all = h.app.items.len();
    let listed = |h: &Hand| h.app.options(Goal::Full).contains(&item);
    h.app.remote.as_mut().unwrap().remove(file(&item));
    assert!(!listed(&h) && h.app.options(Goal::Full).len() == have - 1);
    // Also while the list is read again, and it is no download to continue.
    let (_tx, rx) = mpsc::channel();
    h.app.feed = Some(rx);
    assert!(!listed(&h));
    h.app.feed = None;
    let left = dir.path().join(format!("{}.001.partial", file(&item)));
    std::fs::write(&left, "1234").unwrap();
    h.app.flow.disk = None;
    assert!(h.app.unfinished().is_none());
    // Its files can still be deleted, so it stays known.
    assert_eq!(h.app.items.len(), all);

    // On this PC it can be used, whatever GitHub has.
    std::fs::write(dir.path().join(file(&item)), "1234").unwrap();
    assert!(listed(&h));
    std::fs::remove_file(dir.path().join(file(&item))).unwrap();
    assert!(!listed(&h));
    // Without an answer from GitHub nothing is known to be missing.
    h.app.remote = None;
    assert!(listed(&h));
}
#[test]
fn a_stopped_download_can_be_thrown_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Hand::new();
    h.app.dir = dir.path().display().to_string();
    let item = h.app.options(Goal::Full).remove(0);
    let left = dir.path().join(format!("{}.001.partial", file(&item)));
    let other = dir.path().join("mine.txt");
    for path in [&left, &other] {
        std::fs::write(path, "1234").unwrap();
    }
    h.app.flow.disk = None;
    h.rest();
    h.tap("@drop");
    assert!(h.app.flow.dialog == Some(Dialog::Drop) && left.exists());
    h.tap("@drop_keep");
    assert!(h.app.flow.dialog.is_none() && left.exists());

    // The same from the page of the package, which then goes back to the list.
    h.tap("@resume");
    h.on(Step::File);
    h.app.flow.disk = None;
    h.rest();
    h.tap("@drop");
    h.tap("@drop_yes");
    h.on(Step::Pick);
    assert!(!left.exists() && other.exists() && h.app.flow.dialog.is_none());
    h.tap("@home");
    assert!(!h.sees("@resume") && !h.sees("@drop"));
}
/// Every frame counts here: a page that settles again is seen as a twitch.
#[test]
fn changing_the_kernel_kind_moves_nothing_else() {
    let mut h = Hand::new();
    super::render_tests::kernels(&mut h.app, 9);
    // One kind fills more than a page, the other has two rows, then none.
    let ksu = |p: &Value| package_category(p) == 2 && presentation::is_ksu(p);
    for keep in [3, 0] {
        let mut left: i32 = keep;
        h.app.items.retain(|p| !ksu(p) || {
            left -= 1;
            left >= 0
        });
        h.tap("@kernel");
        let still = |h: &Hand| {
            let mut all = presentation::FAMILIES.to_vec();
            all.push(w(0, "@kernel"));
            let find = |t: &str| h.words.iter().find(|(s, _)| s == t).unwrap().1;
            all.into_iter().map(|t| (find(t).left(), find(t).center().y, find(t).height())).collect::<Vec<_>>()
        };
        let before = still(&h);
        for (i, family) in presentation::FAMILIES.into_iter().enumerate().rev().chain([(1, presentation::FAMILIES[1])]) {
            let at = h.words.iter().find(|(s, _)| s == family).unwrap().1.center();
            h.frame(vec![Event::PointerMoved(at)]);
            for step in 0..24 {
                let press = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                h.frame(if step < 2 { vec![press(step == 0)] } else { Vec::new() });
                let now = still(&h);
                // An open tab has bold words, so only its place across may differ.
                for (a, b) in before.iter().zip(&now) {
                    assert!((a.1 - b.1).abs() < 0.1 && (a.2 - b.2).abs() < 0.1, "{keep} {family} {step}: {a:?} {b:?}");
                }
            }
            assert_eq!(h.app.flow.family, i);
        }
        h.tap("@home");
    }
}
#[test]
fn long_lists_turn_pages_and_dialogs_close() {
    let mut h = Hand::new();
    let p = h.app.options(Goal::Full).remove(0);
    let have = h.app.options(Goal::Full).len();
    for i in have..12 {
        let mut p = p.clone();
        let name = format!("extra-{i}.zip");
        h.app.remote.as_mut().unwrap().insert(name.clone(), "v2".into());
        p["file"] = name.into();
        h.app.items.push(p);
    }
    h.tap("@full");
    let shown = |h: &Hand| h.words.iter().filter(|(s, _)| s.contains("GiB")).count();
    assert_eq!(shown(&h), 5);
    h.tap("@page_back");
    assert_eq!(h.app.catalog_page, 0);
    h.tap("@page_more");
    h.tap("@page_more");
    assert_eq!((h.app.catalog_page, shown(&h)), (2, 2));
    h.tap("@page_more");
    assert_eq!(h.app.catalog_page, 2);
    h.tap("@home");
    h.tap("@full");
    assert_eq!(h.app.catalog_page, 0);

    for (open, dialog) in [("@settings", Dialog::Settings), ("@log", Dialog::Log)] {
        h.tap(open);
        assert!(h.app.flow.dialog == Some(dialog), "{open}");
        h.tap("@close");
        assert!(h.app.flow.dialog.is_none(), "{open}");
    }
    h.tap("@home");
    h.tap("@backup");
    h.tap("@next_place");
    h.tap("@space_ask");
    assert!(h.app.flow.dialog == Some(Dialog::Space) && h.sees("@space_real"));
    h.tap("@close");
    assert!(h.app.flow.dialog.is_none());
    h.on(Step::File);
}

/// The log as a person gets it: opened on the screen and copied with its button.
fn copied_log(h: &mut Hand) -> String {
    h.app.flow.dialog = Some(Dialog::Log);
    h.app.flow.copied = false;
    h.rest();
    h.tap("@log_copy");
    std::mem::take(&mut h.copied)
}
#[test]
fn the_log_on_the_screen_holds_every_line_of_the_9008_tools() {
    type Work = fn(&Tx, &prewrite::Control, &Path) -> Result<()>;
    let cases: [(&str, Work, &[&str]); 5] = [
        (
            "success",
            |tx, ctl, _| transfer_watch::sahara(ps().arg("'one'; ''; 'two'"), tx, ctl),
            &["tool=powershell start port=none", "[powershell] one", "[powershell] ", "[powershell] two", "tool=powershell exit=0 "],
        ),
        (
            "failure",
            |tx, ctl, _| transfer_watch::sahara(ps().arg("'before'; 'ERROR: HA1ABC2D'; exit 1"), tx, ctl),
            &["[powershell] before", "[powershell] ERROR: [id]", "tool=powershell exit=1 "],
        ),
        (
            "write",
            // The caller does not show what this one says, as in slot_mark.
            |_, _, dir| {
                let mut c = ps();
                c.arg("'12:00:00: INFO: {percent files transferred 50.00%}'; '12:00:01: ERROR: gone'; exit 2");
                transfer_watch::write(&mut c, &dir.join("a.log"), &mpsc::channel().0)
            },
            &["[powershell] 12:00:00: INFO: {percent files transferred 50.00%}", "[powershell] 12:00:01: ERROR: gone", "tool=powershell exit=2 "],
        ),
        (
            "cancel",
            |tx, ctl, dir| {
                let (other, mark) = (ctl.clone(), dir.join("mark"));
                let mut c = ps();
                c.arg(format!("'waiting'; New-Item '{}'; Start-Sleep 30", mark.display()));
                let stop = thread::spawn(move || {
                    while !mark.exists() {
                        thread::sleep(Duration::from_millis(50));
                    }
                    other.cancel(prewrite::Phase::Loader)
                });
                let result = transfer_watch::sahara(&mut c, tx, ctl);
                assert!(stop.join().unwrap());
                result
            },
            &["[powershell] waiting", "tool=powershell stopped_by_flash "],
        ),
        (
            "not started",
            |tx, ctl, _| {
                let mut c = cmd(r"C:\no such folder\QSaharaServer.exe");
                transfer_watch::sahara(c.args(["-p", r"\\.\COM8"]), tx, ctl)
            },
            &[r"tool=QSaharaServer start port=COM8 args=-p \\.\COM8", "tool=QSaharaServer not_started io=NotFound win32=Some("],
        ),
    ];
    for (name, work, wanted) in cases {
        let mut h = Hand::new();
        let dir = tempfile::tempdir().unwrap();
        let mut good = false;
        // Not even a folder for the log file is needed.
        let said = diagnostics::shown(|tx| {
            note(tx, 0.05, "Loader");
            good = work(tx, &Default::default(), dir.path()).is_ok();
            note(tx, if good { 1. } else { -1. }, "The end");
        });
        assert_eq!(good, name == "success", "{name}");
        said.into_iter().for_each(|(n, s)| h.app.told(n, s));
        // A line of a tool is no news about the job.
        assert_eq!(h.app.status, "The end");
        assert_eq!(h.app.progress, if good { 1. } else { -1. });
        assert_eq!(h.app.flow.heard, ["Loader", "The end"]);
        let text = copied_log(&mut h);
        let mut from = text.lines().skip_while(|l| !l.ends_with("Loader"));
        for want in wanted {
            let want = format!("]  9008 LOG  \u{b7}  {want}");
            let plain = want.ends_with("[powershell] ");
            let hit = |l: &str| if plain { l.ends_with(&want) } else { l.contains(&want) };
            assert!(from.any(hit), "{name}: {want}: {text}");
        }
        assert!(from.any(|l| l.contains("The end")), "{name}: the result comes after the tools: {text}");
        assert!(h.words.iter().any(|(s, _)| s.contains(wanted[wanted.len() - 1])), "{name}: not on the screen");
    }
}
#[test]
fn a_very_long_log_is_whole_and_quick() {
    let mut h = Hand::new();
    for n in 0..20_000 {
        h.app.told(RAW, format!("[fh_loader] line {n} {}", "word ".repeat(n % 40)));
        if n % 100 == 0 {
            h.app.told(0.5, format!("Step {n}"));
        }
    }
    let start = std::time::Instant::now();
    h.app.flow.dialog = Some(Dialog::Log);
    h.frame(Vec::new());
    let first = start.elapsed();
    let text = copied_log(&mut h) + "\r\n";
    let mut at = 0;
    for n in 0..20_000 {
        let want = format!("]  9008 LOG  \u{b7}  [fh_loader] line {n} {}\r\n", "word ".repeat(n % 40));
        at += text[at..].find(&want).unwrap_or_else(|| panic!("line {n} is gone")) + want.len();
    }
    assert_eq!(text.matches("  INFO  ").count(), 200);
    assert!(h.words.iter().any(|(s, _)| s.contains("line 19999 ")));
    let start = std::time::Instant::now();
    (0..150).for_each(|_| h.frame(Vec::new()));
    let each = start.elapsed() / 150;
    println!("first frame {first:?}, then {each:?} each");
    assert!(h.app.history.lines.iter().all(|l| l.tall.get().is_some()));
    assert!(first < Duration::from_millis(500) && each < Duration::from_millis(100), "{first:?} {each:?}");
    // All of it can be reached: the oldest line is at the end.
    let middle = h.words.iter().find(|(s, _)| s.contains("line 19999 ")).unwrap().1.center();
    h.frame(vec![Event::PointerMoved(middle)]);
    for _ in 0..60 {
        h.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -100_000.),
            modifiers: Default::default(),
        }]);
    }
    h.rest();
    assert!(h.words.iter().any(|(s, _)| s.contains("] line 0 ")), "{:?}", h.words);
}

#[test]
fn failed_refresh_keeps_packages_and_success_clears_the_warning() {
    let mut h = Hand::new();
    let old = (h.app.items.clone(), h.app.remote.clone());
    assert!(!old.0.is_empty());
    let failed = |kind| releases::Refresh {
        feed: None,
        diagnostics: releases::Diagnostics {
            used_contents: true,
            error: Some(kind),
            lines: vec!["host=raw.githubusercontent.com curl=35 schannel=0x80092012".into()],
        },
    };
    let before = std::time::Instant::now();
    h.app.finish_refresh(failed(releases::ListError::Certificate));
    assert!(h.app.refresh_due >= before + std::time::Duration::from_secs(300));
    assert_eq!((&h.app.items, &h.app.remote), (&old.0, &old.1));
    assert!(h.app.history.copy(&str::to_owned).contains("0x80092012"));
    h.app.items.clear();
    h.app.remote = None;
    h.tap("@full");
    for (kind, key) in [
        (releases::ListError::Certificate, "@list_cert"),
        (releases::ListError::Proxy, "@list_proxy"),
        (releases::ListError::Network, "@list_net"),
        (releases::ListError::Other, "@list_error"),
    ] {
        h.app.finish_refresh(failed(kind));
        h.rest();
        assert!(h.sees(key) && !h.sees("@list_none"), "{key}");
    }
    h.app.finish_refresh(releases::Refresh {
        feed: Some(Default::default()),
        diagnostics: Default::default(),
    });
    h.rest();
    assert!(h.sees("@list_none") && !h.sees("@list_error"));
}
