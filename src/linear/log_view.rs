//! Shared, read-only log surface. The page itself never scrolls.
use super::*;
use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat};
const COPY: [&str; 7] = [
    "복사",
    "Copy",
    "コピー",
    "复制",
    "複製",
    "Sao chép",
    "Копировать",
];
const LATEST: [&str; 7] = [
    "맨 아래로",
    "Latest",
    "末尾へ",
    "到底部",
    "至底部",
    "Cuối nhật ký",
    "В конец",
];

// One extra line at non-integral wheel offsets keeps >= 6 complete lines on screen.
pub(super) fn rows_height(s: Scale) -> f32 {
    7. * pitch(s)
}
fn pitch(s: Scale) -> f32 {
    if s.small {
        14.
    } else {
        18.
    }
}
#[derive(Default)]
pub(crate) struct Viewer {
    text: String,
    count: usize,
    dropped: u64,
    lang: usize,
    reading: bool,
    generation: u64,
}
impl Viewer {
    // Keep selection and the reader's position stable when the 500-entry ring turns
    // over. When the reader reaches the bottom we replace this bounded snapshot.
    fn refresh(&mut self, h: &History, lang: usize, tr: &Translate<'_>) {
        if self.reading && self.lang == lang && self.dropped != h.dropped && !h.lines.is_empty() {
            return;
        }
        if self.lang != lang || self.dropped != h.dropped || self.count > h.lines.len() {
            self.count = 0;
            self.text.clear();
            self.lang = lang;
            self.dropped = h.dropped;
            self.generation = self.generation.wrapping_add(1);
            self.reading = false;
        }
        for entry in h.lines.iter().skip(self.count) {
            if self.count != 0 {
                self.text.push('\n')
            }
            self.text.push_str(&tr(entry));
            self.count += 1;
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        s: Scale,
        h: &History,
        lang: usize,
        tr: &Translate<'_>,
    ) {
        self.refresh(h, lang, tr);
        let mut viewport = box_ui(ui, "activity-viewport", r);
        viewport.shrink_clip_rect(r);
        viewport.spacing_mut().item_spacing = vec2(0., 0.);
        let scroll = &mut viewport.spacing_mut().scroll;
        scroll.floating = false;
        scroll.bar_width = 8.;
        scroll.bar_inner_margin = 6.;
        scroll.bar_outer_margin = 1.;
        let ppp = viewport.ctx().pixels_per_point();
        let line_height = (pitch(s) * ppp).floor() / ppp;
        let font = FontId::proportional(if s.small { 11.5 } else { 13. });
        let mut layout = |ui: &Ui, text: &str, width: f32| {
            let mut job = LayoutJob::default();
            job.wrap.max_width = width;
            let format = |color| TextFormat {
                font_id: font.clone(),
                color,
                line_height: Some(line_height),
                ..Default::default()
            };
            for line in text.split_inclusive('\n') {
                if let Some((stamp, rest)) = line
                    .split_once("  ")
                    .filter(|(head, _)| head.starts_with("[+") && head.ends_with(']'))
                {
                    job.append(stamp, 0., format(SOFT));
                    job.append(
                        &line[stamp.len()..],
                        0.,
                        format(if rest.starts_with("ERROR") {
                            ERROR
                        } else {
                            TEXT
                        }),
                    );
                } else {
                    job.append(line, 0., format(TEXT))
                }
            }
            if text.is_empty() {
                job.append("", 0., format(TEXT));
            }
            ui.fonts(|f| f.layout_job(job))
        };
        let mut value = self.text.as_str(); // immutable TextBuffer, no inbound edits
        let mut latest = false;
        let output = egui::ScrollArea::vertical()
            .id_salt(("log-scroll", self.generation))
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, false])
            .drag_to_scroll(false)
            .stick_to_bottom(true)
            .show(&mut viewport, |ui| {
                // egui 0.31's TextEdit starts a selection on any mouse button.
                // Keep an existing selection intact when its context menu opens.
                let id = ui.make_persistent_id(("log-text", self.generation));
                let keep = ui
                    .input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
                    .then(|| {
                        egui::TextEdit::load_state(ui.ctx(), id)?
                            .cursor
                            .char_range()
                    })
                    .flatten()
                    .filter(|range| range.primary.index != range.secondary.index);
                let mut output = egui::TextEdit::multiline(&mut value)
                    .id(id)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY)
                    .font(font.clone())
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .layouter(&mut layout)
                    .show(ui);
                // Immutable logs do not need snapshots of their contents in the edit undoer.
                output.state.clear_undoer();
                if let Some(range) = keep.filter(|_| output.response.hovered()) {
                    output.state.cursor.set_char_range(Some(range));
                    output.state.clone().store(ui.ctx(), id);
                }
                let range = output
                    .state
                    .cursor
                    .char_range()
                    .map(|c| {
                        c.primary.index.min(c.secondary.index)
                            ..c.primary.index.max(c.secondary.index)
                    })
                    .filter(|r| !r.is_empty());
                output.response.context_menu(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 3.);
                    if ui
                        .add_enabled(range.is_some(), egui::Button::new(COPY[lang.min(6)]))
                        .clicked()
                    {
                        if let Some(range) = range.as_ref() {
                            ui.ctx().copy_text(
                                value.chars().skip(range.start).take(range.len()).collect(),
                            );
                        }
                        ui.close_menu();
                    }
                    if ui.button(tr("전체 복사")).clicked() {
                        ui.ctx().copy_text(
                            h.lines.iter().map(|l| tr(l)).collect::<Vec<_>>().join("\n"),
                        );
                        ui.close_menu();
                    }
                    if ui.button(LATEST[lang.min(6)]).clicked() {
                        latest = true;
                        ui.close_menu();
                    }
                });
            });
        self.reading = !latest
            && output.state.offset.y + output.inner_rect.height() < output.content_size.y - 0.5;
        if latest {
            self.generation = self.generation.wrapping_add(1);
            ui.ctx().request_repaint();
        } else if !self.reading && h.dropped != self.dropped {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
#[path = "log_view_tests.rs"]
mod tests;
