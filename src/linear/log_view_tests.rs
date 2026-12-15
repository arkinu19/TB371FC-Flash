//! Exercise the real log widget's input/output boundary, not the host clipboard.
use super::*;
use egui::{
    Context, Event, FullOutput, MouseWheelUnit, OutputCommand, PointerButton, Pos2, RawInput,
};
const VIEW_WIDTH: f32 = 570.;
fn click(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Default::default(),
    }
}
fn wheel(delta: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos2(58., 60.)),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., delta),
            modifiers: Default::default(),
        },
    ]
}
fn copies(output: &FullOutput) -> Vec<&str> {
    output
        .platform_output
        .commands
        .iter()
        .filter_map(|cmd| match cmd {
            OutputCommand::CopyText(s) => Some(s.as_str()),
            _ => None,
        })
        .collect()
}
fn visible(output: &FullOutput) -> Vec<String> {
    let item = output
        .shapes
        .iter()
        .find_map(|item| {
            let egui::Shape::Text(t) = &item.shape else {
                return None;
            };
            t.galley
                .text()
                .starts_with("[+")
                .then_some((t, item.clip_rect))
        })
        .expect("log galley");
    item.0
        .galley
        .rows
        .iter()
        .filter_map(|row| {
            let b = row.rect.translate(item.0.pos.to_vec2());
            (b.top() >= item.1.top() - 0.51 && b.bottom() <= item.1.bottom() + 0.51)
                .then(|| row.text())
        })
        .collect()
}
struct Harness {
    ctx: Context,
    view: Viewer,
    history: History,
    size: Scale,
    time: f64,
}
impl Harness {
    fn new(n: usize, small: bool) -> Self {
        let mut history = History::new();
        for i in 1..=n {
            history.push("QA", &format!("test line {i:03}"))
        }
        let size = Scale::new(if small {
            area(0., 0., 800., 424.)
        } else {
            area(0., 0., 1060., 670.)
        });
        Self {
            ctx: Context::default(),
            view: Viewer::default(),
            history,
            size,
            time: 0.,
        }
    }
    fn run(&mut self, events: Vec<Event>) -> FullOutput {
        self.time += 1. / 60.;
        self.ctx.run(
            RawInput {
                screen_rect: Some(area(0., 0., 800., 424.)),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.size.tune(ui);
                    self.view.show(
                        ui,
                        area(20., 20., VIEW_WIDTH, rows_height(self.size)),
                        self.size,
                        &self.history,
                        1,
                        &|s| {
                            if s == "전체 복사" {
                                "Copy all".into()
                            } else {
                                s.to_owned()
                            }
                        },
                    );
                });
            },
        )
    }
    fn settle(&mut self, n: usize) -> FullOutput {
        for _ in 1..n {
            let _ = self.run(vec![]);
        }
        self.run(vec![])
    }
    fn menu(&mut self, label: &str, pos: Pos2) -> FullOutput {
        self.run(vec![
            Event::PointerMoved(pos),
            click(pos, PointerButton::Secondary, true),
        ]);
        self.run(vec![click(pos, PointerButton::Secondary, false)]);
        let out = self.settle(8);
        let center = out
            .shapes
            .iter()
            .find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                (t.galley.text() == label).then_some(t.pos + t.galley.rect.center().to_vec2())
            })
            .expect("right-click menu item");
        self.run(vec![Event::PointerMoved(center)]);
        self.run(vec![click(center, PointerButton::Primary, true)]);
        self.run(vec![click(center, PointerButton::Primary, false)])
    }
}
#[test]
fn log_tail_pauses_on_wheel_and_follows_again_at_bottom() {
    for small in [true, false] {
        let mut h = Harness::new(25, small);
        let tail = visible(&h.settle(6));
        assert!(
            tail.len() >= 6 && tail.last().unwrap().ends_with("025"),
            "{tail:?}"
        );
        assert!(!h.view.reading);
        assert!(h.ctx.memory(|m| m.focused().is_none()));
        h.run(wheel(151.));
        for _ in 0..15 {
            assert!(visible(&h.run(vec![])).len() >= 6);
        }
        let prior = visible(&h.settle(80));
        assert!(h.view.reading);
        assert_ne!(prior, tail);
        h.history.push("QA", "new message");
        assert_eq!(visible(&h.settle(5)), prior);
        h.run(wheel(-600.));
        let end = visible(&h.settle(90));
        assert!(end.last().unwrap().ends_with("new message"));
        h.history.push("QA", "autofollow");
        assert!(visible(&h.settle(6))
            .last()
            .unwrap()
            .ends_with("autofollow"));
        assert!(!h.view.reading);
        assert!(h.ctx.memory(|m| m.focused().is_none()));
    }
}
#[test]
fn log_selection_copy_key_and_context_menu_are_read_only() {
    for small in [true, false] {
        let mut h = Harness::new(20, small);
        h.settle(10);
        let start = pos2(21., 40.);
        let end = pos2(250., 40. + pitch(h.size));
        h.run(vec![
            Event::PointerMoved(start),
            click(start, PointerButton::Primary, true),
        ]);
        h.run(vec![Event::PointerMoved(end)]);
        h.run(vec![click(end, PointerButton::Primary, false)]);
        let out = h.run(vec![Event::Copy]); // Ctrl+C normalized by egui-winit
        let copied = copies(&out);
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].lines().count(), 2);
        assert!(copied[0].contains("test line"));
        let out = h.menu("Copy", pos2(115., 40.));
        assert_eq!(copies(&out), copied);
        let all = h
            .history
            .lines
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let out = h.menu("Copy all", pos2(115., 75.));
        assert_eq!(copies(&out), [all.as_str()]);
        h.run(vec![
            Event::PointerMoved(start),
            click(start, PointerButton::Primary, true),
        ]);
        h.run(vec![click(start, PointerButton::Primary, false)]);
        h.run(vec![
            Event::Paste("NOT EDITABLE".into()),
            Event::Text("NO".into()),
        ]);
        h.settle(3);
        assert_eq!(h.view.text, all);
        assert_eq!(h.history.lines.len(), 20);
    }
}
#[test]
fn log_ring_rollover_and_clear_are_stable() {
    let mut h = Harness::new(500, true);
    h.settle(6);
    h.run(wheel(97.));
    let old = visible(&h.settle(80));
    h.history.push("QA", "501st");
    assert_eq!(visible(&h.settle(6)), old);
    h.menu("Latest", pos2(185., 78.));
    let tail = visible(&h.settle(6));
    assert!(tail.last().unwrap().ends_with("501st"), "{tail:?}");
    h.history.lines.clear();
    h.settle(6);
    assert!(h.view.text.is_empty());
    h.history.push("QA", "new session");
    assert_eq!(visible(&h.settle(6)).len(), 1);
}
#[test]
fn log_wrapped_event_retains_every_character() {
    let mut h = Harness::new(8, false);
    h.history.push(
        "QA",
        &format!("{}\n{}", "가나다".repeat(85), "A".repeat(1400)),
    );
    let lines = visible(&h.settle(8));
    assert!(lines.len() >= 6);
    assert_eq!(
        h.view.text,
        h.history
            .lines
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(lines.last().unwrap().ends_with('A'));
}

#[test]
fn scroll_thumb_drag_reads_older_history_and_focus_stays_in_form() {
    let mut h = Harness::new(30, true);
    let tail = visible(&h.settle(6));
    let x = 20. + VIEW_WIDTH - 5.;
    let pos = pos2(x, 20. + rows_height(h.size) - 8.);
    h.run(vec![Event::PointerMoved(pos)]);
    h.run(vec![click(pos, PointerButton::Primary, true)]);
    let older = pos2(x, 36.);
    h.run(vec![Event::PointerMoved(older)]);
    h.run(vec![click(older, PointerButton::Primary, false)]);
    let prior = visible(&h.settle(5));
    assert!(h.view.reading && prior.len() >= 6 && prior != tail);
    let mut field = String::new();
    for pass in 0..6 {
        h.time += 1. / 60.;
        h.history.push("QA", "background event");
        let _ = h.ctx.run(
            RawInput {
                screen_rect: Some(area(0., 0., 800., 424.)),
                time: Some(h.time),
                events: if pass == 4 {
                    vec![Event::Text("typed".into())]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let input = ui.text_edit_singleline(&mut field);
                    if pass == 0 {
                        input.request_focus();
                    }
                    h.view.show(
                        ui,
                        area(20., 220., VIEW_WIDTH, rows_height(h.size)),
                        h.size,
                        &h.history,
                        1,
                        &str::to_owned,
                    );
                    assert!(input.has_focus());
                });
            },
        );
    }
    assert_eq!(field, "typed");
    assert!(!h.view.text.contains("typed"));
}
