//! Colours and the frame around every screen. The look is always the same dark
//! one: Windows light or dark mode only changes the title bar.
use super::*;
use egui::{pos2, vec2, Align, Align2, FontId, Layout, Margin, Rect, Sense, Stroke, StrokeKind, Ui};
mod copy;
mod dialogs;
mod flow;
mod guide;
pub(crate) mod kit;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod render_tests;
#[cfg(test)]
thread_local! {
    /// Jobs a test has started. They are never run there.
    pub(super) static STARTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
mod steps;
pub(crate) mod words;
pub(crate) use flow::{Flow, Job};
pub(crate) use words::f as fill;

pub(crate) const BG: Color32 = Color32::from_rgb(0x17, 0x18, 0x1B);
const RAIL: Color32 = Color32::from_rgb(0x1D, 0x1F, 0x23);
pub(crate) const PANEL: Color32 = Color32::from_rgb(0x22, 0x24, 0x29);
const TILE: Color32 = Color32::from_rgb(0x2A, 0x2D, 0x34);
const ACTIVE: Color32 = Color32::from_rgb(0x2C, 0x2F, 0x37);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF3, 0xF6);
pub(crate) const SOFT: Color32 = Color32::from_rgb(0xB4, 0xB8, 0xC3);
const ACCENT: Color32 = Color32::from_rgb(0xA9, 0xB6, 0xFF);
const EDGE: Color32 = Color32::from_rgb(0x3A, 0x3D, 0x46);
const LINE: Color32 = Color32::from_rgb(0x7C, 0x80, 0x90);
pub(crate) const HOT: Color32 = Color32::from_rgb(0xFF, 0xC2, 0x4D);
pub(crate) const ERROR: Color32 = Color32::from_rgb(0xFF, 0x9C, 0x91);
/// Behind white words, so darker than `ERROR`.
const RED: Color32 = Color32::from_rgb(0xC6, 0x28, 0x28);
const DONE: Color32 = Color32::from_rgb(0x1E, 0x33, 0x27);
const OK: Color32 = Color32::from_rgb(0x7F, 0xE1, 0x9A);
const WARN_FILL: Color32 = Color32::from_rgb(0x3B, 0x2F, 0x18);
const WARN: Color32 = Color32::from_rgb(0xFF, 0xE2, 0xAE);
const BAD_FILL: Color32 = Color32::from_rgb(0x3A, 0x23, 0x21);
const BAD: Color32 = Color32::from_rgb(0xFF, 0xD3, 0xCD);
const GOOD_FILL: Color32 = Color32::from_rgb(0x1E, 0x32, 0x26);
const OFF: Color32 = Color32::from_rgb(0x33, 0x36, 0x3F);
const FADED: Color32 = Color32::from_rgb(0xA6, 0xAB, 0xB8);

pub(super) type Translate<'a> = dyn Fn(&str) -> String + 'a;

pub(super) fn theme(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.faint_bg_color = TILE;
    v.extreme_bg_color = BG;
    v.code_bg_color = TILE;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = HOT;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = Color32::from_rgb(0x43, 0x4D, 0x86);
    v.selection.stroke = Stroke::new(1_f32, TEXT);
    v.window_stroke = Stroke::new(1_f32, LINE);
    for (state, fill, edge) in [
        (&mut v.widgets.noninteractive, PANEL, EDGE),
        (&mut v.widgets.inactive, TILE, LINE),
        (&mut v.widgets.hovered, ACTIVE, ACCENT),
        (&mut v.widgets.active, ACTIVE, ACCENT),
        (&mut v.widgets.open, ACTIVE, ACCENT),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1_f32, edge);
        state.fg_stroke = Stroke::new(1.5_f32, TEXT);
        state.corner_radius = egui::CornerRadius::same(6);
        state.expansion = 0.;
    }
    ctx.set_theme(egui::Theme::Dark);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.set_visuals_of(theme, v.clone());
        ctx.style_mut_of(theme, |style| {
            style.interaction.selectable_labels = false;
            style.spacing.item_spacing = vec2(10., 8.);
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            style.spacing.scroll.bar_width = 9.;
        });
    }
}

/// The size every screen is laid out for, and the smallest window.
pub(super) const DESIGN: [f32; 2] = [1060., 670.];
pub(super) const SMALLEST: [f32; 2] = [900., 570.];
pub(super) fn fit(window: egui::Vec2) -> f32 {
    (window.x / DESIGN[0]).min(window.y / DESIGN[1]).clamp(0.5, 2.2)
}

impl App {
    /// Nothing is running and no other dialog is open.
    pub(super) fn can_update(&self, _: &egui::Context) -> bool {
        self.can_force49() && self.port_prompt.is_none() && !self.flow.busy_with_dialog()
    }
    pub(super) fn clear_consent(&mut self) {
        self.ack = false;
        self.kernel_base = None;
        self.base_hint = None;
        self.confirm.clear();
        self.review = false;
        self.flow.checks.clear();
    }
    /// A small window shows the same picture smaller, so nothing has to scroll,
    /// and a large one shows it larger.
    pub(super) fn fit_window(ctx: &egui::Context) {
        let zoom = fit(ctx.screen_rect().size() * ctx.zoom_factor());
        if (zoom - ctx.zoom_factor()).abs() > 0.002 {
            ctx.set_zoom_factor(zoom);
        }
    }
    pub(super) fn workspace(&mut self, ctx: &egui::Context, tr: &Translate<'_>, lang: usize) {
        self.flow_tick(ctx, lang);
        let screen = ctx.screen_rect();
        let narrow = screen.width() <= 820.;
        let side = if narrow { 18 } else { 28 };
        let tall = screen.height() >= 520.;
        let fill = |color, x, y| {
            egui::Frame::new()
                .fill(color)
                .inner_margin(Margin::symmetric(x, y))
        };
        egui::TopBottomPanel::top("state")
            .show_separator_line(false)
            .frame(fill(RAIL, side, if tall { 12 } else { 6 }))
            .show(ctx, |ui| self.state_line(ui, tr, lang));
        if self.flow.goal.is_some() {
            if narrow {
                egui::TopBottomPanel::top("steps")
                    .show_separator_line(false)
                    .frame(fill(BG, side, 6))
                    .show(ctx, |ui| self.rail(ui, lang, true));
            } else {
                egui::SidePanel::left("steps")
                    .exact_width(232.)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(fill(RAIL, 16, 16))
                    .show(ctx, |ui| self.rail(ui, lang, false));
            }
        }
        egui::CentralPanel::default()
            .frame(fill(BG, side, if tall { 14 } else { 8 }))
            .show(ctx, |ui| {
                if self.flow.goal.is_some() {
                    self.step(ui, tr, lang)
                } else {
                    self.first_screen(ui, lang)
                }
            });
        self.show_dialogs(ctx, tr, lang);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                let style = ctx.style();
                assert!(style.visuals.dark_mode);
                assert_eq!(style.visuals.widgets.inactive.bg_fill, TILE);
                assert_eq!(style.visuals.widgets.inactive.weak_bg_fill, TILE);
                assert_eq!(style.visuals.override_text_color, Some(TEXT));
            });
        }
    }
}
