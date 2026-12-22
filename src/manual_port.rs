//! An EDL device found without an Android USB binding is never accepted silently.
use super::*;
use std::time::Instant;

const TITLE: &str = "수동 9008 연결 확인";
const CANCEL: &str = "9008 연결 확인 취소 또는 시간 초과 · 전송하지 않았습니다.";
const WINDOW: Duration = Duration::from_secs(30);

pub struct Prompt {
    cleanup_ack: bool,
    force_write: bool,
    port: String,
    expires: Instant,
    answer: Sender<bool>,
}

impl Prompt {
    pub fn display(&mut self, ctx: &egui::Context, tr: &dyn Fn(&str) -> String) -> bool {
        let remaining = self.expires.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return true;
        }
        let mut decision = None;
        let result=egui::Modal::new(egui::Id::new("manual-edl-port")).show(ctx,|ui|{
            ui.set_width(435.);
            ui.spacing_mut().item_spacing.y=9.;
            if self.port.is_empty() {
                ui.heading("R12 · OTA");
                ui.colored_label(Color32::from_rgb(255,199,132),tr("이전 ROM이 표시될 때만 진행하세요. 모든 기존 OTA 패치가 제거됩니다. 설치와 복원을 끝내고 대기 ZIP을 옮긴 뒤 잠금을 해제하세요. R12 또는 Unknown만 표시되면 닫으세요."));
                ui.checkbox(&mut self.cleanup_ack,tr("이전 ROM 표시를 확인했고 OTA 패치 제거에 동의합니다."));
            } else if self.force_write {
                ui.heading(tr("강제 업데이트 기록 확인"));
                ui.label(tr("원본 파티션은 자동 백업되지 않습니다."));
                ui.colored_label(Color32::from_rgb(255,199,132),tr("실기 미검증 · 시스템 손상과 데이터 손실 위험이 있습니다. 백업 후 진행하세요. 비루팅 #49로 변경됩니다."));
            } else {
                ui.heading(format!("{} · {}",tr(TITLE),self.port));
                ui.colored_label(Color32::from_rgb(255,199,132),tr("수동 9008에서는 모델을 자동 확인할 수 없습니다. 다른 기기를 분리하고 TB371FC인지 확인하세요."));
            }
            ui.separator();
            ui.horizontal(|ui|{
                if ui.button(tr("닫기")).clicked(){decision=Some(false);}
                ui.label(format!("{} s",remaining.as_secs()+1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if self.port.is_empty() {
                        if ui.add_enabled(self.cleanup_ack,egui::Button::new(tr("이전 OTA 패치 제거 및 재부팅"))).clicked(){decision=Some(true);}
                    } else if ui.button(format!("{} · {}",self.port,tr("EDL 플래싱 시작"))).clicked(){decision=Some(true);}
                });
            });
        });
        if result.should_close() {
            decision = Some(false)
        }
        if let Some(proceed) = decision {
            let _ = self.answer.send(proceed);
            return true;
        }
        false
    }
}

pub fn preview() -> Prompt {
    Prompt {
        cleanup_ack: false,
        force_write: false,
        port: "COM7".to_owned(),
        expires: Instant::now() + WINDOW,
        answer: mpsc::channel().0,
    }
}

fn wait_for_answer(
    rx: Receiver<bool>,
    expires: Instant,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<()> {
    loop {
        let left = expires.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(CANCEL.into());
        }
        match rx.recv_timeout(left.min(Duration::from_millis(400))) {
            Ok(true) if Instant::now() < expires => return verify(),
            Err(mpsc::RecvTimeoutError::Timeout) => verify()?,
            _ => return Err(CANCEL.into()),
        }
    }
}

pub fn confirm(prompts: &Sender<Prompt>, target: &edl::Target, tx: &Tx) -> Result<()> {
    let (answer, rx) = mpsc::channel();
    let expires = Instant::now() + WINDOW;
    note(tx, 0., format!("{TITLE} · {}", target.port));
    prompts
        .send(Prompt {
            cleanup_ack: false,
            force_write: false,
            port: target.port.clone(),
            expires,
            answer,
        })
        .map_err(|_| CANCEL)?;
    wait_for_answer(rx, expires, || edl::recheck(target))
}

pub fn confirm_write(prompts: &Sender<Prompt>, target: &edl::Target, tx: &Tx) -> Result<()> {
    let (answer, rx) = mpsc::channel();
    let expires = Instant::now() + Duration::from_secs(180);
    note(tx, 0.14, format!("강제 업데이트 기록 확인 · {}", target.port));
    prompts.send(Prompt {
        cleanup_ack: false, force_write: true, port: target.port.clone(), expires, answer,
    }).map_err(|_| CANCEL)?;
    wait_for_answer(rx, expires, || edl::recheck(target))
}

pub fn offer_cleanup(prompts: &Sender<Prompt>) -> bool {
    let (answer, rx) = mpsc::channel();
    let expires = Instant::now() + Duration::from_secs(180);
    prompts.send(Prompt { cleanup_ack:false, force_write:false, port:String::new(), expires, answer }).is_ok()
        && wait_for_answer(rx, expires, || Ok(())).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_explicit_timely_confirmation_and_same_port() {
        for (answer, window, same, ok) in [
            (true, WINDOW, true, true),
            (false, WINDOW, true, false),
            (true, Duration::ZERO, true, false),
            (true, WINDOW, false, false),
        ] {
            let (tx, rx) = mpsc::channel();
            tx.send(answer).unwrap();
            let result = wait_for_answer(rx, Instant::now() + window, || {
                if same {
                    Ok(())
                } else {
                    Err(edl::CHANGED.into())
                }
            });
            assert_eq!(result.is_ok(), ok);
        }
        let (_, rx) = mpsc::channel();
        assert!(wait_for_answer(rx, Instant::now() + WINDOW, || Ok(())).is_err());
    }
}
