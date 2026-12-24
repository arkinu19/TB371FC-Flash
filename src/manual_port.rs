//! An EDL device found without an Android USB binding is never accepted silently.
use super::*;
use linear::{kit::*, SOFT, TEXT};
use std::time::Instant;

const TITLE: &str = "수동 9008 연결 확인";
const CANCEL: &str = "9008 연결 확인 취소 또는 시간 초과 · 전송하지 않았습니다.";
/// Shown before a relock.
pub const RELOCK: &str = "\u{b9ac}\u{b77d}\u{c740} \u{c7a0}\u{ae08} \u{bd80}\u{d305}\u{c774} \u{ac80}\u{c99d}\u{b41c} \u{c11c}\u{ba85}\u{acfc} proinfo \u{d30c}\u{d2f0}\u{c158}\u{c774} \u{d544}\u{c694}\u{d569}\u{b2c8}\u{b2e4}. \u{d638}\u{d658}\u{b418}\u{c9c0} \u{c54a}\u{c73c}\u{ba74} \u{bd80}\u{d305}\u{c774} \u{cc28}\u{b2e8}\u{b420} \u{c218} \u{c788}\u{c2b5}\u{b2c8}\u{b2e4}.";
const WINDOW: Duration = Duration::from_secs(30);

pub struct Prompt {
    cleanup_ack: bool,
    force_write: bool,
    firmware: Option<Firmware>,
    port: String,
    expires: Instant,
    answer: Sender<bool>,
}

/// Boot firmware that is not what a backup was made with.
struct Firmware {
    parts: String,
    lang: usize,
    ack: bool,
}
impl Firmware {
    /// Stopping is the main choice. Going on needs the box and the button.
    fn ask(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        let w = |key| linear::words::w(self.lang, key);
        text(ui, w("@fw_title"), 21., TEXT, true);
        text(ui, w("@fw_why"), 15., TEXT, false);
        boxed(ui, |ui| pair(ui, w("@fw_parts"), &self.parts));
        notice(ui, Tone::Bad, "", w("@fw_risk"));
        check(ui, &mut self.ack, w("@fw_ack"));
        ui.add_space(6.);
        let mut decision = None;
        ui.horizontal(|ui| {
            if act(ui, w("@fw_go"), Look::Small, self.ack) {
                decision = Some(true);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if act(ui, w("@fw_stop"), Look::Main, true) {
                    decision = Some(false);
                }
            });
        });
        decision
    }
}

impl Prompt {
    pub fn display(&mut self, ctx: &egui::Context, tr: &dyn Fn(&str) -> String) -> bool {
        let remaining = self.expires.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return true;
        }
        let mut decision = None;
        let (outside, ()) = dialog(ctx, "manual-edl-port", 540., |ui| {
            if let Some(firmware) = &mut self.firmware {
                decision = firmware.ask(ui);
                return;
            }
            if self.port.is_empty() {
                text(ui,"R12 · OTA",21.,TEXT,true);
                notice(ui,Tone::Warn,"",&tr("이전 ROM이 표시될 때만 진행하세요. 모든 기존 OTA 패치가 제거됩니다. 설치와 복원을 끝내고 대기 ZIP을 옮긴 뒤 잠금을 해제하세요. R12 또는 Unknown만 표시되면 닫으세요."));
                check(ui,&mut self.cleanup_ack,&tr("이전 ROM 표시를 확인했고 OTA 패치 제거에 동의합니다."));
            } else if self.force_write {
                text(ui,tr("강제 업데이트 기록 확인"),21.,TEXT,true);
                text(ui,tr("원본 파티션은 자동 백업되지 않습니다."),15.,TEXT,false);
                notice(ui,Tone::Warn,"",&tr("일부 버전에서만 검증되었습니다. 원칙적으로 데이터는 삭제되지 않지만, 검증하지 않은 기기는 초기화가 필요할 수도 있으니 백업을 권장합니다. 비루팅 커널로 변경됩니다."));
            } else {
                text(ui,format!("{} · {}",tr(TITLE),self.port),21.,TEXT,true);
                notice(ui,Tone::Warn,"",&tr("수동 9008에서는 모델을 자동 확인할 수 없습니다. 다른 기기를 분리하고 TB371FC인지 확인하세요."));
            }
            ui.add_space(6.);
            ui.horizontal(|ui|{
                if act(ui,&tr("닫기"),Look::Small,true){decision=Some(false);}
                text(ui,format!("{} s",remaining.as_secs()+1),15.,SOFT,false);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if self.port.is_empty() {
                        if act(ui,&tr("이전 OTA 패치 제거 및 재부팅"),Look::Main,self.cleanup_ack){decision=Some(true);}
                    } else if act(ui,&format!("{} · {}",self.port,tr("EDL 플래싱 시작")),Look::Main,true){decision=Some(true);}
                });
            });
        });
        if outside {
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
        firmware: None,
        port: "COM7".to_owned(),
        expires: Instant::now() + WINDOW,
        answer: mpsc::channel().0,
    }
}

#[cfg(test)]
pub fn preview_firmware(parts: &[&str], lang: usize) -> Prompt {
    let firmware = Firmware { parts: parts.join(", "), lang, ack: true };
    Prompt { firmware: Some(firmware), ..preview() }
}

/// Whether to restore over other boot firmware. No answer in time is a no.
pub fn confirm_firmware(
    prompts: &Sender<Prompt>,
    target: &edl::Target,
    parts: &[&str],
    lang: usize,
) -> Result<bool> {
    let (answer, rx) = mpsc::channel();
    let expires = Instant::now() + Duration::from_secs(300);
    let prompt = Prompt {
        cleanup_ack: false,
        force_write: false,
        firmware: Some(Firmware { parts: parts.join(", "), lang, ack: false }),
        port: target.port.clone(),
        expires,
        answer,
    };
    if prompts.send(prompt).is_err() {
        return Ok(false);
    }
    firmware_answer(rx, expires, || edl::recheck(target))
}
fn firmware_answer(
    rx: Receiver<bool>,
    expires: Instant,
    verify: impl FnMut() -> Result<()>,
) -> Result<bool> {
    match wait_for_answer(rx, expires, verify) {
        Ok(()) => Ok(true),
        Err(e) if e.to_string() == CANCEL => Ok(false),
        Err(e) => Err(e),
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
            firmware: None,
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
        cleanup_ack: false, force_write: true, firmware: None, port: target.port.clone(), expires, answer,
    }).map_err(|_| CANCEL)?;
    wait_for_answer(rx, expires, || edl::recheck(target))
}

pub fn offer_cleanup(prompts: &Sender<Prompt>) -> bool {
    let (answer, rx) = mpsc::channel();
    let expires = Instant::now() + Duration::from_secs(180);
    prompts.send(Prompt { cleanup_ack:false, force_write:false, firmware:None, port:String::new(), expires, answer }).is_ok()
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
        // Other firmware: only a yes in time goes on, and a changed tablet is an error.
        let ask = |answer: Option<bool>, window, same: bool| {
            let (tx, rx) = mpsc::channel();
            answer.map(|a| tx.send(a).unwrap());
            drop(tx);
            firmware_answer(rx, Instant::now() + window, || {
                if same { Ok(()) } else { Err(edl::CHANGED.into()) }
            })
        };
        assert!(ask(Some(true), WINDOW, true).unwrap());
        assert!(!ask(Some(false), WINDOW, true).unwrap());
        assert!(!ask(None, WINDOW, true).unwrap());
        assert!(!ask(Some(true), Duration::ZERO, true).unwrap());
        assert!(ask(Some(true), WINDOW, false).is_err());
        let (_, rx) = mpsc::channel();
        assert!(wait_for_answer(rx, Instant::now() + WINDOW, || Ok(())).is_err());
    }
}
