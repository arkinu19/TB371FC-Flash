//! Native fixed-height layout; all transport, image and device operations remain in the original modules.
use super::*;
use egui::{
    pos2, vec2, Align, Align2, Button, CornerRadius, FontId, Layout, Rect, Sense, Stroke,
    StrokeKind, Ui, UiBuilder,
};
mod controls;
mod download_view;
mod firmware;
mod log_view;
pub(super) use log_view::Viewer as LogViewer;

const BG: Color32 = Color32::from_rgb(17, 18, 20);
const PANEL: Color32 = Color32::from_rgb(24, 25, 28);
const TILE: Color32 = Color32::from_rgb(31, 32, 36);
const EDGE: Color32 = Color32::from_rgb(62, 64, 71);
const TEXT: Color32 = Color32::from_rgb(240, 241, 245);
const SOFT: Color32 = Color32::from_rgb(175, 178, 190);
const ACCENT: Color32 = Color32::from_rgb(164, 175, 255);
const PRIMARY: Color32 = Color32::from_rgb(88, 103, 184);
const ACTIVE: Color32 = Color32::from_rgb(62, 75, 133);
const OK: Color32 = Color32::from_rgb(112, 225, 131);
const WARN: Color32 = Color32::from_rgb(255, 199, 132);
const ERROR: Color32 = Color32::from_rgb(255, 148, 137);
type Translate<'a> = dyn Fn(&str) -> String + 'a;

#[derive(Clone, Copy)]
struct Scale {
    small: bool,
    pad: f32,
    gap: f32,
    row: f32,
    body: f32,
    title: f32,
}
impl Scale {
    fn new(r: Rect) -> Self {
        if r.height() < 606. || r.width() < 986. {
            Self {
                small: true,
                pad: 5.,
                gap: 4.,
                row: 22.,
                body: 12.5,
                title: 15.,
            }
        } else {
            Self {
                small: false,
                pad: 11.,
                gap: 8.,
                row: 30.,
                body: 14.,
                title: 18.,
            }
        }
    }
    fn tune(self, ui: &mut Ui) {
        let spacing = ui.spacing_mut();
        spacing.item_spacing = vec2(6., if self.small { 2. } else { 5. });
        spacing.interact_size.y = self.row;
        spacing.button_padding = vec2(7., 2.);
        spacing.combo_width = 108.;
        spacing.icon_spacing = 5.;
        spacing.icon_width = 15.;
        for (key, size) in [
            (egui::TextStyle::Body, self.body),
            (egui::TextStyle::Button, self.body),
            (egui::TextStyle::Heading, self.title),
            (egui::TextStyle::Small, self.body - 1.),
        ] {
            ui.style_mut()
                .text_styles
                .insert(key, FontId::proportional(size));
        }
    }
}
pub(super) fn theme(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.faint_bg_color = TILE;
    v.extreme_bg_color = BG;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = PRIMARY;
    v.selection.stroke = Stroke::new(1.5_f32, TEXT);
    v.window_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    for (widget, fill, border) in [
        (&mut v.widgets.inactive, TILE, EDGE),
        (
            &mut v.widgets.hovered,
            Color32::from_gray(54),
            Color32::from_gray(106),
        ),
        (&mut v.widgets.active, ACTIVE, ACCENT),
        (&mut v.widgets.open, ACTIVE, ACCENT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1_f32, border);
        widget.corner_radius = CornerRadius::same(5);
        widget.expansion = 0.;
    }
    // egui keeps one style per theme. Pin the dark one, or a light Windows theme
    // selects its untouched light style and buttons turn white.
    ctx.set_theme(egui::Theme::Dark);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.set_visuals_of(theme, v.clone());
    }
}
fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn box_ui(ui: &mut Ui, id: impl std::hash::Hash, r: Rect) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(r.expand(1.));
    child
}
fn panel(ui: &mut Ui, r: Rect) {
    ui.painter()
        .rect(r, 6., PANEL, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
}
fn divider(ui: &Ui, x: f32, y: f32, w: f32) {
    ui.painter().hline(x..=x + w, y, Stroke::new(1_f32, EDGE));
}
fn line(ui: &mut Ui, r: Rect, text: impl Into<String>, size: f32, c: Color32, bold: bool) {
    let text = text.into();
    let font = if bold {
        FontId::new(size, egui::FontFamily::Name("heading".into()))
    } else {
        FontId::proportional(size)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), font, c);
    job.wrap.max_rows = 1;
    job.wrap.max_width = r.width();
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    if galley.elided {
        ui.interact(
            r,
            ui.next_auto_id().with((r.min.x as i32, r.min.y as i32)),
            Sense::hover(),
        )
        .on_hover_text(text);
    }
    ui.painter().galley(
        pos2(r.left(), r.center().y - galley.size().y / 2.),
        galley,
        c,
    );
}
fn button(ui: &mut Ui, r: Rect, title: String, enabled: bool, accent: bool) -> bool {
    sized_button(ui, r, title, enabled, accent, None)
}
fn sized_button(
    ui: &mut Ui,
    r: Rect,
    title: String,
    enabled: bool,
    accent: bool,
    font_size: Option<f32>,
) -> bool {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt((r.min.x as i32, r.min.y as i32, "action"))
            .max_rect(r)
            .layout(Layout::top_down(Align::Center).with_main_align(Align::Center)),
    );
    child.shrink_clip_rect(r.expand(1.));
    child.spacing_mut().interact_size.y = r.height();
    child.spacing_mut().button_padding = vec2(5., 1.);
    let mut label = RichText::new(&title).color(if enabled { TEXT } else { SOFT });
    if let Some(size) = font_size {
        label = label.size(size);
    }
    let mut b = Button::new(label).truncate().min_size(r.size());
    if accent && enabled {
        b = b
            .fill(PRIMARY)
            .stroke(Stroke::new(1_f32, Color32::from_rgb(113, 128, 206)));
    }
    let response = child.add_enabled(enabled, b).on_hover_text(title);
    response.clicked()
}
fn icon(ui: &Ui, at: egui::Pos2, page: usize, c: Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.6_f32, c);
    let path = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            pts.iter().map(|(x, y)| at + vec2(*x, *y)).collect(),
            stroke,
        ))
    };
    match page {
        3 => {
            path(&[(0., -8.), (0., 4.)]);
            path(&[(-5., -1.), (0., 4.), (5., -1.)]);
            path(&[(-7., 8.), (7., 8.)]);
        }
        1 => {
            path(&[
                (-4.5, -1.),
                (-4.5, -5.),
                (-2.5, -7.5),
                (2.5, -7.5),
                (4.5, -5.),
                (4.5, -1.),
            ]);
            p.rect_stroke(
                Rect::from_center_size(at + vec2(0., 3.), vec2(14., 10.)),
                2.,
                stroke,
                StrokeKind::Inside,
            );
        }
        _ => {
            path(&[(-8., -6.), (-8., -1.), (-3., -1.)]);
            path(&[
                (-8., -1.),
                (-6., -5.),
                (-2., -7.),
                (3., -7.),
                (7., -3.),
                (7., 3.),
                (3., 7.),
                (-3., 7.),
                (-7., 4.),
            ]);
        }
    }
}
impl App {
    /// Nothing is running and no other dialog is open.
    pub(super) fn can_update(&self, ctx: &egui::Context) -> bool {
        self.can_force49()
            && !self.force_warning
            && self.port_prompt.is_none()
            && !stock_tab::transfer::running(ctx)
    }
    pub(super) fn clear_consent(&mut self) {
        self.ack = false;
        self.kernel_base = None;
        self.base_hint = None;
        self.confirm.clear();
        self.review = false;
    }
    fn navigate(&mut self, next: usize) {
        self.force_list = false;
        self.force_backup = false;
        self.force_warning = false;
        if next != self.tab {
            self.sn = Default::default();
            self.link = None;
        }
        self.tab = next;
        self.clear_consent();
    }
    pub(super) fn workspace(&mut self, ctx: &egui::Context, tr: &Translate<'_>, lang: usize) {
        let was_warning = self.force_warning;
        let readonly = std::env::args().any(|v| matches!(v.as_str(), "--preview" | "--ui-smoke"));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let s = Scale::new(r);
                s.tune(ui);
                let top = if s.small { 31. } else { 46. };
                let side = if s.small { 125. } else { 169. };
                let strip = if s.small { 29. } else { 41. };
                let log = log_view::rows_height(s) + if s.small { 29. } else { 44. };
                let g = s.gap;
                let x = r.left() + side + g;
                let w = r.right() - x - g;
                let head = area(r.left(), r.top(), r.width(), top);
                let nav = area(r.left(), head.bottom(), side, r.height() - top);
                let usb = area(x, head.bottom() + g, w, strip);
                let foot = area(x, r.bottom() - g - log, w, log);
                let body = area(x, usb.bottom() + g, w, foot.top() - usb.bottom() - 2. * g);
                self.chrome(ui, head, nav, s, tr, lang, readonly);
                self.connection(ui, usb, s, tr);
                let transfer = self.activity(ui, foot, s, tr, lang);
                let mut inner = box_ui(ui, "current-page", body);
                let busy = self.worker.is_some() || self.download.view().is_some();
                match self.tab {
                    1 => self.boot(&mut inner, body, s, tr, busy),
                    4 => {
                        panel(&mut inner, body);
                        let mut page = box_ui(&mut inner, "stock", body.shrink(s.pad));
                        if s.small {
                            page.spacing_mut().interact_size.y = 20.;
                            page.spacing_mut().item_spacing.y = 0.;
                            page.spacing_mut().button_padding = vec2(6., 1.);
                            for st in [egui::TextStyle::Body, egui::TextStyle::Button] {
                                page.style_mut()
                                    .text_styles
                                    .insert(st, FontId::proportional(12.));
                            }
                        }
                        if busy {
                            page.disable()
                        }
                        stock_tab::show(&mut page, lang, &self.dir, &self.items, ACCENT, SOFT);
                    }
                    _ => self.firmware(&mut inner, body, s, tr, lang, busy, transfer),
                }
            });
        if self.force_warning {
            self.show_force_warning(ctx, lang, !was_warning);
        }
    }
    fn chrome(
        &mut self,
        ui: &mut Ui,
        head: Rect,
        nav: Rect,
        s: Scale,
        tr: &Translate<'_>,
        lang: usize,
        readonly: bool,
    ) {
        let p = ui.painter();
        p.rect_filled(nav, 0., Color32::from_rgb(21, 22, 25));
        p.vline(nav.right(), nav.y_range(), Stroke::new(1_f32, EDGE));
        divider(ui, head.left(), head.bottom(), head.width());
        let brand = if s.small { 16. } else { 21. };
        let bw = if s.small { 168. } else { 219. };
        line(
            ui,
            area(head.left() + s.pad, head.top(), bw, head.height()),
            "TB371FC Flasher",
            brand,
            TEXT,
            true,
        );
        line(
            ui,
            area(
                head.left() + s.pad + bw,
                head.top() + 1.,
                120.,
                head.height(),
            ),
            format!("v{}", env!("CARGO_PKG_VERSION")),
            s.body - 1.,
            SOFT,
            false,
        );
        if let Some((text, ready)) = self.updater.header(tr) {
            let from = head.left() + s.pad + bw + 46.;
            let driver = if s.small { 184. } else { 222. };
            let to = head.right() - s.pad - 134. - driver - 8.;
            let slot = area(from, head.center().y - s.row / 2., (to - from).min(210.), s.row);
            if !ready {
                line(ui, slot, text, s.body - 1., SOFT, false);
            } else if sized_button(ui, slot, text, !readonly && self.can_update(ui.ctx()), true, Some(s.body - 1.)) {
                self.updater.open();
            }
        }
        let mut bar = box_ui(
            ui,
            "languages",
            area(
                head.right() - s.pad - 125.,
                head.center().y - s.row / 2.,
                125.,
                s.row,
            ),
        );
        if readonly {
            bar.disable();
        }
        let languages = self.languages.clone();
        egui::ComboBox::from_id_salt("ui-language")
            .width(124.)
            .selected_text(&languages.names[lang])
            .show_ui(&mut bar, |ui| {
                if ui
                    .selectable_label(self.automatic, tr("Windows 언어 사용"))
                    .clicked()
                {
                    self.automatic = true;
                    self.language =
                        preferred(&languages.names, "", unsafe { GetUserDefaultUILanguage() }).0;
                    self.clear_consent();
                    let _ = fs::write(home().join("language.txt"), "auto");
                }
                ui.separator();
                for (i, name) in languages.names.iter().enumerate() {
                    if ui
                        .selectable_label(!self.automatic && self.language == i, name)
                        .clicked()
                    {
                        self.language = i;
                        self.automatic = false;
                        self.clear_consent();
                        let _ = fs::write(home().join("language.txt"), name);
                    }
                }
            });
        let driver = if s.small { 184. } else { 222. };
        let slot = area(
            head.right() - s.pad - 134. - driver,
            head.center().y - s.row / 2.,
            driver,
            s.row,
        );
        if self.driver == Some(edl::Driver::Ready) {
            ui.painter()
                .circle_filled(pos2(slot.left() + 6., slot.center().y), 4., OK);
            line(
                ui,
                area(slot.left() + 17., slot.top(), driver - 17., s.row),
                tr(edl::Driver::Ready.message()),
                s.body - 1.,
                OK,
                false,
            );
        } else if self.driver == Some(edl::Driver::Unknown) {
            line(
                ui,
                slot,
                tr("9008 드라이버 조회 실패"),
                s.body - 1.,
                WARN,
                false,
            );
        } else if button(
            ui,
            slot,
            tr(if self.driver == Some(edl::Driver::Problem) {
                "9008 드라이버 재설치"
            } else {
                "9008 드라이버 설치"
            }),
            self.worker.is_none() && self.driver.is_some(),
            matches!(
                self.driver,
                Some(edl::Driver::Missing | edl::Driver::Problem)
            ),
        ) {
            self.start(6)
        }
        let off = if s.small { 5. } else { 9. };
        let h = if s.small { 35. } else { 44. };
        let current = if self.force_list { usize::MAX } else if self.tab == 0 { 3 } else { self.tab };
        let stock = if lang == 6 {
            "Сток ZUI".to_owned()
        } else {
            tr("순정 복원")
        };
        let menu = [(3, "Flash".to_string()), (1, tr("부트로더")), (4, stock)];
        for (idx, (next, title)) in menu.into_iter().enumerate() {
            let b = area(
                nav.left() + off,
                nav.top() + 2. * off + idx as f32 * (h + 4.),
                nav.width() - 2. * off,
                h,
            );
            let res = ui.interact(b, ui.id().with(("nav", next)), Sense::click());
            let enabled = self.worker.is_none();
            if current == next || enabled && res.hovered() {
                ui.painter()
                    .rect_filled(b, 5., if current == next { PRIMARY } else { TILE });
            }
            let col = if current == next {
                Color32::WHITE
            } else if enabled {
                TEXT
            } else {
                SOFT
            };
            let offset = if s.small { 17. } else { 22. };
            icon(ui, pos2(b.left() + offset, b.center().y), next, col);
            line(
                ui,
                area(
                    b.left() + offset + 15.,
                    b.top(),
                    b.width() - offset - 17.,
                    h,
                ),
                &title,
                if s.small && matches!((lang, next), (2, 1) | (5, 4)) {
                    11.
                } else if s.small {
                    12.5
                } else {
                    15.
                },
                col,
                false,
            );
            if enabled && res.clicked() {
                self.navigate(next)
            }
            let tip = if next == 4 {
                format!("{} · {title}", stock_tab::title(lang))
            } else {
                title
            };
            res.on_hover_text(tip);
        }
        let y = nav.top() + 3. * (h + 4.) + 3. * off;
        let w = nav.width() - 2. * off;
        divider(ui, nav.left() + off, y, w);
        let start = y + off;
        line(ui, area(nav.left() + off, start, w, s.row), "R12 EDL", s.body, ACCENT, true);
        let labels = force49::labels(lang);
        for (i, label) in [labels.backup, labels.root].into_iter().enumerate() {
            line(ui, area(nav.left() + off, start + (1. + i as f32) * s.row, w, s.row),
                label, s.body - 1.5, if i == 0 { SOFT } else { WARN }, false);
        }
        if sized_button(ui, area(nav.left() + off, start + 3. * s.row + off, w, h),
            labels.title.into(), !readonly && self.can_force49() && !self.force_warning && !self.force_list, self.force_list, Some(s.body - 1.)) {
            self.force_backup = false;
            self.force_warning = true;
        }
    }
    fn connection(&mut self, ui: &mut Ui, r: Rect, s: Scale, tr: &Translate<'_>) {
        panel(ui, r);
        let width = if s.small { 155. } else { 185. };
        let gap = s.pad;
        let rect = area(
            r.right() - gap - width,
            r.center().y - s.row * 0.5,
            width,
            s.row,
        );
        if button(
            ui,
            rect,
            tr(if self.manual_scan {
                "조회 중"
            } else {
                "기기 확인"
            }),
            !self.manual_scan && self.worker.is_none(),
            false,
        ) {
            self.manual_scan = true;
            self.scan_due = std::time::Instant::now();
            ui.ctx().request_repaint();
        }
        let w = (rect.left() - r.left() - 2. * gap) / 3.;
        for (i, key) in ["ADB", "Fastboot", "EDL 9008"].iter().enumerate() {
            let (label, color, tip) = match self.state.as_ref().map(|v| &v[i]) {
                None if self.scan.is_some() => (tr("조회 중"), SOFT, None),
                Some(Ok(v))
                    if i == 2
                        && matches!(
                            self.driver,
                            Some(edl::Driver::Missing | edl::Driver::Problem)
                        ) =>
                {
                    (tr(v), WARN, self.driver.map(|d| tr(d.message())))
                }
                Some(Ok(v)) if v.is_empty() => {
                    let value = match &*tr("미연결") {
                        "Нет подключения" => "Нет связи".into(),
                        "Disconnected" if s.small => "Offline".into(),
                        "Chưa kết nối" if s.small => "Chưa nối".into(),
                        text => text.to_owned(),
                    };
                    (value, SOFT, Some(tr("미연결")))
                }
                Some(Ok(v)) => (
                    tr(v),
                    if v.contains("승인 필요") || v.contains("Offline") || v.contains(", ") {
                        WARN
                    } else {
                        OK
                    },
                    None,
                ),
                Some(Err(e)) => (tr("조회 실패"), ERROR, Some(tr(e))),
                None => (tr("조회 실패"), SOFT, None),
            };
            let x = r.left() + gap + w * i as f32;
            let strip = area(x, r.top(), w - 6., r.height());
            ui.painter().circle_filled(
                pos2(x + 5., r.center().y),
                if s.small { 4. } else { 5. },
                color,
            );
            let k = ui.painter().text(
                pos2(x + 18., r.center().y),
                Align2::LEFT_CENTER,
                key,
                FontId::new(s.body, egui::FontFamily::Name("heading".into())),
                TEXT,
            );
            line(
                ui,
                area(
                    k.right() + 7.,
                    r.top(),
                    (strip.right() - k.right() - 10.).max(10.),
                    r.height(),
                ),
                &label,
                s.body,
                color,
                false,
            );
            ui.interact(strip, ui.id().with(key), Sense::hover())
                .on_hover_text(tip.unwrap_or(label));
            if i > 0 {
                ui.painter().vline(
                    x - 7.,
                    r.top() + 7. ..=r.bottom() - 7.,
                    Stroke::new(1_f32, EDGE),
                );
            }
        }
    }
    fn activity(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        s: Scale,
        tr: &Translate<'_>,
        lang: usize,
    ) -> bool {
        panel(ui, r);
        let x = r.left() + s.pad;
        let y = r.top() + if s.small { 2. } else { 5. };
        let h = if s.small { 21. } else { 26. };
        let w = if s.small { 112. } else { 136. };
        let mut actions = box_ui(
            ui,
            "background-transfer",
            area(x + 143., y, r.width() - 2. * s.pad - 2. * w - 156., h),
        );
        let transfer = stock_tab::transfer::background(&mut actions, lang, self.tab != 4);
        let count = if s.small {
            String::new()
        } else {
            format!("  ·  {}", self.history.lines.len())
        };
        let title = format!("{}{count}", tr("작업 로그"));
        line(ui, area(x, y, 141., h), title, s.body, TEXT, true);
        if !transfer {
            line(
                ui,
                area(x + 145., y, r.width() - 2. * s.pad - 2. * w - 161., h),
                self.download
                    .view()
                    .map(|v| download_view::label(v, lang))
                    .unwrap_or_else(|| tr(&self.status)),
                s.body - 1.,
                if self.progress < 0. { ERROR } else { SOFT },
                false,
            );
        }
        if button(
            ui,
            area(r.right() - s.pad - w * 2. - 6., y, w, h),
            tr("전체 복사"),
            true,
            false,
        ) {
            ui.ctx().copy_text(
                self.history
                    .lines
                    .iter()
                    .map(|l| tr(l))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        let action = area(r.right() - s.pad - w, y, w, h);
        let ctl = &self.download.prewrite;
        if let Some(phase) = ctl.active() {
            let label = if ctl.cancelled() { "중단 처리 중" } else {
                match phase {
                    prewrite::Phase::Check => "검사 중단",
                    prewrite::Phase::Wait => "대기 중단",
                    prewrite::Phase::Loader => "로더 중단",
                    prewrite::Phase::Read => "읽기 중단",
                }
            };
            let stop = ui.push_id(("prewrite", phase as u8), |ui| {
                button(ui, action, tr(label), !ctl.cancelled(), false)
            });
            if stop.inner {
                ctl.cancel(phase);
            }
        } else if button(ui, action, tr("기록 지우기"), true, false) {
            self.history.lines.clear();
        }
        let stripe = y + h + if s.small { 2. } else { 6. };
        let wide = r.width() - 2. * s.pad;
        divider(ui, x, stripe, wide);
        if self.worker.is_some() || self.download.view().is_some() {
            let ratio = self
                .download
                .view()
                .map(|v| v.ratio())
                .unwrap_or(self.progress.clamp(0., 1.));
            ui.painter()
                .rect_filled(area(x, stripe - 1., wide * ratio, 2.), 1., ACCENT);
        }
        let rows = area(
            x,
            stripe + if s.small { 2. } else { 3. },
            wide,
            log_view::rows_height(s),
        );
        self.log_view.show(ui, rows, s, &self.history, lang, tr);
        transfer
    }
}

#[test]
fn dark_colors_survive_a_light_windows_theme() {
    let ctx = egui::Context::default();
    theme(&ctx);
    for system in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
        let input = egui::RawInput {
            system_theme: Some(system),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let v = &ctx.style().visuals;
            assert!(v.dark_mode, "{system:?}");
            assert_eq!(v.widgets.inactive.weak_bg_fill, TILE);
            assert_eq!(v.widgets.inactive.bg_fill, TILE);
            assert_eq!(v.override_text_color, Some(TEXT));
        });
    }
}
