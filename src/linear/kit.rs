//! Drawing helpers. Every widget paints its own text and background colour, so
//! nothing depends on the Windows light or dark setting.
use super::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Icon {
    Check,
    Alert,
    Down,
    Tablet,
    Right,
    Left,
    Chip,
    Lock,
    Undo,
    Gear,
    Usb,
    Up,
    Cube,
    Log,
    Info,
    Save,
}

/// All icons are drawn on a 24 unit grid.
pub(crate) fn paint(p: &egui::Painter, r: Rect, icon: Icon, color: Color32, width: f32) {
    let s = r.width() / 24.;
    let at = |(x, y): (f32, f32)| pos2(r.left() + x * s, r.top() + y * s);
    let pen = Stroke::new((width * s).max(1.3), color);
    let line = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            points.iter().copied().map(at).collect(),
            pen,
        ));
    };
    let closed = |points: &[(f32, f32)]| {
        p.add(egui::Shape::closed_line(
            points.iter().copied().map(at).collect(),
            pen,
        ));
    };
    let frame = |x: f32, y: f32, w: f32, h: f32, round: f32| {
        p.rect_stroke(
            Rect::from_min_size(at((x, y)), vec2(w * s, h * s)),
            round * s,
            pen,
            StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Check => line(&[(4., 12.5), (9., 17.5), (20., 6.5)]),
        Icon::Alert => {
            closed(&[(12., 3.5), (22., 20.5), (2., 20.5)]);
            line(&[(12., 10.), (12., 15.)]);
            line(&[(12., 17.), (12., 18.6)]);
        }
        Icon::Down => {
            line(&[(12., 3.5), (12., 15.5)]);
            line(&[(7., 11.), (12., 16.), (17., 11.)]);
            line(&[(4., 20.5), (20., 20.5)]);
        }
        Icon::Save => {
            frame(3.5, 3.5, 17., 5.5, 1.);
            line(&[(5., 9.), (5., 20.5), (19., 20.5), (19., 9.)]);
            line(&[(9.5, 13.), (14.5, 13.)]);
        }
        Icon::Tablet => {
            frame(5., 2.5, 14., 19., 2.);
            line(&[(10.5, 18.5), (13.5, 18.5)]);
        }
        Icon::Right => line(&[(9., 5.), (16., 12.), (9., 19.)]),
        Icon::Left => line(&[(15., 5.), (8., 12.), (15., 19.)]),
        Icon::Chip => {
            frame(6., 6., 12., 12., 1.);
            for v in [9.5, 14.5] {
                line(&[(v, 2.5), (v, 6.)]);
                line(&[(v, 18.), (v, 21.5)]);
                line(&[(2.5, v), (6., v)]);
                line(&[(18., v), (21.5, v)]);
            }
        }
        Icon::Lock => {
            frame(4.5, 10.5, 15., 10.5, 2.);
            line(&[
                (8., 10.5),
                (8., 7.),
                (9.5, 4.2),
                (12., 3.2),
                (14.5, 4.2),
                (16., 7.),
                (16., 10.5),
            ]);
        }
        Icon::Undo => {
            line(&[(8., 4.), (4., 8.), (8., 12.)]);
            line(&[
                (4., 8.),
                (14.5, 8.),
                (18.5, 9.8),
                (20., 13.5),
                (18.5, 17.2),
                (14.5, 19.),
                (8., 19.),
            ]);
        }
        Icon::Gear => {
            line(&[(4., 7.), (13., 7.)]);
            line(&[(17., 7.), (20., 7.)]);
            line(&[(4., 17.), (7., 17.)]);
            line(&[(11., 17.), (20., 17.)]);
            p.circle_stroke(at((15., 7.)), 2. * s, pen);
            p.circle_stroke(at((9., 17.)), 2. * s, pen);
        }
        Icon::Usb => {
            line(&[(9., 2.5), (9., 7.5)]);
            line(&[(15., 2.5), (15., 7.5)]);
            closed(&[
                (6., 7.5),
                (18., 7.5),
                (18., 11.5),
                (16.2, 15.7),
                (12., 17.5),
                (7.8, 15.7),
                (6., 11.5),
            ]);
            line(&[(12., 17.5), (12., 21.5)]);
        }
        Icon::Up => {
            p.circle_stroke(at((12., 12.)), 9. * s, pen);
            line(&[(12., 16.5), (12., 8.)]);
            line(&[(8.5, 11.), (12., 7.5), (15.5, 11.)]);
        }
        Icon::Cube => {
            closed(&[
                (12., 2.8),
                (20., 7.2),
                (20., 16.8),
                (12., 21.2),
                (4., 16.8),
                (4., 7.2),
            ]);
            line(&[(4., 7.2), (12., 11.7), (20., 7.2)]);
            line(&[(12., 11.7), (12., 21.2)]);
        }
        Icon::Log => {
            line(&[(5., 6.), (19., 6.)]);
            line(&[(5., 12.), (19., 12.)]);
            line(&[(5., 18.), (14., 18.)]);
        }
        Icon::Info => {
            p.circle_stroke(at((12., 12.)), 9. * s, pen);
            line(&[(12., 11.), (12., 17.)]);
            line(&[(12., 6.5), (12., 8.1)]);
        }
    }
}

pub(crate) fn font(size: f32, bold: bool) -> FontId {
    let size = k(size);
    if bold {
        FontId::new(size, egui::FontFamily::Name("heading".into()))
    } else {
        FontId::proportional(size)
    }
}

pub(crate) fn galley(
    ui: &Ui,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
    width: f32,
) -> Arc<egui::Galley> {
    ui.painter()
        .layout(text.to_owned(), font(size, bold), color, width.max(24.))
}

pub(crate) fn text(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32, bold: bool) {
    ui.add(
        egui::Label::new(RichText::new(s).font(font(size, bold)).color(color))
            .wrap()
            .selectable(false),
    );
}

pub(crate) fn symbol(ui: &mut Ui, icon: Icon, size: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(k(size), k(size)), Sense::hover());
    paint(ui.painter(), r, icon, color, 1.9);
}

/// Page heading with one explanatory line under it.
pub(crate) fn title(ui: &mut Ui, head: &str, sub: &str) {
    text(ui, head, 25., TEXT, true);
    if !sub.is_empty() {
        text(ui, sub, 15., SOFT, false);
    }
    ui.add_space(4. + air(10.));
}

fn ring(ui: &Ui, response: &egui::Response, r: Rect, round: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            r.expand(3.),
            round + 3.,
            Stroke::new(3_f32, HOT),
            StrokeKind::Inside,
        );
    }
}
fn named(response: &egui::Response, enabled: bool, label: &str) {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
    });
}
fn hand(response: egui::Response) -> bool {
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Look {
    /// The one action that moves the job forward.
    Main,
    /// The current choice in a row of buttons.
    Picked,
    /// Any other button.
    Small,
    /// The action a waiting problem needs.
    Hot,
    /// Something is missing and has to be installed.
    Alarm,
    /// What it stands for is done. Pressing it only shows more.
    Done,
    /// Text only.
    Plain,
}

pub(crate) fn act(ui: &mut Ui, label: &str, look: Look, enabled: bool) -> bool {
    act_with(ui, None, label, look, enabled)
}

pub(crate) fn act_with(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    look: Look,
    enabled: bool,
) -> bool {
    let clear = Color32::TRANSPARENT;
    let (fill, ink, edge) = match (enabled, look) {
        (_, Look::Done) => (DONE, OK, OK),
        (false, Look::Plain) => (clear, FADED, clear),
        (false, _) => (OFF, FADED, OFF),
        (true, Look::Main | Look::Picked) => (ACCENT, BG, ACCENT),
        (true, Look::Hot) => (HOT, BG, HOT),
        (true, Look::Alarm) => (RED, TEXT, RED),
        (true, Look::Small) => (TILE, TEXT, LINE),
        (true, Look::Plain) => (clear, ACCENT, clear),
    };
    let (min, pad) = match look {
        Look::Main => (48., 24.),
        Look::Hot | Look::Small | Look::Picked | Look::Alarm | Look::Done => (44., 16.),
        Look::Plain => (36., 6.),
    };
    let (min, pad) = (k(min), k(pad));
    let lead = if icon.is_some() { k(26.) } else { 0. };
    let room = (ui.available_width() - 2. * pad - lead).clamp(60., k(380.));
    let shape = galley(ui, label, 15., ink, matches!(look, Look::Main | Look::Picked), room);
    let size = vec2(shape.size().x + lead + 2. * pad, (shape.size().y + k(18.)).max(min));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, response) = ui.allocate_exact_size(size, sense);
    named(&response, enabled, label);
    let hover = enabled && response.hovered();
    if look != Look::Plain || hover {
        let fill = match (look, hover) {
            (Look::Main | Look::Hot | Look::Picked, true) => fill.lerp_to_gamma(Color32::WHITE, 0.18),
            (Look::Alarm, true) => fill.lerp_to_gamma(Color32::BLACK, 0.18),
            (Look::Small | Look::Plain | Look::Done, true) => ACTIVE,
            _ => fill,
        };
        ui.painter()
            .rect(r, 6., fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
    }
    let mut x = r.left() + pad;
    if let Some(icon) = icon {
        let at = Rect::from_min_size(pos2(x - 2., r.center().y - k(9.)), vec2(k(18.), k(18.)));
        paint(ui.painter(), at, icon, ink, 2.);
        x += lead;
    }
    let at = pos2(x, r.center().y - shape.size().y / 2.);
    ui.painter().galley(at, shape, ink);
    ring(ui, &response, r, 6.);
    enabled && hand(response)
}

pub(crate) fn check(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let width = ui.available_width();
    let shape = galley(ui, label, 15., TEXT, false, width - k(38.));
    let size = vec2(width, (shape.size().y + 12.).max(k(34.)) + air(8.));
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    let clicked = response.clicked();
    if clicked {
        *value = !*value;
    }
    let on = *value;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label)
    });
    if response.hovered() {
        ui.painter().rect_filled(r, 6., ACTIVE);
    }
    let mark = Rect::from_min_size(pos2(r.left() + 4., r.center().y - k(10.)), vec2(k(20.), k(20.)));
    let (fill, edge) = if on { (ACCENT, ACCENT) } else { (BG, LINE) };
    ui.painter()
        .rect(mark, 4., fill, Stroke::new(2_f32, edge), StrokeKind::Inside);
    if on {
        paint(ui.painter(), mark.shrink(2.), Icon::Check, BG, 3.4);
    }
    let at = pos2(r.left() + k(36.), r.center().y - shape.size().y / 2.);
    ui.painter().galley(at, shape, TEXT);
    ring(ui, &response, r, 6.);
    clicked
}

/// A row of equally wide choices, one of them open. Returns the one pressed.
pub(crate) fn tabs(ui: &mut Ui, names: &[&str], open: usize) -> Option<usize> {
    let size = vec2(ui.available_width(), k(44.) + air(8.));
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect(all, 8., PANEL, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
    let width = all.width() / names.len() as f32;
    let mut pressed = None;
    for (i, name) in names.iter().enumerate() {
        let left = all.left() + width * i as f32;
        let r = Rect::from_min_size(pos2(left, all.top()), vec2(width, all.height())).shrink(4.);
        let response = ui.interact(r, ui.id().with(("tab", i)), Sense::click());
        let on = i == open;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, *name)
        });
        if on {
            ui.painter()
                .rect(r, 6., ACTIVE, Stroke::new(2_f32, ACCENT), StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_filled(r, 6., ACTIVE);
        }
        let ink = if on { TEXT } else { SOFT };
        let shape = galley(ui, name, 16., ink, on, r.width() - 16.);
        let at = r.center() - shape.size() / 2.;
        ui.painter().galley(at, shape, ink);
        ring(ui, &response, r, 6.);
        if hand(response) && !on {
            pressed = Some(i);
        }
    }
    pressed
}

pub(crate) fn option_row(
    ui: &mut Ui,
    selected: bool,
    head: &str,
    sub: &str,
    right: &str,
    enabled: bool,
) -> bool {
    let width = ui.available_width();
    let ink = if enabled { TEXT } else { FADED };
    let second = if enabled { SOFT } else { FADED };
    let end = galley(ui, right, 14., second, false, k(120.));
    let end_width = if right.is_empty() {
        0.
    } else {
        end.size().x + 16.
    };
    let room = width - k(48.) - 20. - end_width;
    let head_shape = galley(ui, head, 16., ink, true, room);
    let sub_shape = galley(ui, sub, 14., second, false, room);
    let inner = if sub.is_empty() {
        head_shape.size().y
    } else {
        head_shape.size().y + sub_shape.size().y + 3.
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, response) = ui.allocate_exact_size(vec2(width, (inner + 16.).max(k(58.)) + air(26.)), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, head)
    });
    let (fill, edge, thick) = if selected {
        (ACTIVE, ACCENT, 2_f32)
    } else if enabled && response.hovered() {
        (ACTIVE, LINE, 1_f32)
    } else {
        (PANEL, EDGE, 1_f32)
    };
    ui.painter()
        .rect(r, 8., fill, Stroke::new(thick, edge), StrokeKind::Inside);
    let dot = pos2(r.left() + k(26.), r.center().y);
    let edge = if selected { ACCENT } else { LINE };
    ui.painter().circle_stroke(dot, k(9.), Stroke::new(2_f32, edge));
    if selected {
        ui.painter().circle_filled(dot, k(5.), ACCENT);
    }
    let x = r.left() + k(48.);
    let y = r.center().y - inner / 2.;
    let below = y + head_shape.size().y + 3.;
    ui.painter().galley(pos2(x, y), head_shape, ink);
    if !sub.is_empty() {
        ui.painter().galley(pos2(x, below), sub_shape, second);
    }
    if !right.is_empty() {
        let at = pos2(r.right() - 18. - end.size().x, r.center().y - end.size().y / 2.);
        ui.painter().galley(at, end, second);
    }
    ring(ui, &response, r, 8.);
    enabled && response.clicked()
}

pub(crate) fn bar(ui: &mut Ui, ratio: f32, height: f32) {
    let height = k(height);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let round = height / 2.;
    ui.painter().rect_filled(r, round, EDGE);
    let ratio = if ratio.is_finite() {
        ratio.clamp(0., 1.)
    } else {
        0.
    };
    if ratio > 0. {
        let width = (r.width() * ratio).max(height).min(r.width());
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(width, height)),
            round,
            ACCENT,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tone {
    Info,
    Warn,
    Bad,
    Good,
}

/// A boxed message. An empty head or body is left out.
pub(crate) fn notice(ui: &mut Ui, tone: Tone, head: &str, body: &str) {
    let (fill, ink, mark, icon) = match tone {
        Tone::Info => (PANEL, TEXT, ACCENT, Icon::Info),
        Tone::Warn => (WARN_FILL, WARN, HOT, Icon::Alert),
        Tone::Bad => (BAD_FILL, BAD, ERROR, Icon::Alert),
        Tone::Good => (GOOD_FILL, TEXT, OK, Icon::Check),
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(16, (9. + air(8.)) as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                symbol(ui, icon, 22., mark);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.;
                    if !head.is_empty() {
                        text(ui, head, 15., ink, true);
                    }
                    if !body.is_empty() {
                        text(ui, body, 15., ink, false);
                    }
                });
            });
        });
    ui.add_space(2.);
}

pub(crate) fn boxed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let result = egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(18, (9. + air(8.)) as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.add_space(4.);
    result.inner
}

/// Name on the left, value on the right. Both wrap.
pub(crate) fn pair(ui: &mut Ui, name: &str, value: &str) {
    let width = ui.available_width();
    let left = galley(ui, name, 14., SOFT, false, width * 0.42);
    let right = galley(ui, value, 15., TEXT, true, width * 0.54);
    let height = left.size().y.max(right.size().y) + 10. + air(8.);
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let middle = r.center().y;
    let at = pos2(r.left(), middle - left.size().y / 2.);
    ui.painter().galley(at, left, SOFT);
    let at = pos2(r.right() - right.size().x, middle - right.size().y / 2.);
    ui.painter().galley(at, right, TEXT);
}

pub(crate) struct Card<'a> {
    pub icon: Icon,
    pub tag: &'a str,
    pub tag_color: Color32,
    pub head: &'a str,
    pub body: &'a str,
    pub foot: &'a str,
}
impl Card<'_> {
    const PAD: f32 = 14.;
    fn parts(&self, ui: &Ui, width: f32) -> [Arc<egui::Galley>; 4] {
        let room = width - 2. * Self::PAD;
        [
            galley(ui, self.tag, 13., self.tag_color, true, room - 44.),
            galley(ui, self.head, 21., TEXT, true, room),
            galley(ui, self.body, 14., SOFT, false, room),
            galley(ui, self.foot, 13., SOFT, false, room - 24.),
        ]
    }
    pub fn height(&self, ui: &Ui, width: f32) -> f32 {
        let [tag, head, body, foot] = self.parts(ui, width);
        let words = head.size().y + 4. + body.size().y + 8. + foot.size().y.max(17.);
        (2. * Self::PAD + tag.size().y.max(30.) + 8. + words).max(142.) + air(44.)
    }
    pub fn show(&self, ui: &mut Ui, width: f32, height: f32) -> bool {
        let [tag, head, body, foot] = self.parts(ui, width);
        let (r, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        named(&response, true, self.head);
        let (fill, edge) = if response.hovered() {
            (ACTIVE, ACCENT)
        } else {
            (PANEL, EDGE)
        };
        ui.painter()
            .rect(r, 10., fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
        let inner = r.shrink(Self::PAD);
        let mark = Rect::from_min_size(inner.min, vec2(30., 30.));
        paint(ui.painter(), mark, self.icon, ACCENT, 1.6);
        let y = inner.top() + tag.size().y.max(30.) + 8.;
        let below = y + head.size().y + 4.;
        let lift = (30. - tag.size().y).max(0.) / 2.;
        let at = pos2(inner.right() - tag.size().x, inner.top() + lift);
        ui.painter().galley(at, tag, self.tag_color);
        ui.painter().galley(pos2(inner.left(), y), head, TEXT);
        ui.painter().galley(pos2(inner.left(), below), body, SOFT);
        let at = pos2(inner.left(), inner.bottom() - foot.size().y);
        ui.painter().galley(at, foot, SOFT);
        let at = pos2(inner.right() - 16., inner.bottom() - 17.);
        let arrow = Rect::from_min_size(at, vec2(16., 16.));
        paint(ui.painter(), arrow, Icon::Right, ACCENT, 2.4);
        ring(ui, &response, r, 10.);
        hand(response)
    }
}

pub(crate) fn entry_height(ui: &Ui, width: f32, head: &str, body: &str) -> f32 {
    let room = width - 58. - 48.;
    let head = galley(ui, head, 16., TEXT, true, room).size().y;
    let body = galley(ui, body, 14., SOFT, false, room).size().y;
    (head + 3. + body + 16.).max(58.) + air(24.)
}
/// A smaller entry under the cards.
pub(crate) fn entry(
    ui: &mut Ui,
    size: egui::Vec2,
    icon: Icon,
    color: Color32,
    head: &str,
    body: &str,
) -> bool {
    let room = size.x - 58. - 48.;
    let head_shape = galley(ui, head, 16., TEXT, true, room);
    let body_shape = galley(ui, body, 14., SOFT, false, room);
    let inner = head_shape.size().y + 3. + body_shape.size().y;
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    named(&response, true, head);
    let (fill, edge) = if response.hovered() {
        (ACTIVE, ACCENT)
    } else {
        (PANEL, EDGE)
    };
    ui.painter()
        .rect(r, 8., fill, Stroke::new(1_f32, edge), StrokeKind::Inside);
    let mark = Rect::from_center_size(pos2(r.left() + 30., r.center().y), vec2(22., 22.));
    paint(ui.painter(), mark, icon, color, 1.8);
    let y = r.center().y - inner / 2.;
    let below = y + head_shape.size().y + 3.;
    ui.painter().galley(pos2(r.left() + 58., y), head_shape, TEXT);
    ui.painter().galley(pos2(r.left() + 58., below), body_shape, SOFT);
    let mark = Rect::from_center_size(pos2(r.right() - 24., r.center().y), vec2(16., 16.));
    paint(ui.painter(), mark, Icon::Right, ACCENT, 2.4);
    ring(ui, &response, r, 8.);
    hand(response)
}

/// The state is shown by shape as well as colour: number, filled number, tick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mark {
    Todo,
    Now,
    Done,
    Bad,
}
pub(crate) fn dot(ui: &Ui, at: egui::Pos2, number: usize, mark: Mark, radius: f32) {
    let (fill, ink, edge) = match mark {
        Mark::Todo => (BG, SOFT, LINE),
        Mark::Now => (HOT, BG, HOT),
        Mark::Done => (GOOD_FILL, OK, OK),
        Mark::Bad => (BAD_FILL, ERROR, ERROR),
    };
    ui.painter()
        .circle(at, radius, fill, Stroke::new(1.5_f32, edge));
    let inside = Rect::from_center_size(at, vec2(radius * 1.05, radius * 1.05));
    match mark {
        Mark::Done => paint(ui.painter(), inside, Icon::Check, ink, 3.2),
        Mark::Bad => {
            for (a, b) in [
                (inside.left_top(), inside.right_bottom()),
                (inside.right_top(), inside.left_bottom()),
            ] {
                let mid = inside.center();
                ui.painter().line_segment(
                    [mid + (a - mid) * 0.7, mid + (b - mid) * 0.7],
                    Stroke::new(2.2_f32, ink),
                );
            }
        }
        _ => {
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                number.to_string(),
                font(radius * 0.95 / scale(), true),
                ink,
            );
        }
    }
}
pub(crate) fn instruction(ui: &mut Ui, number: usize, mark: Mark, head: &str, body: &str) {
    let width = ui.available_width();
    let ink = if mark == Mark::Now { HOT } else { TEXT };
    let head_shape = galley(ui, head, 17., ink, true, width - k(50.));
    let body_shape = galley(ui, body, 14., SOFT, false, width - k(50.));
    let height = (head_shape.size().y + 3. + body_shape.size().y).max(k(32.)) + 12. + air(8.);
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    dot(ui, pos2(r.left() + k(17.), r.top() + k(19.)), number, mark, k(15.));
    let y = r.top() + 5.;
    let below = y + head_shape.size().y + 3.;
    ui.painter().galley(pos2(r.left() + k(46.), y), head_shape, ink);
    ui.painter().galley(pos2(r.left() + k(46.), below), body_shape, SOFT);
}

/// Every dialog uses the same dark window, whatever the system theme is.
/// Returns true when the person pressed Escape or clicked outside.
pub(crate) fn dialog<R>(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (bool, R) {
    let width = width.min(ctx.screen_rect().width() - 96.);
    let shown = egui::Modal::new(egui::Id::new(id.to_owned()))
        .backdrop_color(Color32::from_black_alpha(170))
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1_f32, LINE))
                .corner_radius(10)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(10., 8.);
            add(ui)
        });
    (shown.should_close(), shown.inner)
}

thread_local! {
    /// How much of the free room the page being drawn may use: 0 is tight, 1 is
    /// large. Only `fill_page` changes it, everything outside a page stays at 0.
    static AIR: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}
fn scale() -> f32 {
    1. + 0.28 * AIR.get()
}
/// A length that grows with the words of the page.
pub(crate) fn k(v: f32) -> f32 {
    v * scale()
}
/// Extra height, all of it only when there is plenty of room.
pub(crate) fn air(v: f32) -> f32 {
    v * AIR.get()
}

#[derive(Clone, Copy, Default)]
struct Fit {
    air: f32,
    height: f32,
    room: f32,
    /// The largest value known to fit and the smallest known not to.
    fits: Option<f32>,
    over: Option<f32>,
    tries: u8,
    settled: bool,
}
impl Fit {
    /// Take the height drawn with `air` and choose the value for the next frame.
    fn next(mut self, height: f32, room: f32) -> Self {
        let moved = (room - self.room).abs() > 0.5;
        if self.settled && !moved && (height - self.height).abs() <= 0.5 {
            return self;
        }
        if self.settled || moved {
            (self.fits, self.over, self.tries, self.settled) = (None, None, 0, false);
        }
        (self.height, self.room) = (height, room);
        self.tries += 1;
        let blank = room - height;
        if blank >= 0. {
            self.fits = Some(self.fits.map_or(self.air, |v| v.max(self.air)));
        } else {
            self.over = Some(self.over.map_or(self.air, |v| v.min(self.air)));
        }
        let end = if blank >= 0. { self.air >= 1. || blank < 10. } else { self.air <= 0. };
        if end || (self.tries > 10 && blank >= 0.) || self.tries > 20 {
            self.settled = true;
            return self;
        }
        let (low, high) = (self.fits.unwrap_or(0.), self.over.unwrap_or(1.));
        if self.tries > 9 || (self.fits.is_some() && self.over.is_some() && high - low < 0.01) {
            // The best one that fits. Its height is read once more when it is drawn.
            self.air = low;
            self.tries = self.tries.max(10);
            return self;
        }
        // Most pages grow by about three quarters of their height from 0 to 1.
        let guess = self.air + (blank - 5.) / (height * 0.75).max(80.);
        let inside = |v: f32| {
            (v > low || (self.fits.is_none() && v >= low))
                && (v < high || (self.over.is_none() && v <= high))
        };
        let guess = guess.clamp(0., 1.);
        self.air = if self.tries < 6 && inside(guess) { guess } else { (low + high) / 2. };
        self
    }
}
/// Draws a page so that it uses the room it has. It scrolls only when the
/// tightest layout is still too tall.
pub(crate) fn fill_page<R>(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.id().with(("fill", id));
    let fit: Fit = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let bars = if fit.settled && fit.height > fit.room {
        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
    } else {
        egui::scroll_area::ScrollBarVisibility::AlwaysHidden
    };
    AIR.set(fit.air);
    ROOM.set(ui.available_height());
    let out = egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(bars)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8. + air(8.);
            add(ui)
        });
    AIR.set(0.);
    let (height, room) = (out.content_size.y, out.inner_rect.height());
    fits(height, room);
    let next = fit.next(height, room);
    if !next.settled {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(id, next));
    out.inner
}

#[cfg(test)]
thread_local! {
    /// How far the last drawn screen runs past its room.
    pub(crate) static OVER: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}
thread_local! {
    static ROOM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}
/// The height still free under the cursor of a page. Only for the page itself.
pub(crate) fn rest(ui: &Ui) -> f32 {
    ROOM.get() - (ui.cursor().top() - ui.min_rect().top())
}
/// Every screen should fit without scrolling. The render tests read this.
pub(crate) fn fits(_content: f32, _room: f32) {
    #[cfg(test)]
    OVER.set(OVER.get().max(_content - _room));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_settles_on_the_room_it_has() {
        // Heights grow in a line, with a step where a line of words wraps.
        let height = |air: f32, base: f32, grow: f32| {
            base + grow * air + if air > 0.6 { 40. } else { 0. }
        };
        for base in [60., 200., 380., 400., 505., 520.] {
            for grow in [5., 90., 180., 260., 700.] {
                let mut fit = Fit::default();
                for _ in 0..16 {
                    fit = fit.next(height(fit.air, base, grow), 510.);
                }
                assert!(fit.settled, "{base} {grow}");
                let h = height(fit.air, base, grow);
                assert!(h <= 510. || fit.air == 0., "{base} {grow} {h}");
                assert!(h > 460. || fit.air >= 0.59, "{base} {grow} {h} {}", fit.air);
                // It stays there, and starts again when the words change.
                assert_eq!(fit.next(h, 510.).air, fit.air);
                let again = fit.next(h + 60., 510.);
                assert!(!again.settled || fit.air == 0. || h + 60. <= 510.);
            }
        }
    }
}
