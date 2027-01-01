//! The step list and the five steps. One question or action per screen.
use super::{
    flow::*,
    kit::*,
    words::{f, w},
    *,
};

/// Packages on one page of a list.
const PAGE: usize = 5;
/// Kernels stand in two columns.
const KERNELS: usize = 8;

pub(super) struct Btn {
    pub label: String,
    pub look: Look,
    pub enabled: bool,
}
pub(super) fn btn(label: impl Into<String>, look: Look, enabled: bool) -> Btn {
    Btn {
        label: label.into(),
        look,
        enabled,
    }
}
/// Fixed row of buttons at the bottom. Returns the index over left then right.
pub(super) fn footer(ui: &mut Ui, left: &[Btn], right: &[Btn]) -> Option<usize> {
    let mut hit = None;
    egui::TopBottomPanel::bottom("actions")
        .show_separator_line(false)
        .frame(egui::Frame::new().inner_margin(Margin {
            top: 10,
            bottom: 3,
            left: 3,
            right: 3,
        }))
        .show_inside(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.set_min_height(48.);
                for (i, b) in right.iter().enumerate().rev() {
                    if act(ui, &b.label, b.look, b.enabled) {
                        hit = Some(left.len() + i);
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    for (i, b) in left.iter().enumerate() {
                        if act(ui, &b.label, b.look, b.enabled) {
                            hit = Some(i);
                        }
                    }
                });
            });
        });
    hit
}
/// The middle of a step. It grows into the room between the title bar and the buttons.
pub(super) fn body<R>(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().inner_margin(Margin {
            left: 3,
            right: 0,
            top: 0,
            bottom: 0,
        }))
        .show_inside(ui, |ui| {
            fill_page(ui, id, |ui| {
                ui.set_width(ui.available_width() - 6.);
                add(ui)
            })
        })
        .inner
}
pub(super) fn goal_words(goal: Goal) -> (&'static str, &'static str) {
    match goal {
        Goal::Full => ("@full", "@full_sub"),
        Goal::Update => ("@update", "@update_sub"),
        Goal::Kernel => ("@kernel", "@kernel_sub"),
        Goal::Stock => ("@stock", "@stock_sub"),
        Goal::Boot => ("@boot", "@boot_sub"),
        Goal::Force => ("@force", "@force_sub"),
        Goal::Backup => ("@backup", "@backup_sub"),
    }
}

impl App {
    fn step_name(&self, step: Step) -> &'static str {
        let backup = self.flow.goal == Some(Goal::Backup);
        match step {
            Step::Pick => "@s_pick",
            Step::File if backup && !self.flow.restore => "@s_place",
            Step::File if backup => "@s_inspect",
            Step::File if self.flow.goal == Some(Goal::Stock) => "@s_check_file",
            Step::File if self.flow.goal == Some(Goal::Boot) => "@s_token",
            Step::File => "@s_file",
            Step::Link => "@s_link",
            Step::Check if backup => "@s_check_bk",
            Step::Check => "@s_check",
            Step::Run if backup && !self.flow.restore => "@s_save",
            Step::Run if backup => "@s_restore",
            Step::Run if self.flow.goal == Some(Goal::Boot) => "@s_boot",
            Step::Run => "@s_run",
        }
    }
    fn step_value(&self, step: Step, mark: Mark, lang: usize) -> String {
        let flow = &self.flow;
        if step == Step::Run {
            return match flow.end.as_ref().map(|e| e.end) {
                Some(End::Done) if flow.step == Step::Run => w(lang, "@v_done"),
                Some(_) if flow.step == Step::Run => w(lang, "@v_stopped"),
                _ if mark == Mark::Now => w(lang, "@v_running"),
                _ => "",
            }
            .to_owned();
        }
        if mark == Mark::Todo {
            return String::new();
        }
        match step {
            Step::Pick => match flow.goal {
                Some(Goal::Boot) => {
                    let key = if self.relock() { "@relock" } else { "@unlock" };
                    w(lang, key).to_owned()
                }
                Some(Goal::Backup) => {
                    let key = if flow.restore { "@bk_restore" } else { "@bk_save" };
                    w(lang, key).to_owned()
                }
                _ => match &flow.chosen {
                    Some(p) => presentation::title(p, lang),
                    None => w(lang, "@v_picking").to_owned(),
                },
            },
            _ if mark == Mark::Now => String::new(),
            Step::File if flow.goal == Some(Goal::Backup) && !flow.restore => {
                w(lang, "@v_place").to_owned()
            }
            Step::File => w(lang, "@v_file").to_owned(),
            Step::Link => match self.tablet() {
                Tablet::Edl(port) => format!("9008 \u{b7} {port}"),
                Tablet::Fastboot => "Fastboot".to_owned(),
                _ => "TB371FC".to_owned(),
            },
            _ => w(lang, "@v_checked").to_owned(),
        }
    }
    pub(super) fn rail(&mut self, ui: &mut Ui, lang: usize, narrow: bool) {
        let idle = self.worker.is_none();
        let steps = self.flow.steps(self.relock());
        let at = steps.iter().position(|s| *s == self.flow.step).unwrap_or(0);
        let done = self.flow.end.as_ref().is_some_and(|e| e.end == End::Done);
        let mark = |i: usize| {
            if i < at || (i == at && self.flow.step == Step::Run && done) {
                Mark::Done
            } else if i == at && self.flow.step == Step::Run && self.flow.end.is_some() {
                Mark::Bad
            } else if i == at {
                Mark::Now
            } else {
                Mark::Todo
            }
        };
        let open = |i: usize| idle && i < at && self.flow.step != Step::Run;
        let mut go = None;
        let mut home = false;
        if narrow {
            ui.horizontal(|ui| {
                home = act_with(ui, Some(Icon::Left), w(lang, "@home"), Look::Small, idle);
                let each = ui.available_width() / steps.len() as f32 - 10.;
                for (i, step) in steps.iter().enumerate() {
                    let size = vec2(each, 44.);
                    let sense = if open(i) { Sense::click() } else { Sense::hover() };
                    let (r, response) = ui.allocate_exact_size(size, sense);
                    if open(i) && response.hovered() {
                        ui.painter().rect_filled(r, 6., ACTIVE);
                    }
                    dot(ui, pos2(r.left() + 14., r.center().y), i + 1, mark(i), 12.);
                    if i == at || each > 110. {
                        let ink = if mark(i) == Mark::Todo { SOFT } else { TEXT };
                        let name = w(lang, self.step_name(*step));
                        let shape = galley(ui, name, 13., ink, i == at, each - 34.);
                        let y = r.center().y - shape.size().y / 2.;
                        ui.painter().galley(pos2(r.left() + 32., y), shape, ink);
                    }
                    if response.clicked() {
                        go = Some(*step);
                    }
                }
            });
        } else {
            home = act_with(ui, Some(Icon::Left), w(lang, "@home"), Look::Small, idle);
            ui.add_space(8.);
            egui::TopBottomPanel::bottom("rail-note")
                .show_separator_line(false)
                .frame(egui::Frame::new())
                .show_inside(ui, |ui| {
                    let key = if idle { "@rail_back" } else { "@rail_busy" };
                    text(ui, w(lang, key), 13., SOFT, false);
                });
            let out = egui::ScrollArea::vertical()
                .id_salt("rail")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (i, step) in steps.iter().enumerate() {
                        let mark = mark(i);
                        let width = ui.available_width() - 4.;
                        let ink = if mark == Mark::Todo { SOFT } else { TEXT };
                        let name = w(lang, self.step_name(*step));
                        let head = galley(ui, name, 15., ink, mark != Mark::Todo, width - 50.);
                        let value = self.step_value(*step, mark, lang);
                        let sub = galley(ui, &value, 13., SOFT, false, width - 50.);
                        let words = head.size().y + if value.is_empty() { 0. } else { sub.size().y + 2. };
                        let size = vec2(width, (words + 22.).max(66.));
                        let sense = if open(i) { Sense::click() } else { Sense::hover() };
                        let (r, response) = ui.allocate_exact_size(size, sense);
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, open(i), name)
                        });
                        if open(i) && response.hovered() {
                            ui.painter().rect_filled(r, 8., ACTIVE);
                        }
                        let center = pos2(r.left() + 20., r.top() + 27.);
                        if i + 1 < steps.len() {
                            ui.painter().line_segment(
                                [center + vec2(0., 20.), pos2(center.x, r.bottom() + 8.)],
                                Stroke::new(2_f32, EDGE),
                            );
                        }
                        dot(ui, center, i + 1, mark, 16.);
                        let top = (r.top() + 27. - words / 2.).max(r.top() + 6.);
                        let below = top + head.size().y + 2.;
                        ui.painter().galley(pos2(r.left() + 48., top), head, ink);
                        ui.painter().galley(pos2(r.left() + 48., below), sub, SOFT);
                        if response.has_focus() {
                            ui.painter().rect_stroke(
                                r,
                                8.,
                                Stroke::new(3_f32, HOT),
                                StrokeKind::Inside,
                            );
                        }
                        if response.clicked() {
                            go = Some(*step);
                        }
                    }
                });
            fits(out.content_size.y, out.inner_rect.height());
        }
        if home {
            self.home_screen();
        } else if let Some(step) = go {
            self.go(step);
        }
    }

    pub(super) fn step(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        match (self.flow.step, self.flow.goal) {
            (Step::Pick, Some(Goal::Boot)) => self.pick_boot(ui, tr, lang),
            (Step::Pick, Some(Goal::Backup)) => self.pick_backup(ui, lang),
            (Step::Pick, _) => self.pick_package(ui, lang),
            (Step::File, Some(Goal::Boot)) => self.token_file(ui, lang),
            (Step::File, Some(Goal::Backup)) => self.backup_place(ui, tr, lang),
            (Step::File, _) => self.package_file(ui, tr, lang),
            (Step::Link, _) => self.link_tablet(ui, tr, lang),
            (Step::Check, _) => self.confirmations(ui, tr, lang),
            (Step::Run, _) => self.run(ui, tr, lang),
        }
    }
    pub(super) fn next_key(&self) -> &'static str {
        match (self.neighbour(true), self.flow.goal) {
            (Some(Step::File), Some(Goal::Backup)) if !self.flow.restore => "@next_place",
            (Some(Step::File), Some(Goal::Backup)) => "@next_inspect",
            (Some(Step::File), Some(Goal::Stock)) => "@next_check_file",
            (Some(Step::File), Some(Goal::Boot)) => "@next_token",
            (Some(Step::File), _) => "@next_file",
            (Some(Step::Link), _) => "@next_link",
            (_, Some(Goal::Backup)) => "@next_check_bk",
            _ => "@next_check",
        }
    }
    /// Previous and next, the pair most steps end with.
    pub(super) fn steps_footer(&mut self, ui: &mut Ui, lang: usize) {
        let idle = self.worker.is_none();
        let next = btn(w(lang, self.next_key()), Look::Main, idle && self.passed(self.flow.step));
        match footer(ui, &[btn(w(lang, "@prev"), Look::Small, idle)], &[next]) {
            Some(0) => match self.neighbour(false) {
                Some(step) => self.go(step),
                None => self.home_screen(),
            },
            Some(_) => {
                if let Some(step) = self.neighbour(true) {
                    self.go(step);
                }
            }
            None => {}
        }
    }

    fn package_note(&self, p: &Value, lang: usize) -> String {
        let source = self.source(p);
        let about = match kind(p) {
            "edl_force49" => w(lang, "@o_force"),
            _ if package_category(p) == 0 => w(lang, "@o_full"),
            _ => w(lang, "@o_update"),
        };
        let state = match source {
            LOCAL | SPLIT => w(lang, "@o_here"),
            "GitHub" => "",
            _ => w(lang, "@o_missing"),
        };
        if state.is_empty() {
            about.to_owned()
        } else {
            format!("{about} \u{b7} {state}")
        }
    }
    /// NonRoot and KernelSU-Next apart, each version once, the newest first.
    fn pick_kernel(&mut self, ui: &mut Ui, lang: usize, options: Vec<Value>) {
        if let Some(i) = tabs(ui, &presentation::FAMILIES, self.flow.family) {
            self.flow.family = i;
            self.catalog_page = 0;
            // What is chosen is always on the open tab.
            if self.flow.chosen.take().is_some() {
                self.flow.base = None;
                self.clear_consent();
            }
            ui.ctx().request_repaint();
        }
        // Both kinds are laid out and the page keeps the height of the taller
        // one. Otherwise it would find its size again at every press.
        let (page, open) = (self.catalog_page, self.flow.family);
        let area = ui.available_rect_before_wrap();
        let mut tallest = 0_f32;
        for family in 0..presentation::FAMILIES.len() {
            self.catalog_page = 0;
            let hidden = egui::UiBuilder::new().max_rect(area).id_salt(("kind", family)).invisible();
            let mut hidden = ui.new_child(hidden);
            self.kernel_list(&mut hidden, lang, options.clone(), family);
            tallest = tallest.max(hidden.min_rect().height());
        }
        self.catalog_page = page;
        ui.scope(|ui| {
            ui.set_min_height(tallest);
            self.kernel_list(ui, lang, options, open);
        });
    }
    fn kernel_list(&mut self, ui: &mut Ui, lang: usize, options: Vec<Value>, open: usize) {
        text(ui, w(lang, ["@o_original", "@o_ksu"][open]), 15., SOFT, false);
        let options: Vec<_> = options
            .into_iter()
            .filter(|p| presentation::is_ksu(p) as usize == open)
            .collect();
        if options.is_empty() {
            notice(ui, Tone::Info, "", w(lang, "@list_none"));
            return;
        }
        let newest = options
            .iter()
            .filter_map(presentation::version)
            .max();
        let last = (options.len() - 1) / KERNELS;
        self.catalog_page = self.catalog_page.min(last);
        let skip = self.catalog_page * KERNELS;
        let shown: Vec<_> = options.into_iter().skip(skip).take(KERNELS).collect();
        let mut picked = None;
        for pair in shown.chunks(2) {
            ui.columns(2, |sides| {
                for (ui, p) in sides.iter_mut().zip(pair) {
                    let mut about = Vec::new();
                    if let Some(rom) = kernel_edl::recovery_rom(p) {
                        about.push(rom.to_owned());
                    }
                    if let Some(n) = kernel_edl::display_build(p) {
                        about.push(format!("#{n}"));
                    }
                    about.push(size(p["size"].as_u64().unwrap_or(0)));
                    match self.source(p) {
                        LOCAL | SPLIT => about.push(w(lang, "@o_here").into()),
                        "GitHub" => {}
                        _ => about.push(w(lang, "@o_missing").into()),
                    }
                    let new = newest.is_some() && presentation::version(p) == newest;
                    let right = if new { w(lang, "@o_newest") } else { "" };
                    let on = self.flow.chosen.as_ref() == Some(p);
                    let name = presentation::version_title(p, lang);
                    if option_row(ui, on, &name, &about.join(" \u{b7} "), right, true) {
                        picked = Some(p.clone());
                    }
                }
            });
        }
        if let Some(p) = picked {
            self.choose(p);
        }
        self.pager(ui, last, lang);
    }
    fn pager(&mut self, ui: &mut Ui, last: usize, lang: usize) {
        if last == 0 {
            return;
        }
        ui.horizontal(|ui| {
            let at = self.catalog_page;
            if act(ui, w(lang, "@page_back"), Look::Small, at > 0) {
                self.catalog_page -= 1;
            }
            text(ui, format!("{} / {}", at + 1, last + 1), 14., SOFT, false);
            if act(ui, w(lang, "@page_more"), Look::Small, at < last) {
                self.catalog_page += 1;
            }
        });
    }
    fn pick_package(&mut self, ui: &mut Ui, lang: usize) {
        let goal = self.flow.goal.unwrap();
        self.steps_footer(ui, lang);
        if self.flow.step != Step::Pick || self.flow.goal != Some(goal) {
            return;
        }
        body(ui, "pick", |ui| {
            let (head, sub) = goal_words(goal);
            let sub = if goal == Goal::Stock {
                w(lang, sub).to_owned()
            } else {
                f(lang, "@pick_one", &[w(lang, sub)])
            };
            title(ui, w(lang, head), &sub);
            if self.flow.changed {
                notice(ui, Tone::Warn, "", w(lang, "@list_changed"));
            }
            if matches!(goal, Goal::Full | Goal::Stock) {
                notice(ui, Tone::Warn, "", w(lang, "@warn_wipe"));
            }
            if goal == Goal::Force {
                notice(ui, Tone::Warn, w(lang, "@force_head"), w(lang, "@force_body"));
            }
            let options = self.options(goal);
            if options.is_empty() {
                let waiting = self.feed.is_some();
                let key = if waiting { "@list_wait" } else { "@list_none" };
                notice(ui, Tone::Info, "", w(lang, key));
                if act(ui, w(lang, "@reload"), Look::Small, !waiting) {
                    self.refresh_list();
                }
            }
            if goal == Goal::Kernel && !options.is_empty() {
                self.pick_kernel(ui, lang, options);
                return;
            }
            let rows: Vec<_> = options
                .iter()
                .map(|p| {
                    let name = presentation::title(p, lang);
                    let about = self.package_note(p, lang);
                    (name, about, size(p["size"].as_u64().unwrap_or(0)))
                })
                .collect();
            // A long list turns pages, it never scrolls.
            let (page, last) = if rows.len() <= PAGE + 1 {
                (rows.len(), 0)
            } else {
                (PAGE, (rows.len() - 1) / PAGE)
            };
            self.catalog_page = self.catalog_page.min(last);
            let rows = options.into_iter().zip(rows).skip(self.catalog_page * page).take(page);
            for (p, (name, about, bytes)) in rows {
                let on = self.flow.chosen.as_ref() == Some(&p);
                if option_row(ui, on, &name, &about, &bytes, true) {
                    self.choose(p);
                }
            }
            self.pager(ui, last, lang);
            if goal == Goal::Update {
                text(ui, w(lang, "@update_hint"), 14., SOFT, false);
            }
        });
    }
    fn pick_boot(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        self.steps_footer(ui, lang);
        body(ui, "boot", |ui| {
            title(ui, w(lang, "@boot"), &f(lang, "@pick_one", &[w(lang, "@boot_sub")]));
            let mut next = self.lock_choice;
            if option_row(ui, next == 5, w(lang, "@unlock"), w(lang, "@unlock_sub"), "", true) {
                next = 5;
            }
            if option_row(ui, next == 4, w(lang, "@relock"), w(lang, "@relock_sub"), "", true) {
                next = 4;
            }
            if next != self.lock_choice {
                self.lock_choice = next;
                self.sn = Default::default();
                self.link = None;
                self.clear_consent();
            }
            if next == 5 {
                notice(ui, Tone::Bad, "", sn::Message::Backup.label(lang));
                notice(ui, Tone::Info, "", sn::Message::Policy.label(lang));
            } else {
                // Kept word for word from 1.7, with its translations.
                notice(ui, Tone::Bad, "", &tr(manual_port::RELOCK));
                notice(ui, Tone::Info, "", w(lang, "@relock_after"));
            }
        });
    }
    fn token_file(&mut self, ui: &mut Ui, lang: usize) {
        self.steps_footer(ui, lang);
        body(ui, "token", |ui| {
            use sn::Message::*;
            title(ui, w(lang, "@token_title"), w(lang, "@token_sub"));
            boxed(ui, |ui| {
                instruction(ui, 1, Mark::Todo, w(lang, "@token_1"), Guide.label(lang));
                let link = RichText::new("Lenovo  /  www.zui.com/iunlock")
                    .font(font(15., false))
                    .color(ACCENT);
                ui.horizontal(|ui| {
                    ui.add_space(k(46.));
                    ui.hyperlink_to(link, sn::PORTAL);
                });
                ui.add_space(6.);
                instruction(ui, 2, Mark::Todo, w(lang, "@token_2"), Request.label(lang));
                ui.horizontal(|ui| {
                    ui.add_space(k(46.));
                    let label = if self.sn.status() == BadFile { Retry } else { Choose };
                    if act(ui, label.label(lang), Look::Hot, true) {
                        self.clear_consent();
                        self.sn.choose();
                        if self.sn.status() == BadFile {
                            self.history.push("Lenovo", BadFile.label(lang));
                        }
                    }
                });
                ui.add_space(6.);
            });
            let state = self.sn.status();
            let tone = match state {
                Ready => Tone::Good,
                BadFile => Tone::Bad,
                _ => Tone::Info,
            };
            let more = if state == Ready { Verify.label(lang) } else { "" };
            notice(ui, tone, state.label(lang), more);
        });
    }

    fn remote_problem(&self) -> Option<&'static str> {
        let source = self.chosen_source();
        (!usable(source)).then_some(if self.feed.is_some() {
            "@list_wait"
        } else {
            "@src_none"
        })
    }
    fn package_file(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        let Some(p) = self.flow.chosen.clone() else {
            self.flow.step = Step::Pick;
            return;
        };
        let view = self.download.view();
        let receiving = view
            .as_ref()
            .is_some_and(|v| v.stage == download::Stage::Receiving);
        let busy = self.flow.running == Some(Job::Task(0)) && self.worker.is_some();
        let done = !busy && self.passed(Step::File);
        let total = p["size"].as_u64().unwrap_or(0);
        let source = self.chosen_source();
        let local = matches!(source, LOCAL | SPLIT);
        // What went wrong, if the last try did not finish.
        let failed = match &self.flow.end {
            Some(e) if e.job == Job::Task(0) && e.end == End::Failed => Some(e.message.clone()),
            _ => None,
        };
        let broken = failed.as_ref().is_some_and(|m| {
            [
                "\u{c190}\u{c0c1}",
                "ZIP \u{d06c}\u{ae30}",
                "\u{b2e4}\u{c6b4}\u{b85c}\u{b4dc} \u{ac80}\u{c99d}",
            ]
            .iter()
            .any(|key| m.contains(key))
        });
        let full = failed.is_some()
            && !broken
            && crate::backup::free(Path::new(&self.dir)).is_some_and(|n| n < total);

        let mut right = Vec::new();
        if busy {
            let can = receiving || self.download.prewrite.active().is_some();
            right.push((0, btn(w(lang, "@pause"), Look::Small, can)));
        } else if full {
            right.push((1, btn(w(lang, "@change_folder"), Look::Hot, true)));
        } else if broken {
            right.push((2, btn(w(lang, "@again"), Look::Hot, usable(source))));
        } else if !done && self.remote_problem().is_none() {
            let key = if local { "@check_more" } else { "@resume" };
            if !local && self.unfinished().is_some_and(|found| found.item == p) {
                right.push((4, btn(w(lang, "@drop"), Look::Small, true)));
            }
            right.push((3, btn(w(lang, key), Look::Hot, true)));
        }
        right.push((9, btn(w(lang, self.next_key()), Look::Main, done)));
        let (codes, buttons): (Vec<_>, Vec<_>) = right.into_iter().unzip();
        let hit = footer(ui, &[btn(w(lang, "@prev"), Look::Small, !busy)], &buttons);
        match hit {
            Some(0) => return self.go(Step::Pick),
            Some(i) => match codes[i - 1] {
                0 => self.stop_worker(),
                1 => {
                    if let Some(dir) = crate::backup::pick_folder() {
                        let base = self.flow.base.clone();
                        self.set_folder(dir.display().to_string());
                        self.flow.base = base;
                        self.launch(0);
                    }
                }
                2 => {
                    set_aside(&p, Path::new(&self.dir), failed.as_deref().unwrap_or(""));
                    self.launch(0);
                }
                3 => self.launch(0),
                4 => {
                    self.flow.dropping = Some(p.clone());
                    self.flow.dialog = Some(Dialog::Drop);
                }
                _ => {
                    self.go(Step::Link);
                    return;
                }
            },
            None => {}
        }
        body(ui, "file", |ui| {
            let name = presentation::title(&p, lang);
            let problem = self.remote_problem();
            let head = if done {
                "@f_ready"
            } else if busy && (receiving || !local) {
                "@f_getting"
            } else if busy {
                "@f_checking"
            } else if full {
                "@f_space"
            } else if broken {
                "@f_broken"
            } else if problem.is_some() {
                "@f_missing"
            } else {
                "@f_paused"
            };
            if !busy && !done {
                let paused = head == "@f_paused" && failed.is_none();
                match (broken, paused) {
                    (true, _) => outcome(ui, Tone::Bad, Icon::Alert),
                    (_, true) => outcome(ui, Tone::Info, Icon::Down),
                    _ => outcome(ui, Tone::Warn, Icon::Alert),
                }
            }
            title(ui, w(lang, head), &name);
            let ratio = if done {
                1.
            } else {
                view.as_ref().map_or(self.progress.clamp(0., 1.), |v| v.ratio())
            };
            if busy || done {
                text(ui, format!("{:.0}%", (ratio * 100.).floor()), 56., TEXT, true);
                let line = match &view {
                    Some(v) if receiving => {
                        let mut line = f(
                            lang,
                            "@f_amount",
                            &[&size(v.received), &size(v.part.total)],
                        );
                        if let Some(left) = v.seconds() {
                            line = format!("{line} \u{b7} {}", left_words(lang, left));
                        }
                        line
                    }
                    _ if done => size(total),
                    _ => tr(&self.status),
                };
                text(ui, line, 15., SOFT, false);
                ui.add_space(2.);
                bar(ui, ratio, 12.);
                ui.add_space(8.);
            }
            if done {
                notice(ui, Tone::Good, "", w(lang, "@f_ready_note"));
            } else if busy && head == "@f_getting" {
                notice(ui, Tone::Info, "", w(lang, "@f_getting_note"));
            } else if busy {
                notice(ui, Tone::Info, "", w(lang, "@f_checking_note"));
            } else if full {
                notice(ui, Tone::Warn, "", w(lang, "@f_space_note"));
            } else if broken {
                notice(ui, Tone::Bad, "", w(lang, "@f_broken_note"));
            } else if let Some(key) = problem {
                notice(ui, Tone::Warn, "", w(lang, key));
                if act(ui, w(lang, "@reload"), Look::Small, self.feed.is_none()) {
                    self.refresh_list();
                    self.flow.auto = true;
                }
            } else if failed.is_some() {
                notice(ui, Tone::Warn, "", w(lang, "@f_net_note"));
            } else {
                notice(ui, Tone::Info, "", w(lang, "@f_paused_note"));
            }
            if let Some(message) = &failed {
                text(ui, tr(message), 13., SOFT, false);
            }
            if busy {
                self.live_log(ui, tr);
            }
        });
    }
    /// The log of the running work, in the rest of the page. The newest line is
    /// last and stays in view until someone scrolls up.
    pub(super) fn live_log(&self, ui: &mut Ui, tr: &Translate<'_>) {
        const SHOWN: usize = 100;
        let height = (rest(ui) - 24.).max(56.);
        egui::Frame::new()
            .fill(BG)
            .stroke(Stroke::new(1_f32, EDGE))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("live-log")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.;
                        ui.set_width(ui.available_width() - 6.);
                        let lines = &self.history.lines;
                        for line in lines.iter().skip(lines.len().saturating_sub(SHOWN)) {
                            text(ui, line.show(tr), 13., if line.bad() { ERROR } else { TEXT }, false);
                        }
                    });
            });
    }
    pub(super) fn stoppable(&self) -> bool {
        self.download
            .view()
            .is_some_and(|v| v.stage == download::Stage::Receiving)
            || self.download.prewrite.active().is_some()
    }
    pub(super) fn stop_worker(&mut self) {
        if self
            .download
            .view()
            .is_some_and(|v| v.stage == download::Stage::Receiving)
        {
            self.download.stop();
        } else if let Some(phase) = self.download.prewrite.active() {
            self.download.prewrite.cancel(phase);
        }
    }

    fn confirmations(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        let left = self.remaining();
        let goal = self.flow.goal.unwrap();
        let start = match goal {
            Goal::Backup if self.flow.restore => "@start_restore",
            Goal::Backup => "@start_save",
            Goal::Boot if self.relock() => "@start_lock",
            Goal::Boot => "@start_unlock",
            _ => "@start",
        };
        let label = if left > 0 {
            format!(
                "{} \u{b7} {}",
                w(lang, start),
                f(lang, "@left", &[&left.to_string()])
            )
        } else {
            w(lang, start).to_owned()
        };
        let ready = self.can_start();
        match footer(
            ui,
            &[btn(w(lang, "@prev"), Look::Small, self.worker.is_none())],
            &[btn(label, Look::Main, ready)],
        ) {
            Some(0) => return self.go(Step::Link),
            Some(_) => {
                match goal {
                    Goal::Backup => self.start_backup(if self.flow.restore {
                        Job::Restore
                    } else {
                        Job::Save
                    }),
                    Goal::Boot => self.launch(self.lock_choice),
                    _ => self.launch(1),
                }
                if self.flow.step == Step::Run {
                    return;
                }
            }
            None => {}
        }
        body(ui, "check", |ui| {
            let head = if self.flow.goal == Some(Goal::Backup) {
                "@c_title_bk"
            } else {
                "@c_title"
            };
            title(ui, w(lang, head), w(lang, "@c_sub"));
            boxed(ui, |ui| {
                let what = match (&self.flow.chosen, goal) {
                    (_, Goal::Boot) => {
                        w(lang, if self.relock() { "@relock" } else { "@unlock" }).to_owned()
                    }
                    (_, Goal::Backup) => self.flow.folder.clone(),
                    (Some(p), _) => presentation::title(p, lang),
                    _ => String::new(),
                };
                pair(ui, w(lang, goal_words(goal).0), &what);
            });
            if !self.passed(Step::Link) {
                notice(ui, Tone::Warn, w(lang, "@c_lost"), w(lang, "@c_lost_sub"));
            }
            if goal == Goal::Force {
                notice(ui, Tone::Warn, "", w(lang, "@c_force"));
            }
            if self.needs_base() {
                self.base_question(ui, lang);
            } else if let Some(rom) = self.recovery_rom() {
                notice(ui, Tone::Info, "", &f(lang, "@c_rom_auto", &[rom]));
            }
            if goal == Goal::Backup {
                self.backup_terms(ui, lang);
            }
            for key in self.check_keys() {
                let mut on = self.flow.checks.contains(key);
                let label = self.check_label(key, lang);
                if check(ui, &mut on, &label) {
                    if on {
                        self.flow.checks.insert(key);
                    } else {
                        self.flow.checks.remove(key);
                    }
                }
            }
            if goal == Goal::Boot {
                let word = if self.relock() { "LOCK" } else { "UNLOCK" };
                ui.add_space(4.);
                text(ui, f(lang, "@type_word", &[word]), 15., TEXT, true);
                entry_field(ui, &mut self.confirm, 220.);
                ui.add_space(4.);
            }
            let warn = if goal == Goal::Backup && !self.flow.restore {
                "@c_cable_save"
            } else {
                "@c_cable"
            };
            notice(ui, Tone::Warn, "", w(lang, warn));
            let _ = tr;
        });
    }
    fn base_choice(&self, ui: &mut Ui, base: &str, lang: usize) -> bool {
        let on = self.flow.base.as_deref() == Some(base);
        let (head, sub) = match base {
            "r93" => (w(lang, "@base_r93").to_owned(), w(lang, "@base_r93_sub").to_owned()),
            "r113" => (w(lang, "@base_r113").to_owned(), w(lang, "@base_r113_sub").to_owned()),
            other => (other.to_uppercase(), f(lang, "@base_other", &[other])),
        };
        option_row(ui, on, &head, &sub, "", true) && !on
    }
    fn base_question(&mut self, ui: &mut Ui, lang: usize) {
        let Some(p) = self.flow.chosen.clone() else {
            return;
        };
        text(ui, w(lang, "@base_q"), 16., TEXT, true);
        let all = bases(&p);
        let mut picked = None;
        for row in all.chunks(2) {
            ui.columns(row.len(), |cells| {
                for (ui, base) in cells.iter_mut().zip(row) {
                    if self.base_choice(ui, base, lang) {
                        picked = Some((*base).to_owned());
                    }
                }
            });
        }
        if let Some(base) = picked {
            self.flow.base = Some(base);
            self.flow.checks.clear();
        }
        if let Some(hint) = &mut self.base_hint {
            let _ = hint.text(lang); // Also collects the answer of the probe.
            let (done, value) = (hint.done(), hint.value().map(str::to_owned));
            match value {
                Some(v) if self.base_mismatch() => {
                    notice(ui, Tone::Bad, "", &f(lang, "@base_wrong", &[&v]))
                }
                Some(v) => notice(ui, Tone::Info, "", &f(lang, "@base_hint", &[&v])),
                None if done => notice(ui, Tone::Warn, "", w(lang, "@base_none")),
                None => {
                    notice(ui, Tone::Info, "", w(lang, "@base_wait"));
                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                }
            }
        } else {
            notice(ui, Tone::Warn, "", w(lang, "@base_none"));
        }
    }

    fn run(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize) {
        if let Some(end) = self.flow.end.clone() {
            return self.result(ui, tr, lang, &end);
        }
        let boot = self.flow.goal == Some(Goal::Boot);
        let backup = self.flow.goal == Some(Goal::Backup);
        let seen = diagnostics::seen();
        let at = phase(&seen);
        let reading = backup && !self.flow.restore;
        let writing = boot || (at >= 3 && !reading);
        let stop = !boot && self.stoppable();
        if stop || !writing {
            let label = btn(w(lang, "@stop"), Look::Small, stop);
            if footer(ui, &[], &[label]).is_some() {
                self.stop_worker();
            }
        }
        body(ui, "run", |ui| {
            if writing {
                notice(ui, Tone::Warn, w(lang, "@r_cable"), w(lang, "@r_cable_sub"));
            }
            let name = match (&self.flow.chosen, boot, backup) {
                (_, true, _) => w(lang, if self.relock() { "@relock" } else { "@unlock" }).into(),
                (_, _, true) => {
                    let key = if reading { "@bk_save" } else { "@bk_restore" };
                    w(lang, key).to_owned()
                }
                (Some(p), ..) => presentation::title(p, lang),
                _ => String::new(),
            };
            if boot {
                outcome(ui, Tone::Info, Icon::Lock);
            }
            text(ui, name, 21., TEXT, true);
            let ratio = self.progress.clamp(0., 1.);
            if !boot {
                text(ui, format!("{:.0}%", (ratio * 100.).floor()), 56., TEXT, true);
            }
            let mut status = tr(&self.status);
            if at >= 3 && self.flow.moved.1.elapsed() > Duration::from_secs(60) {
                status = format!("{status} \u{b7} {}", w(lang, "@r_slow"));
            }
            text(ui, status, 15., SOFT, false);
            if !boot {
                bar(ui, ratio, 12.);
                ui.add_space(6.);
                let verify = matches!(self.flow.goal, Some(Goal::Update | Goal::Force)) || backup;
                let names: [(usize, &'static str); 6] = [
                    (0, "@ph_files"),
                    (1, "@ph_9008"),
                    (2, "@ph_check"),
                    (3, if reading { "@ph_read" } else { "@ph_write" }),
                    (4, if reading { "@ph_kept" } else { "@ph_verify" }),
                    (5, if reading { "@ph_restart" } else { "@ph_reboot" }),
                ];
                let count = if verify { 6 } else { 5 };
                let at = if verify { at } else { at - usize::from(at > 3) };
                let names = names.into_iter().filter(|(i, _)| verify || *i != 4);
                let name = names.map(|(_, key)| key).nth(at).unwrap_or("");
                phase_line(ui, at, count, w(lang, name));
            }
            if writing {
                text(ui, w(lang, "@r_wait"), 14., SOFT, false);
            }
            self.live_log(ui, tr);
        });
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    fn result(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize, end: &Finish) {
        let done = end.end == End::Done;
        let goal = self.flow.goal;
        let already_locked = self.relock() && end.message == relock::ALREADY_LOCKED;
        let unconfirmed = self.relock() && end.message.contains(relock::UNCONFIRMED);
        let log = btn(w(lang, "@log"), Look::Small, true);
        let main = if done || unconfirmed {
            btn(w(lang, "@home"), Look::Main, true)
        } else if end.wrote {
            btn(w(lang, "@reconnect"), Look::Hot, true)
        } else {
            btn(w(lang, "@retry"), Look::Main, true)
        };
        match footer(ui, &[log], &[main]) {
            Some(0) => self.flow.dialog = Some(Dialog::Log),
            Some(_) if done || unconfirmed => return self.home_screen(),
            Some(_) => return self.go(Step::Link),
            None => {}
        }
        let heard = |text: &str| self.flow.heard.iter().any(|s| s.contains(text));
        let unmarked = heard(slot_mark::SKIPPED);
        let unsure = heard(slot_mark::UNVERIFIED);
        let no_reset = heard(slot_mark::RESET_FAILED);
        body(ui, "result", |ui| {
            let (head, sub, tone) = match (done, goal) {
                (true, Some(Goal::Boot)) if already_locked => ("@d_locked", "@d_unchanged", Tone::Good),
                (true, Some(Goal::Boot)) if self.relock() => ("@d_confirm_lock", "@d_boot_next", Tone::Warn),
                (false, Some(Goal::Boot)) if unconfirmed => ("@x_lock_unknown", "@x_lock_check", Tone::Warn),
                (true, Some(Goal::Boot)) => ("@d_boot", "@d_boot_sub", Tone::Good),
                (true, Some(Goal::Backup)) if !self.flow.restore => {
                    ("@d_save", "@d_save_sub", Tone::Good)
                }
                (true, _) if unsure => ("@d_done", "@d_unsure", Tone::Warn),
                (true, _) if no_reset => ("@d_done", "@d_no_reset", Tone::Warn),
                (true, Some(Goal::Backup)) => ("@d_restore", "@d_done_sub", Tone::Good),
                (true, _) => ("@d_done", "@d_done_sub", Tone::Good),
                (false, Some(Goal::Boot)) => ("@x_boot", "@x_boot_sub", Tone::Bad),
                (false, Some(Goal::Backup)) if !self.flow.restore => {
                    ("@x_save", "@x_save_sub", Tone::Warn)
                }
                (false, _) if end.wrote => ("@x_wrote", "@x_wrote_sub", Tone::Bad),
                (false, Some(Goal::Backup)) => ("@x_restore", "@x_before_sub", Tone::Warn),
                _ => ("@x_before", "@x_before_sub", Tone::Warn),
            };
            let icon = if tone == Tone::Good { Icon::Check } else { Icon::Alert };
            outcome(ui, tone, icon);
            title(ui, w(lang, head), "");
            notice(ui, tone, "", w(lang, sub));
            boxed(ui, |ui| text(ui, tr(&end.message), 15., TEXT, false));
            if done && !self.relock() {
                if unmarked {
                    notice(ui, Tone::Warn, "", w(lang, "@d_unmarked"));
                }
                let more = match goal {
                    Some(Goal::Update | Goal::Kernel | Goal::Force) => "@d_look",
                    Some(Goal::Boot) => "@d_boot_next",
                    Some(Goal::Backup) if !self.flow.restore => "@d_save_next",
                    _ => "@d_first",
                };
                notice(ui, Tone::Info, "", w(lang, more));
            } else if end.wrote {
                boxed(ui, |ui| {
                    instruction(ui, 1, Mark::Now, w(lang, "@x_1"), w(lang, "@x_1_sub"));
                    instruction(ui, 2, Mark::Todo, w(lang, "@x_2"), w(lang, "@x_2_sub"));
                });
            } else if end.switched {
                notice(ui, Tone::Info, "", w(lang, "@x_9008"));
            }
        });
    }
}

/// The large sign above a short page, so that its state is clear from a distance.
pub(super) fn outcome(ui: &mut Ui, tone: Tone, icon: Icon) {
    let (fill, ink) = match tone {
        Tone::Good => (GOOD_FILL, OK),
        Tone::Bad => (BAD_FILL, ERROR),
        Tone::Warn => (WARN_FILL, HOT),
        Tone::Info => (PANEL, ACCENT),
    };
    let size = 64. + air(64.);
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter()
        .circle(r.center(), size / 2. - 1., fill, Stroke::new(2_f32, ink));
    paint(ui.painter(), r.shrink(size * 0.24), icon, ink, 2.2);
}
/// All phases on one line: a dot for each, and the name of the present one.
fn phase_line(ui: &mut Ui, at: usize, count: usize, name: &str) {
    let width = ui.available_width();
    let (step, radius) = (k(30.), k(10.));
    let start = step * count as f32 + 6.;
    let words = format!("{}/{count} \u{b7} {name}", at + 1);
    let shape = galley(ui, &words, 15., TEXT, true, width - start);
    let size = vec2(width, shape.size().y.max(k(26.)));
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let y = r.center().y;
    for i in 0..count {
        let x = r.left() + radius + 1. + step * i as f32;
        if i + 1 < count {
            let ends = [pos2(x + radius, y), pos2(x + step - radius, y)];
            let ink = if i < at { OK } else { LINE };
            ui.painter().line_segment(ends, Stroke::new(1.5_f32, ink));
        }
        let mark = match i.cmp(&at) {
            std::cmp::Ordering::Less => Mark::Done,
            std::cmp::Ordering::Equal => Mark::Now,
            _ => Mark::Todo,
        };
        dot(ui, pos2(x, y), i + 1, mark, radius);
    }
    let at = pos2(r.left() + start, y - shape.size().y / 2.);
    ui.painter().galley(at, shape, TEXT);
}
pub(super) fn left_words(lang: usize, seconds: u64) -> String {
    if seconds >= 3600 {
        let (h, m) = (seconds / 3600, seconds % 3600 / 60);
        f(lang, "@left_hours", &[&h.to_string(), &m.to_string()])
    } else if seconds >= 60 {
        f(lang, "@left_minutes", &[&seconds.div_ceil(60).to_string()])
    } else {
        f(lang, "@left_seconds", &[&seconds.to_string()])
    }
}
/// Typed text with its own colours, readable in every Windows theme.
pub(super) fn entry_field(ui: &mut Ui, value: &mut String, width: f32) -> egui::Response {
    let field = egui::TextEdit::singleline(value)
        .font(font(15., false))
        .text_color(TEXT)
        .background_color(BG)
        .margin(Margin::symmetric(12, 11))
        .desired_width((width - 24.).max(60.));
    ui.add(field)
}
