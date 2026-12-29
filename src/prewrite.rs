//! Per-job cancellation. Only a running pre-write operation accepts a stop.
use super::*;
use std::{
    process::Child,
    sync::{Arc, Mutex},
};
use tool_log::ToolLog;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Check,
    Wait,
    Loader,
    Read,
}
#[derive(Default, Clone)]
pub struct Control(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    active: Option<Phase>,
    cancelled: bool,
}

impl Control {
    pub fn active(&self) -> Option<Phase> {
        self.0.lock().unwrap().active
    }
    pub fn cancel(&self, phase: Phase) -> bool {
        let mut state = self.0.lock().unwrap();
        if state.active != Some(phase) || state.cancelled {
            return false;
        }
        state.cancelled = true;
        true
    }
    pub fn cancelled(&self) -> bool {
        self.0.lock().unwrap().cancelled
    }

    pub fn run<T>(&self, phase: Phase, op: impl FnOnce() -> Result<T>) -> Result<T> {
        {
            let mut state = self.0.lock().unwrap();
            if state.cancelled || state.active.is_some() {
                return Err("Invalid pre-write state".into());
            }
            state.active = Some(phase);
        }
        let result = op();
        // Commit and cancellation share the same lock. A stop accepted just as
        // the helper exits must still prevent the next step.
        let mut state = self.0.lock().unwrap();
        state.active = None;
        if state.cancelled {
            return Err(match phase {
                Phase::Check => "PC 검사를 중단했습니다. 기기에 전송하지 않았습니다.",
                _ => "EDL 작업을 중단했습니다. 파티션 쓰기를 시작하지 않았습니다.",
            }
            .into());
        }
        result
    }
    pub fn poll(
        &self,
        child: &mut dyn live_child::Tool,
    ) -> Result<Option<std::process::ExitStatus>> {
        if self.cancelled() {
            let _ = child.kill();
            child.wait()?;
            return Err("Cancelled".into());
        }
        match child.try_wait() {
            Ok(status) => Ok(status),
            Err(e) => {
                let _ = child.kill();
                child.wait()?;
                Err(e.into())
            }
        }
    }
}
/// Wait for a tool that nobody may stop, and log what it prints.
pub fn wait(child: &mut Child, raw: &mut ToolLog) -> io::Result<std::process::ExitStatus> {
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => raw.pull(),
            Err(_) => break child.wait()?,
        }
        thread::sleep(Duration::from_millis(100));
    };
    raw.end(status);
    Ok(status)
}
/// Wait for a short read and make sure that the loader reported success.
pub fn wait_for_read(
    child: &mut Child,
    raw: &mut ToolLog,
    ctl: Option<&Control>,
    log: &Path,
    failed: &str,
) -> Result<()> {
    let status = match ctl {
        None => wait(child, raw)?,
        Some(control) => loop {
            if let Some(status) = control.poll(child)? {
                raw.end(status);
                break status;
            }
            raw.pull();
            thread::sleep(Duration::from_millis(100));
        },
    };
    let report = String::from_utf8_lossy(&fs::read(log)?).into_owned();
    if !status.success()
        || !report.contains("All Finished Successfully")
        || report.contains("{ERROR:")
    {
        diagnostics::tool(&report);
        return Err(failed.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_wins_at_completion_and_cannot_cross_phases() {
        let c = Control::default();
        assert!(!c.cancel(Phase::Check));
        c.run(Phase::Check, || Ok(())).unwrap();
        assert!(c
            .run(Phase::Wait, || {
                assert!(!c.cancel(Phase::Check));
                assert!(c.cancel(Phase::Wait));
                Ok(())
            })
            .is_err());
        assert!(c.run(Phase::Loader, || -> Result<()> { panic!() }).is_err());
        assert_eq!(c.active(), None);
        assert!(!Control::default().cancelled());
    }
    #[test]
    fn read_rejects_failure_and_reaps_on_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("read.log");
        let done = "INFO: {All Finished Successfully}";
        for (code, text, ok) in [
            (0, done.to_owned(), true),
            (1, done.to_owned(), false),
            (0, String::new(), false),
            (0, format!("{{ERROR: x}} {done}"), false),
        ] {
            fs::write(&log, &text).unwrap();
            let seen = diagnostics::logged(|_| {
                let mut raw = ToolLog::start(&ps(), &log);
                let mut child = raw.spawned(ps().arg(format!("exit {code}")).spawn()).unwrap();
                let r = wait_for_read(&mut child, &mut raw, None, &log, "read failed");
                assert_eq!(r.is_ok(), ok, "{code} {text}");
            });
            assert!(seen.contains(&format!("exit={code} after=")), "{seen}");
            assert!(text.is_empty() || seen.contains(&format!("[powershell] {text}\n")), "{seen}");
        }
        let c = Control::default();
        assert!(c
            .run(Phase::Read, || {
                let mut child = ps().arg("Start-Sleep -Seconds 20").spawn()?;
                assert!(c.cancel(Phase::Read));
                let mut raw = ToolLog::start(&ps(), &log);
                assert!(wait_for_read(&mut child, &mut raw, Some(&c), &log, "").is_err());
                assert!(child.try_wait()?.is_some());
                Ok(())
            })
            .is_err());
    }
    #[test]
    #[ignore = "30-second offline regression using a simulated loader"]
    fn no_hello_stops_at_the_prewrite_deadline() {
        let (tx, rx) = mpsc::channel();
        let ctl = Control::default();
        let start = std::time::Instant::now();
        let e = transfer_watch::sahara(ps().arg("Start-Sleep -Seconds 62"), &tx, &ctl).unwrap_err();
        assert!(e.to_string().contains("로더 전송 시간"));
        assert!((30..40).contains(&start.elapsed().as_secs()));
        assert!(rx.try_iter().count() >= 1);
        assert_eq!(ctl.active(), None);
    }
    #[test]
    fn simulation_stop_reaps_the_helper() {
        let c = Control::default();
        let e = c
            .run(Phase::Check, || {
                let mut child = ps().arg("Start-Sleep -Seconds 20").spawn()?;
                assert!(c.clone().cancel(Phase::Check));
                assert!(c.poll(&mut child).is_err());
                assert!(child.try_wait()?.is_some());
                Ok(())
            })
            .unwrap_err();
        assert!(e.to_string().contains("PC 검사"));
    }
}
