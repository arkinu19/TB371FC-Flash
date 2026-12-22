use super::*;

// Retain all warning text even when an older external languages.txt is installed.
pub(super) struct Labels {
    pub backup: &'static str,
    pub root: &'static str,
    pub title: &'static str,
    risk: &'static str,
    advice: &'static str,
    confirmed: &'static str,
    cancel: &'static str,
    next: &'static str,
}

pub(super) fn labels(lang: usize) -> Labels {
    static ROWS: std::sync::OnceLock<std::collections::HashMap<&'static str, &'static str>> =
        std::sync::OnceLock::new();
    let table = ROWS.get_or_init(|| {
        include_str!("languages.txt")
            .lines()
            .filter_map(|line| line.split_once('|'))
            .collect()
    });
    let word = |key: &'static str| -> &'static str {
        if lang == 0 {
            return key;
        }
        table
            .get(key)
            .and_then(|row| row.split('|').nth(if lang < 7 { lang - 1 } else { 0 }))
            .unwrap_or(key)
    };
    Labels {
        backup: word("백업 필수"),
        root: word("비루팅 전환"),
        title: word("강제 업데이트"),
        risk: word("실기기에서 검증하지 않았습니다. 시스템이 손상되어 부팅되지 않거나 개인 데이터가 사라질 수 있습니다."),
        advice: word("시스템과 커널을 덮어쓰며 루팅이 해제됩니다. 먼저 중요한 자료를 PC 등 다른 곳에 백업하세요."),
        confirmed: word("백업을 완료했고 위험을 이해했습니다."),
        cancel: word("취소"),
        next: word("패키지 목록 보기"),
    }
}

impl App {
    pub(super) fn can_force49(&self) -> bool {
        self.worker.is_none()
            && self.download.view().is_none()
            && !self.review
            && self.link.is_none()
            && !self.manual_scan
    }

    pub(super) fn show_force_warning(&mut self, ctx: &egui::Context, lang: usize, opening: bool) {
        let text = labels(lang);
        let mut cancel = false;
        let mut proceed = false;
        let result = egui::Modal::new(egui::Id::new("force49-warning")).show(ctx, |ui| {
            ui.set_width(480.);
            ui.spacing_mut().item_spacing.y = 10.;
            ui.heading(format!("R12 + #49 EDL · {}", text.title));
            ui.colored_label(
                Color32::from_rgb(255, 148, 137),
                RichText::new(text.risk).strong(),
            );
            ui.label(text.advice);
            ui.separator();
            ui.checkbox(&mut self.force_backup, text.confirmed);
            ui.horizontal(|ui| {
                let back = ui.add_sized([112., 32.], egui::Button::new(text.cancel));
                if opening {
                    back.request_focus();
                }
                cancel = back.clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    proceed = ui
                        .add_enabled(
                            !opening && self.force_backup && self.can_force49(),
                            egui::Button::new(text.next).min_size(egui::vec2(170., 32.)),
                        )
                        .clicked();
                });
            });
        });
        if cancel || result.should_close() {
            self.force_warning = false;
            self.force_backup = false;
        } else if proceed && self.force_backup && self.can_force49() {
            self.force_warning = false;
            self.force_backup = false;
            self.open_force_list();
        }
    }
}

#[test]
fn force49_warning_in_all_languages() {
    let mut warnings = std::collections::HashSet::new();
    for lang in 0..7 {
        let t = labels(lang);
        assert!(warnings.insert(t.risk));
        assert_ne!(t.cancel, t.next);
        assert!([
            t.title,
            t.risk,
            t.advice,
            t.confirmed,
            t.cancel,
            t.next,
            t.backup,
            t.root
        ]
        .iter()
        .all(|s| !s.is_empty()));
    }
    assert_eq!(labels(7).risk, labels(1).risk);
}
