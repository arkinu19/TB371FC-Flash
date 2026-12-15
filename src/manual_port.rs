//! An EDL device found without an Android USB binding is never accepted silently.
use super::*;
use std::time::Instant;

const TITLE: &str = "수동 9008 연결 확인";
const CANCEL: &str = "9008 연결 확인 취소 또는 시간 초과 · 전송하지 않았습니다.";
const WINDOW: Duration = Duration::from_secs(30);

pub struct Prompt {
    port: String,
    expires: Instant,
    answer: Sender<bool>,
}

impl Prompt {
    pub fn display(&self, ctx: &egui::Context, tr: &dyn Fn(&str) -> String) -> bool {
        let remaining = self.expires.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return true;
        }
        let mut decision = None;
        let result=egui::Modal::new(egui::Id::new("manual-edl-port")).show(ctx,|ui|{
            ui.set_width(435.);
            ui.spacing_mut().item_spacing.y=9.;
            ui.heading(format!("{} · {}",tr(TITLE),self.port));
            ui.colored_label(Color32::from_rgb(255,199,132),tr("수동 9008에서는 모델을 자동 확인할 수 없습니다. 다른 기기를 분리하고 TB371FC인지 확인하세요."));
            ui.separator();
            ui.horizontal(|ui|{
                if ui.button(tr("닫기")).clicked(){decision=Some(false);}
                ui.label(format!("{} s",remaining.as_secs()+1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.button(format!("{} · {}",self.port,tr("EDL 플래싱 시작"))).clicked(){decision=Some(true);}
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
            port: target.port.clone(),
            expires,
            answer,
        })
        .map_err(|_| CANCEL)?;
    wait_for_answer(rx, expires, || edl::recheck(target))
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
