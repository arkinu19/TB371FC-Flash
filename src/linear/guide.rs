//! Finding the tablet, and the picture guide for one that does not start.
use super::{
    flow::*,
    kit::*,
    steps::*,
    words::{f, w},
    *,
};
use std::time::Instant;

/// How long the guide counts down before it asks to try again. It keeps looking.
const WAIT: f32 = 90.;
const PICTURE: egui::Vec2 = egui::Vec2::new(312., 424.);
const METAL: Color32 = Color32::from_rgb(0x5B, 0x60, 0x70);
const CABLE: Color32 = Color32::from_rgb(0x9A, 0xA0, 0xB0);
const GLASS: Color32 = Color32::from_rgb(0x0C, 0x0D, 0x10);

/// What the drawn tablet shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pose {
    /// Connected and running.
    On,
    /// Hold the power button.
    Power,
    /// Hold volume up and plug the cable in.
    Plug,
    /// Found on 9008, the screen stays black.
    Found,
}

impl App {
    /// Only a tablet that is switched on can be used for this job.
    fn android_only(&self) -> bool {
        self.flow.goal == Some(Goal::Boot)
            || self
                .flow
                .chosen
                .as_ref()
                .is_some_and(|p| kind(p) == "stock_kernel")
    }
    /// A 9008 port the person has not confirmed yet.
    fn new_port(&self) -> Option<String> {
        match self.tablet() {
            Tablet::Edl(port) if !self.android_only() && self.flow.port.as_ref() != Some(&port) => {
                Some(port)
            }
            _ => None,
        }
    }
    /// An install does not ask about the port: its checks already have the person
    /// tick that only one TB371FC is connected. Backup and restore still ask.
    fn asks_port(&self) -> bool {
        self.flow.goal == Some(Goal::Backup)
    }
    pub(super) fn link_tablet(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        if !self.asks_port() && self.driver_ready() && self.worker.is_none() {
            if let Some(port) = self.new_port() {
                self.flow.port = Some(port);
            }
        }
        if self.passed(Step::Link) {
            self.flow.guide = None;
            self.linked_tablet(ui, tr, lang);
        } else if self.flow.guide.is_some() || self.new_port().is_some() {
            self.picture_guide(ui, lang);
        } else {
            self.no_tablet(ui, tr, lang);
        }
    }

    fn linked_tablet(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        let boot = self.flow.goal == Some(Goal::Boot);
        let tablet = self.tablet();
        if boot && tablet == Tablet::Ready {
            // The bootloader answers only in Fastboot, so restart there first.
            let idle = self.worker.is_none();
            let left = [btn(w(lang, "@prev"), Look::Small, idle)];
            match footer(ui, &left, &[btn(w(lang, "@to_fastboot"), Look::Main, idle)]) {
                Some(0) => {
                    if let Some(step) = self.neighbour(false) {
                        self.go(step);
                    }
                    return;
                }
                Some(_) => self.launch(3),
                None => {}
            }
        } else {
            self.steps_footer(ui, lang);
            if self.flow.step != Step::Link {
                return;
            }
        }
        body(ui, "link", |ui| {
            let port = match &tablet {
                Tablet::Edl(port) => Some(port.clone()),
                _ => None,
            };
            match &port {
                Some(port) => title(ui, w(lang, "@l_edl"), &f(lang, "@l_edl_sub", &[port])),
                None => title(ui, w(lang, "@l_found"), w(lang, "@l_found_sub")),
            }
            let pose = if port.is_some() { Pose::Found } else { Pose::On };
            beside(ui, pose, lang, |ui| {
                boxed(ui, |ui| {
                    if let Some(link) = self.usb {
                        pair(ui, w(lang, "@u_speed"), link.label());
                    }
                    match &port {
                        Some(port) => {
                            pair(ui, w(lang, "@i_way"), w(lang, "@i_manual"));
                            pair(ui, w(lang, "@i_port"), port);
                            pair(ui, w(lang, "@i_version"), w(lang, "@i_unreadable"));
                        }
                        None if tablet == Tablet::Fastboot => {
                            pair(ui, w(lang, "@i_way"), "Fastboot");
                            pair(ui, w(lang, "@i_version"), w(lang, "@i_unreadable"));
                        }
                        None => {
                            pair(ui, w(lang, "@i_model"), w(lang, "@i_one"));
                            pair(ui, w(lang, "@i_debug"), w(lang, "@i_allowed"));
                            if !boot {
                                pair(ui, w(lang, "@i_driver"), w(lang, "@i_ready"));
                            }
                        }
                    }
                });
                if self.usb.is_some_and(|link| link.slower) {
                    notice(ui, Tone::Warn, w(lang, "@u_slow"), w(lang, "@u_slow_sub"));
                }
                if port.is_some() {
                    notice(ui, Tone::Warn, "", w(lang, "@l_edl_note"));
                } else if tablet == Tablet::Ready {
                    let key = if boot { "@l_boot_note" } else { "@l_start_note" };
                    notice(ui, Tone::Info, "", w(lang, key));
                }
                self.last_problem(ui, tr);
                if tablet == Tablet::Ready
                    && !self.android_only()
                    && act(ui, w(lang, "@l_guide_link"), Look::Plain, true)
                {
                    self.open_guide();
                }
            });
        });
    }
    /// Why the last restart into Fastboot or driver setup did not work.
    fn last_problem(&self, ui: &mut Ui, tr: &Translate<'_>) {
        if let Some(end) = &self.flow.end {
            if matches!(end.job, Job::Task(3)) && end.end == End::Failed {
                notice(ui, Tone::Bad, "", &tr(&end.message));
            }
        }
    }
    fn open_guide(&mut self) {
        self.flow.guide = Some((0, Instant::now()));
        self.flow.port = None;
    }

    fn no_tablet(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        self.steps_footer(ui, lang);
        if self.flow.step != Step::Link {
            return;
        }
        body(ui, "find", |ui| {
            title(ui, w(lang, "@l_none"), w(lang, "@l_none_sub"));
            let tablet = self.tablet();
            let boot = self.flow.goal == Some(Goal::Boot);
            if !boot && !self.driver_ready() && self.driver.is_some() {
                notice(ui, Tone::Warn, w(lang, "@l_driver"), w(lang, "@l_driver_sub"));
                if act(ui, w(lang, "@install"), Look::Alarm, self.worker.is_none()) {
                    self.launch(6);
                }
                let state = self.driver.filter(|d| *d != edl::Driver::Missing);
                if let Some(message) = state.map(|d| d.message()) {
                    text(ui, tr(message), 13., SOFT, false);
                }
                ui.add_space(6.);
            }
            let now = |on: bool| if on { Mark::Now } else { Mark::Todo };
            let approve = tablet == Tablet::Approve;
            let many = tablet == Tablet::Many;
            boxed(ui, |ui| {
                for (i, on, head, sub) in [
                    (1, tablet == Tablet::Other, "@l_1", "@l_1_sub"),
                    (2, approve, "@l_2", "@l_2_sub"),
                    (3, many, "@l_3", "@l_3_sub"),
                ] {
                    instruction(ui, i, now(on), w(lang, head), w(lang, sub));
                }
            });
            self.last_problem(ui, tr);
            if self.android_only() {
                let key = if boot { "@l_boot_only" } else { "@l_android_only" };
                notice(ui, Tone::Warn, "", w(lang, key));
            } else if self.driver_ready() {
                notice(ui, Tone::Info, w(lang, "@l_dead"), w(lang, "@l_dead_sub"));
            }
            ui.horizontal_wrapped(|ui| {
                if !self.android_only() && act(ui, w(lang, "@l_guide"), Look::Hot, true) {
                    self.open_guide();
                }
                if act(ui, w(lang, "@l_rescan"), Look::Small, !self.manual_scan) {
                    self.rescan();
                }
            });
        });
    }

    fn picture_guide(&mut self, ui: &mut Ui, lang: usize) {
        let found = self.new_port();
        let asks = self.asks_port();
        let (at, since) = self.flow.guide.unwrap_or((1, Instant::now()));
        let cancel = btn(w(lang, "@g_cancel"), Look::Small, true);
        if footer(ui, &[cancel], &[]).is_some() {
            self.flow.guide = None;
            if found.is_some() {
                // The port stays unconfirmed, so nothing can start with it.
                if let Some(step) = self.neighbour(false) {
                    self.go(step);
                }
                return;
            }
        }
        body(ui, "guide", |ui| {
            title(ui, w(lang, "@g_title"), w(lang, "@g_sub"));
            let pose = match (&found, at) {
                (Some(_), _) => Pose::Found,
                (_, 0) => Pose::Power,
                _ => Pose::Plug,
            };
            let now = if found.is_some() { 2 } else { at.min(1) };
            beside(ui, pose, lang, |ui| {
                for (i, (head, sub)) in [
                    ("@g_1", "@g_1_sub"),
                    ("@g_2", "@g_2_sub"),
                    ("@g_3", if asks { "@g_3_sub" } else { "@g_3_auto" }),
                ]
                .into_iter()
                .enumerate()
                {
                    let mark = match i.cmp(&now) {
                        std::cmp::Ordering::Less => Mark::Done,
                        std::cmp::Ordering::Equal => Mark::Now,
                        _ => Mark::Todo,
                    };
                    instruction(ui, i + 1, mark, w(lang, head), w(lang, sub));
                }
                ui.add_space(4.);
                if let Some(port) = &found {
                    let head = f(lang, "@g_found", &[port]);
                    if asks {
                        notice(ui, Tone::Good, &head, w(lang, "@g_ask"));
                    } else {
                        notice(ui, Tone::Good, "", &head);
                    }
                    if !self.driver_ready() {
                        notice(ui, Tone::Warn, "", w(lang, "@l_driver"));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !asks {
                            return;
                        }
                        if act(ui, w(lang, "@g_yes"), Look::Main, self.driver_ready()) {
                            self.flow.port = Some(port.clone());
                            self.flow.guide = None;
                        }
                        if act(ui, w(lang, "@g_no"), Look::Small, true) {
                            self.flow.guide = Some((1, Instant::now()));
                            self.rescan();
                        }
                    });
                } else if at == 0 {
                    if act(ui, w(lang, "@g_off"), Look::Hot, true) {
                        self.flow.guide = Some((1, Instant::now()));
                    }
                } else {
                    let left = (WAIT - since.elapsed().as_secs_f32()).max(0.);
                    let (head, sub) = if left > 0. {
                        let count = (left.ceil() as u64).to_string();
                        ("@g_wait", f(lang, "@g_left", &[&count]))
                    } else {
                        ("@g_late", w(lang, "@g_late_sub").to_owned())
                    };
                    boxed(ui, |ui| {
                        text(ui, w(lang, head), 15., TEXT, true);
                        text(ui, sub, 14., SOFT, false);
                        ui.add_space(4.);
                        bar(ui, left / WAIT, 8.);
                        ui.add_space(4.);
                    });
                }
                ui.add_space(4.);
                // Without the driver nothing can be confirmed yet.
                if found.is_none() || self.driver_ready() {
                    notice(ui, Tone::Warn, "", w(lang, "@g_model"));
                    text(ui, w(lang, "@g_safe"), 14., SOFT, false);
                }
            });
        });
    }
}

/// The drawn tablet on the left, words on the right. Both fit a low window.
fn beside(ui: &mut Ui, pose: Pose, lang: usize, add: impl FnOnce(&mut Ui)) {
    let room = ui.ctx().screen_rect().height() - 250.;
    let scale = (room / PICTURE.y).clamp(0.56, 1.);
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.;
        // Labels keep a readable size, so the column stays wide enough for them.
        let column = PICTURE.x * scale + (1. - scale) * 90.;
        let size = vec2(column, PICTURE.y * scale);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        draw(ui, r.min, scale, r.width(), pose, lang);
        ui.vertical(|ui| {
            ui.set_width((width - column - 24.).max(200.));
            add(ui);
        });
    });
}

/// Fixed drawing of 312 x 424 units, scaled as a whole.
fn draw(ui: &Ui, origin: egui::Pos2, s: f32, width: f32, pose: Pose, lang: usize) {
    let p = ui.painter();
    let part = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + vec2(x, y) * s, vec2(w, h) * s)
    };
    let lit = |on: bool, plain: Color32| if on { HOT } else { plain };
    let plug = pose == Pose::Plug;
    let power = pose == Pose::Power;
    // Seen from the front with the USB port down: power sits on the top edge
    // near the right corner, both volume buttons high on the right edge.
    let up = part(212., 34., 9., 24.);
    let main = part(166., 1., 26., 10.);
    p.rect_filled(up, 3., lit(plug, METAL));
    p.rect_filled(part(212., 64., 9., 24.), 3., METAL);
    p.rect_filled(main, 3., lit(power, METAL));
    // The cable hangs a little lower while it is unplugged.
    let drop = if plug || power { 26. } else { 0. };
    let head = part(101., 338. + drop, 22., 24.);
    p.rect_filled(head, 3., lit(plug, CABLE));
    p.rect_filled(part(109., 362. + drop, 6., 62. - drop), 0., lit(plug, CABLE));
    let glass = part(10., 8., 204., 328.);
    p.rect(
        glass,
        18. * s,
        GLASS,
        Stroke::new(3_f32, METAL),
        StrokeKind::Middle,
    );
    let center = |key: &'static str, y: f32, size: f32, ink: Color32, bold: bool| {
        let shape = galley(ui, w(lang, key), size, ink, bold, glass.width() - 28.);
        let at = pos2(glass.center().x - shape.size().x / 2., glass.top() + y);
        p.galley(at, shape, ink);
    };
    match pose {
        Pose::On => {
            let r = Rect::from_center_size(glass.center() - vec2(0., 24.), vec2(44., 44.));
            paint(p, r, Icon::Tablet, ACCENT, 1.8);
            center("@g_here", glass.height() / 2. + 12., 15., TEXT, true);
        }
        Pose::Found => center("@g_black", glass.height() / 2. - 12., 14., SOFT, false),
        _ => center("@g_dark", glass.height() / 2. - 12., 14., SOFT, false),
    }
    if !(plug || power) {
        return;
    }
    // Names next to the buttons. The one to press now also says how.
    let label = |at: egui::Pos2, name: &'static str, how: Option<&'static str>| {
        let room = origin.x + width - at.x;
        let ink = if how.is_some() { HOT } else { SOFT };
        let shape = galley(ui, w(lang, name), 14., ink, how.is_some(), room);
        let below = at + vec2(0., shape.size().y + 2.);
        p.galley(at, shape, ink);
        if let Some(how) = how {
            p.galley(below, galley(ui, w(lang, how), 13., HOT, false, room), HOT);
        }
    };
    let beside = |r: Rect| pos2(r.right() + 8., r.top() - 6.);
    if plug {
        label(beside(up), "@g_vol", Some("@g_keep"));
        label(pos2(head.right() + 10., head.top()), "@g_cable", Some("@g_now"));
    } else {
        // Clear of the corner, level with the button on the top edge.
        let at = pos2(up.right() + 8., origin.y);
        label(at, "@g_power", Some("@g_long"));
    }
}
