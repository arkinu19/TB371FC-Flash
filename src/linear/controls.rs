use super::*;
pub(super) const CONSENT: &str =
    "TB371FC 한 대만 연결했고 설치 조건과 데이터 삭제 가능성을 확인했습니다.";
fn section(ui: &mut Ui, r: Rect, id: &str, s: Scale, busy: bool) -> Ui {
    panel(ui, r);
    let mut body = box_ui(ui, id, r.shrink(s.pad));
    if busy {
        body.disable();
    }
    body
}
fn caption(ui: &mut Ui, n: &str, t: String, s: Scale) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(n).size(s.body).color(ACCENT));
        ui.label(RichText::new(t).size(s.title).strong());
    });
}
impl App {
    pub(super) fn boot(&mut self, ui: &mut Ui, r: Rect, s: Scale, tr: &Translate<'_>, busy: bool) {
        use crate::sn::Message as Msg;
        let lang = self.language;
        let text = |m: Msg| m.label(lang);
        let bottom = if s.small { 62. } else { 96. };
        let width = ((r.width() - s.gap) * 0.46).round();
        let h = r.height() - s.gap - bottom;
        let mut left = section(
            ui,
            area(r.left(), r.top(), width, h),
            "boot-instructions",
            s,
            busy,
        );
        let mut right = section(
            ui,
            area(
                r.left() + width + s.gap,
                r.top(),
                r.width() - width - s.gap,
                h,
            ),
            "boot-choices",
            s,
            busy,
        );
        if s.small {
            right.spacing_mut().item_spacing.y = 2.;
        }
        if !s.small {
            caption(&mut right, "02", tr("부트로더 잠금 상태 변경"), s);
        }
        right.horizontal_wrapped(|ui| {
            let mut next = self.lock_choice;
            ui.radio_value(&mut next, 5, tr("언락  ·  잠금 해제"));
            ui.radio_value(&mut next, 4, tr("리락  ·  잠금"));
            if next != self.lock_choice {
                self.lock_choice = next;
                self.sn = Default::default();
                self.link = None;
                self.clear_consent();
            }
        });
        caption(&mut left, "01", tr("기기 연결"), s);
        left.label(tr(
            "OEM 잠금 해제를 허용하고 USB 디버깅을 승인한 뒤 Fastboot로 진입하세요.",
        ));
        if left
            .add_sized(
                [left.available_width(), s.row],
                Button::new(tr("Fastboot로 재부팅")),
            )
            .clicked()
        {
            self.start(3)
        }
        let unlocking = self.lock_choice == 5;
        if unlocking {
            left.colored_label(WARN, text(Msg::Backup));
            if !s.small {
                left.colored_label(SOFT, text(Msg::Policy));
            }
            right.hyperlink_to(
                RichText::new("Lenovo  /  www.zui.com/iunlock")
                    .color(ACCENT)
                    .underline(),
                sn::PORTAL,
            );
            right.label(text(Msg::Guide));
            right.label(text(Msg::Request));
            if !s.small {
                right.add_space(5.);
            }
            right.horizontal(|ui| {
                if ui.button(text(Msg::Choose)).clicked() {
                    self.clear_consent();
                    self.sn.choose();
                    if self.sn.status() == Msg::BadFile {
                        self.history.push("Lenovo", text(Msg::BadFile));
                    }
                }
                let (status, color) = match self.sn.status() {
                    Msg::Ready => (Msg::Ready, ACCENT),
                    Msg::BadFile => (Msg::Retry, ERROR),
                    _ => (Msg::Missing, SOFT),
                };
                ui.colored_label(color, text(status))
                    .on_hover_text(text(Msg::Verify));
            });
            if !s.small {
                right.colored_label(SOFT, text(Msg::Verify));
            }
        } else {
            left.colored_label(WARN,tr("기기 모델과 잠금 상태를 확인하세요. 잠금 상태를 변경하면 데이터가 초기화됩니다."));
            right.colored_label(WARN,tr("리락은 잠금 부팅이 검증된 서명과 proinfo 파티션이 필요합니다. 호환되지 않으면 부팅이 차단될 수 있습니다."));
            right.label(tr(
                "R5 전체 설치 후에는 초기 설정을 마치고 이 화면에서 별도로 리락하세요.",
            ));
        }
        let mut lower = section(
            ui,
            area(r.left(), r.bottom() - bottom, r.width(), bottom),
            "boot-authorization",
            s,
            busy,
        );
        if unlocking && self.sn.status() != Msg::Ready {
            lower.disable();
        }
        lower.checkbox(&mut self.ack, tr(CONSENT));
        let word = if self.lock_choice == 4 {
            "LOCK"
        } else {
            "UNLOCK"
        };
        lower.horizontal(|ui| {
            ui.label(tr("확인 입력"));
            ui.colored_label(ACCENT, word);
            ui.add_sized(
                [(ui.available_width() - 226.).max(90.), s.row],
                egui::TextEdit::singleline(&mut self.confirm).vertical_align(Align::Center),
            );
            let ready = if unlocking {
                self.sn.consent(self.ack, &self.confirm)
            } else {
                self.ack && self.confirm.trim() == word && self.lock_choice == 4
            };
            if ui
                .add_enabled(
                    ready,
                    Button::new(tr(if self.lock_choice == 4 {
                        "리락 실행"
                    } else {
                        "언락 실행"
                    }))
                    .min_size(vec2(ui.available_width(), s.row)),
                )
                .clicked()
            {
                self.start(self.lock_choice)
            }
        });
    }
}
