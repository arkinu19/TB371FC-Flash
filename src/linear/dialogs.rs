//! Settings, the activity log and clearing downloaded packages.
use super::{
    flow::*,
    kit::*,
    steps::entry_field,
    words::{f, w},
    *,
};

/// Files this app made for the packages in the list, and nothing else.
pub(super) fn package_files(items: &[Value], dir: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let names: Vec<&str> = items.iter().map(file).filter(|n| !n.is_empty()).collect();
    let ours = |found: &str, folder: bool| {
        names.iter().any(|name| {
            if folder {
                return found.starts_with(&format!("prepared-{name}-"));
            }
            let Some(rest) = found.strip_prefix(name) else {
                return false;
            };
            let end = [".partial", ".damaged"].iter().find_map(|e| rest.strip_suffix(e));
            let rest = end.unwrap_or(rest);
            rest.is_empty()
                || rest
                    .strip_prefix('.')
                    .is_some_and(|n| n.len() == 3 && n.bytes().all(|c| c.is_ascii_digit()))
        })
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let (Ok(kind), Some(name)) = (entry.file_type(), entry.file_name().to_str().map(str::to_owned))
        else {
            continue;
        };
        // Links are never followed.
        if (kind.is_file() || kind.is_dir()) && ours(&name, kind.is_dir()) {
            list.push((entry.path(), weight(&entry.path())));
        }
    }
    list
}
fn weight(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        let inside = fs::read_dir(path).into_iter().flatten().flatten();
        inside.map(|e| weight(&e.path())).sum()
    } else {
        meta.len()
    }
}
fn show_folder(path: &Path) {
    if path.is_dir() {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    }
}
/// The folder the newest diagnostic logs are in.
fn log_folder() -> PathBuf {
    let own = home().join("logs");
    match std::env::var_os("LOCALAPPDATA") {
        Some(dir) if !own.is_dir() => PathBuf::from(dir).join("TB371FC-Flash/logs"),
        _ => own,
    }
}

/// The whole log, the newest line first. A log may have many thousand lines, so
/// only those in view are drawn and a few more are measured in each frame. Until
/// then the height of a line is a guess.
fn log_lines(ui: &mut Ui, view: egui::Rect, log: &History, tr: &Translate<'_>, lang: usize) {
    const SIZE: f32 = 13.;
    const GAP: f32 = 5.;
    let (wide, at) = (ui.available_width(), ui.max_rect().min);
    let shape = [wide, font(SIZE, false).size];
    let row = galley(ui, "0", SIZE, TEXT, false, wide).size();
    let room = (wide / row.x).max(1.);
    let mut spare = 200;
    let mut y = 0.;
    for line in log.lines.iter().rev() {
        let known = line.tall.get().filter(|t| (t.0, t.1) == (shape, lang)).map(|t| t.2);
        let mut tall = known.unwrap_or_else(|| (line.len() as f32 / room).ceil().max(1.) * row.y);
        let seen = y <= view.max.y && y + tall >= view.min.y;
        if known.is_none() && (seen || spare > 0) {
            spare -= i32::from(!seen);
            tall = galley(ui, &line.show(tr), SIZE, TEXT, false, wide).size().y;
            line.tall.set(Some((shape, lang, tall)));
        }
        if seen {
            let place = egui::Rect::from_min_size(at + vec2(0., y), vec2(wide, tall));
            let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(place));
            text(&mut cell, line.show(tr), SIZE, if line.bad() { ERROR } else { TEXT }, false);
        }
        y += tall + GAP;
    }
    if spare == 0 {
        ui.ctx().request_repaint();
    }
    ui.allocate_space(vec2(wide, y));
}

impl App {
    pub(super) fn show_dialogs(
        &mut self,
        ctx: &egui::Context,
        tr: &Translate<'_>,
        lang: usize,
    ) {
        if self.port_prompt.is_some() {
            return;
        }
        match self.flow.dialog {
            Some(Dialog::Log) => self.log_dialog(ctx, tr, lang),
            Some(Dialog::Settings) => self.settings_dialog(ctx, tr, lang),
            Some(Dialog::Clear) => self.clear_dialog(ctx, lang),
            Some(Dialog::Space) => self.space_dialog(ctx, lang),
            Some(Dialog::Drop) => self.drop_dialog(ctx, lang),
            None => {}
        }
    }

    fn log_dialog(&mut self, ctx: &egui::Context, tr: &Translate<'_>, lang: usize) {
        let room = (ctx.screen_rect().height() - 260.).clamp(90., 420.);
        let mut close = false;
        let (outside, ()) = dialog(ctx, "log", 720., |ui| {
            text(ui, w(lang, "@log"), 21., TEXT, true);
            text(ui, w(lang, "@log_order"), 14., SOFT, false);
            egui::Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1_f32, EDGE))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("log-lines")
                        .max_height(room)
                        .auto_shrink([false, false])
                        .show_viewport(ui, |ui, view| {
                            ui.set_width(ui.available_width() - 6.);
                            if self.history.lines.is_empty() {
                                text(ui, w(lang, "@log_empty"), 14., SOFT, false);
                            }
                            log_lines(ui, view, &self.history, tr, lang);
                        });
                });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                close = act(ui, w(lang, "@close"), Look::Main, true);
                let some = !self.history.lines.is_empty();
                let key = if self.flow.copied { "@copied" } else { "@log_copy" };
                if act(ui, w(lang, key), Look::Small, some) {
                    ctx.copy_text(self.history.copy(tr));
                    self.flow.copied = true;
                }
                if act(ui, w(lang, "@log_open"), Look::Small, log_folder().is_dir()) {
                    show_folder(&log_folder());
                }
                if act(ui, w(lang, "@log_clear"), Look::Small, some) {
                    self.history.lines.clear();
                    self.flow.copied = false;
                }
            });
        });
        if close || outside {
            self.flow.dialog = None;
        }
    }

    fn settings_dialog(&mut self, ctx: &egui::Context, tr: &Translate<'_>, lang: usize) {
        let room = (ctx.screen_rect().height() - 182.).clamp(160., 560.);
        let idle = self.worker.is_none();
        let mut close = false;
        let (outside, ()) = dialog(ctx, "settings", 920., |ui| {
            text(ui, w(lang, "@settings"), 21., TEXT, true);
            ui.add_space(4.);
            let out = egui::ScrollArea::vertical()
                .id_salt("settings")
                .max_height(room)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.);
                    self.language_setting(ui, lang);
                    group(ui);
                    // Two columns, so that everything is on one screen.
                    ui.spacing_mut().item_spacing.x = 24.;
                    ui.columns(2, |cells| {
                        // Columns stretch their text, so each gets a plain layout.
                        let plain = Layout::top_down(Align::Min);
                        cells[0].with_layout(plain, |ui| {
                            ui.spacing_mut().item_spacing.x = 10.;
                            self.driver_setting(ui, tr, lang, idle);
                            group(ui);
                            self.folder_setting(ui, lang, idle);
                        });
                        cells[1].with_layout(plain, |ui| {
                            ui.spacing_mut().item_spacing.x = 10.;
                            self.list_setting(ui, lang, idle);
                        });
                    });
                    let version = concat!("TB371FC Flash ", env!("CARGO_PKG_VERSION"));
                    text(ui, version, 13., SOFT, false);
                });
            fits(out.content_size.y, out.inner_rect.height());
            ui.add_space(6.);
            close = act(ui, w(lang, "@close"), Look::Main, true);
        });
        if (close || outside) && self.flow.dialog == Some(Dialog::Settings) {
            let dir = self.flow.dir_text.trim().to_owned();
            self.set_folder(dir);
            self.flow.dialog = None;
        }
    }
    fn language_setting(&mut self, ui: &mut Ui, lang: usize) {
        text(ui, w(lang, "@set_lang"), 16., TEXT, true);
        let languages = self.languages.clone();
        ui.horizontal_wrapped(|ui| {
            let look = |on: bool| if on { Look::Picked } else { Look::Small };
            if act(ui, w(lang, "@set_auto"), look(self.automatic), true) {
                self.automatic = true;
                self.language =
                    preferred(&languages.names, "", unsafe { GetUserDefaultUILanguage() }).0;
                let _ = fs::write(home().join("language.txt"), "auto");
            }
            for (i, name) in languages.names.iter().enumerate() {
                let on = !self.automatic && self.language == i;
                if act(ui, name, look(on), true) {
                    self.language = i;
                    self.automatic = false;
                    let _ = fs::write(home().join("language.txt"), name);
                }
            }
        });
    }
    pub(super) fn open_settings(&mut self) {
        self.flow.dialog = Some(Dialog::Settings);
        self.flow.dir_text = self.dir.clone();
    }
    fn driver_setting(&mut self, ui: &mut Ui, tr: &Translate<'_>, lang: usize, idle: bool) {
        text(ui, w(lang, "@set_driver"), 16., TEXT, true);
        if let Some(driver) = self.driver {
            let color = if driver == edl::Driver::Ready { SOFT } else { HOT };
            text(ui, tr(driver.message()), 14., color, false);
        }
        if self.driver != Some(edl::Driver::Ready) {
            return self.driver_button(ui, tr, idle);
        }
        // Windows can keep a driver that does not work, so it can always be added again.
        if act(ui, &tr("9008 드라이버 재설치"), Look::Small, idle) {
            self.launch(6);
            self.flow.dialog = None;
        }
    }
    /// Red while the 9008 driver has to be installed, green once it is there. The
    /// green one opens the settings, where it can be installed again.
    pub(super) fn driver_button(&mut self, ui: &mut Ui, tr: &Translate<'_>, idle: bool) {
        let (key, look, on) = match self.driver {
            Some(edl::Driver::Ready) => ("9008 드라이버 설치됨", Look::Done, idle),
            Some(edl::Driver::Missing) => ("9008 드라이버 설치", Look::Alarm, idle),
            Some(edl::Driver::Problem) => ("9008 드라이버 재설치", Look::Alarm, idle),
            // Not known to be missing, so it is looked for again first.
            Some(edl::Driver::Unknown) => ("9008 드라이버 조회 실패", Look::Hot, !self.manual_scan),
            None => ("9008 드라이버 조회 중", Look::Small, false),
        };
        if act(ui, &tr(key), look, on) {
            if self.driver == Some(edl::Driver::Unknown) {
                return self.rescan();
            }
            if self.driver == Some(edl::Driver::Ready) {
                return self.open_settings();
            }
            self.launch(6);
            self.flow.dialog = None;
        }
    }
    fn folder_setting(&mut self, ui: &mut Ui, lang: usize, idle: bool) {
        text(ui, w(lang, "@set_folder"), 16., TEXT, true);
        text(ui, w(lang, "@set_folder_sub"), 14., SOFT, false);
        let width = ui.available_width();
        let done = entry_field(ui, &mut self.flow.dir_text, width).lost_focus();
        if done {
            let dir = self.flow.dir_text.trim().to_owned();
            self.set_folder(dir);
        }
        ui.horizontal_wrapped(|ui| {
            if act(ui, w(lang, "@change_folder"), Look::Small, idle) {
                if let Some(dir) = crate::backup::pick_folder() {
                    self.set_folder(dir.display().to_string());
                    self.flow.dir_text = self.dir.clone();
                }
            }
            let here = Path::new(&self.dir).is_dir();
            if act(ui, w(lang, "@set_open"), Look::Small, here) {
                show_folder(Path::new(&self.dir));
            }
            if act(ui, w(lang, "@set_clear"), Look::Small, idle && here) {
                self.flow.dialog = Some(Dialog::Clear);
            }
        });
    }
    fn list_setting(&mut self, ui: &mut Ui, lang: usize, idle: bool) {
        text(ui, w(lang, "@set_list"), 16., TEXT, true);
        let waiting = self.feed.is_some();
        let line = if waiting || self.list_error.is_some() {
            w(lang, self.list_message()).to_owned()
        } else {
            let count = self.items.iter().filter(|p| self.offered(p)).count();
            f(lang, "@set_count", &[&count.to_string()])
        };
        text(ui, line, 14., SOFT, false);
        if act(ui, w(lang, "@reload"), Look::Small, idle && !waiting) {
            self.refresh_list();
        }
    }

    fn drop_dialog(&mut self, ctx: &egui::Context, lang: usize) {
        let Some(item) = self.flow.dropping.clone() else {
            self.flow.dialog = None;
            return;
        };
        let list = leftovers(&item, Path::new(&self.dir));
        let total: u64 = list.iter().map(|(_, n)| n).sum();
        let (mut back, mut remove) = (false, false);
        let (outside, ()) = dialog(ctx, "drop", 560., |ui| {
            text(ui, w(lang, "@drop_ask"), 21., TEXT, true);
            let name = presentation::title(&item, lang);
            text(ui, format!("{name} \u{b7} {}", size(total)), 15., TEXT, false);
            notice(ui, Tone::Warn, "", w(lang, "@drop_note"));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                back = act(ui, w(lang, "@drop_keep"), Look::Small, true);
                remove = act(ui, w(lang, "@drop_yes"), Look::Hot, self.worker.is_none());
            });
        });
        if remove {
            let failed = list.iter().filter(|(path, _)| fs::remove_file(path).is_err()).count();
            let word = if failed == 0 { "@drop_done" } else { "@clear_left" };
            self.history.push("ZIP", w(lang, word));
            self.flow.disk = None;
            self.flow.end = None;
            if self.flow.step == Step::File {
                self.go(Step::Pick);
            }
        }
        if back || remove || outside {
            self.flow.dropping = None;
            self.flow.dialog = None;
        }
    }

    fn space_dialog(&mut self, ctx: &egui::Context, lang: usize) {
        let (outside, close) = dialog(ctx, "space", 600., |ui| {
            text(ui, w(lang, "@space_ask"), 21., TEXT, true);
            text(ui, w(lang, "@space_why"), 15., TEXT, false);
            text(ui, w(lang, "@space_real"), 15., TEXT, true);
            boxed(ui, |ui| {
                pair(ui, w(lang, "@space_user"), w(lang, "@space_user_v"));
                pair(ui, w(lang, "@space_system"), w(lang, "@space_system_v"));
                pair(ui, w(lang, "@space_work"), w(lang, "@space_work_v"));
            });
            notice(ui, Tone::Info, "", w(lang, "@space_more"));
            ui.add_space(6.);
            act(ui, w(lang, "@close"), Look::Small, true)
        });
        if outside || close {
            self.flow.dialog = None;
        }
    }

    fn clear_dialog(&mut self, ctx: &egui::Context, lang: usize) {
        let id = egui::Id::new("clear-files");
        // Listed once when the dialog opens, so exactly what was shown is removed.
        let list: Vec<(PathBuf, u64)> = match ctx.data(|d| d.get_temp(id)) {
            Some(list) => list,
            None => {
                let list = package_files(&self.items, Path::new(&self.dir));
                ctx.data_mut(|d| d.insert_temp(id, list.clone()));
                list
            }
        };
        let total: u64 = list.iter().map(|(_, n)| n).sum();
        let (mut back, mut remove) = (false, false);
        let (outside, ()) = dialog(ctx, "clear", 560., |ui| {
            text(ui, w(lang, "@set_clear"), 21., TEXT, true);
            if list.is_empty() {
                text(ui, w(lang, "@clear_none"), 15., SOFT, false);
            } else {
                let line = f(lang, "@clear_ask", &[&list.len().to_string(), &size(total)]);
                text(ui, line, 15., TEXT, false);
                notice(ui, Tone::Warn, "", w(lang, "@clear_note"));
                let room = (ctx.screen_rect().height() - 380.).clamp(60., 200.);
                egui::ScrollArea::vertical()
                    .id_salt("clear-list")
                    .max_height(room)
                    .show(ui, |ui| {
                        for (path, n) in &list {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            let line = format!("{name} \u{b7} {}", size(*n));
                            text(ui, line, 13., SOFT, false);
                        }
                    });
            }
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                back = act(ui, w(lang, "@cancel"), Look::Small, true);
                if !list.is_empty() {
                    remove = act(ui, w(lang, "@clear_yes"), Look::Hot, self.worker.is_none());
                }
            });
        });
        if remove {
            let mut left = 0;
            for (path, _) in &list {
                let gone = if path.is_dir() {
                    fs::remove_dir_all(path)
                } else {
                    fs::remove_file(path)
                };
                left += usize::from(gone.is_err());
            }
            let word = if left == 0 { "@clear_done" } else { "@clear_left" };
            self.history.push("ZIP", w(lang, word));
            self.flow.ready.clear();
            self.flow.disk = None;
        }
        if back || remove || outside {
            ctx.data_mut(|d| d.remove::<Vec<(PathBuf, u64)>>(id));
            self.flow.dialog = Some(Dialog::Settings);
        }
    }
}

/// A thin line between the groups of settings.
fn group(ui: &mut Ui) {
    ui.add_space(8.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().rect_filled(r, 0., EDGE);
    ui.add_space(8.);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_package_files_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let items = vec![serde_json::json!({"file": "a.zip"})];
        for name in ["a.zip", "a.zip.001", "a.zip.002.damaged", "a.zip.002.partial", "a.zip.partial"] {
            fs::write(dir.path().join(name), "1234").unwrap();
        }
        for name in ["b.zip", "a.zip.txt", "a.zip.0001", "my a.zip", "prepared-a.zip-x"] {
            fs::write(dir.path().join(name), "keep").unwrap();
        }
        let stage = dir.path().join("prepared-a.zip-Ab12");
        fs::create_dir_all(stage.join("in")).unwrap();
        fs::write(stage.join("in/file"), "123456").unwrap();
        fs::create_dir(dir.path().join("photos")).unwrap();
        fs::create_dir(dir.path().join("a.zip.003")).unwrap();
        let mut found: Vec<_> = package_files(&items, dir.path())
            .into_iter()
            .map(|(p, n)| (p.file_name().unwrap().to_str().unwrap().to_owned(), n))
            .collect();
        found.sort();
        let expect = [
            ("a.zip", 4),
            ("a.zip.001", 4),
            ("a.zip.002.damaged", 4),
            ("a.zip.002.partial", 4),
            ("a.zip.partial", 4),
            ("prepared-a.zip-Ab12", 6),
        ];
        assert_eq!(found, expect.map(|(a, b)| (a.to_owned(), b)));
    }
}
