use super::*;
use std::time::Instant;

const POLL: Duration = Duration::from_millis(200);
const STALL: Duration = Duration::from_secs(60);
const LOADER_NOTICE: Duration = Duration::from_secs(15);
const WRITE_NOTICE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Lines(Vec<u8>);

impl Lines {
    fn push(&mut self, bytes: &[u8], mut line: impl FnMut(&str)) {
        let mut pieces = bytes.split(|&b| b == b'\n' || b == b'\r').peekable();
        while let Some(piece) = pieces.next() {
            self.0.extend_from_slice(piece);
            if pieces.peek().is_some() {
                self.finish(&mut line);
            }
        }
    }

    fn finish(&mut self, mut line: impl FnMut(&str)) {
        if !self.0.is_empty() {
            line(&String::from_utf8_lossy(&self.0));
            self.0.clear();
        }
    }

    fn read(
        &mut self,
        file: &mut File,
        final_read: bool,
        mut line: impl FnMut(&str),
    ) -> io::Result<()> {
        let mut bytes = [0; 8192];
        // Bound each live poll so that a busy log cannot delay checking the process.
        let chunks = if final_read { usize::MAX } else { 16 };
        for _ in 0..chunks {
            match file.read(&mut bytes) {
                Ok(0) => break,
                Ok(count) => self.push(&bytes[..count], &mut line),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        if final_read {
            self.finish(line);
        }
        Ok(())
    }
}

fn body(line: &str) -> String {
    line.get(8..)
        .and_then(|rest| rest.strip_prefix(": "))
        .unwrap_or(line)
        .trim()
        .to_ascii_lowercase()
}

fn host_error(body: &str) -> bool {
    [
        "error:",
        "error!",
        "error,",
        "{error:",
        "fatal:",
        "failed to open com port",
    ]
    .iter()
    .any(|prefix| body.starts_with(prefix))
}

pub fn sahara(c: &mut Command, tx: &Tx, ctl: &prewrite::Control) -> Result<()> {
    ctl.run(prewrite::Phase::Loader, || run_loader(c, tx, ctl))
}

fn run_loader(c: &mut Command, tx: &Tx, ctl: &prewrite::Control) -> Result<()> {
    let log = tempfile::NamedTempFile::new()?;
    let mut input = log.reopen()?;
    let mut raw = tool_log::ToolLog::start(c, log.path());
    let mut child = raw.spawned(live_child::spawn(c, log.as_file()))?;
    let started = Instant::now();
    let mut notice = LOADER_NOTICE;
    let mut lines = Lines::default();
    let mut failure = false;
    let mut inspect = |line: &str| {
        let message = body(line);
        failure |= host_error(&message)
            || message.contains("sahara protocol error")
            || message.contains("using sahara protocol failed");
    };
    loop {
        if let Some(status) = ctl.poll(child.as_mut())? {
            raw.end(status);
            lines.read(&mut input, true, &mut inspect)?;
            if !status.success() || failure {
                diagnostics::tool_file(log.path());
                return Err(format!("Firehose 로더 전송 실패 ({status})").into());
            }
            return Ok(());
        }
        let elapsed = started.elapsed();
        if elapsed >= notice {
            note(
                tx,
                0.05,
                format!(
                    "Firehose 로더 전송 지연 · {}초 경과 · USB 연결을 유지하세요.",
                    elapsed.as_secs()
                ),
            );
            notice += LOADER_NOTICE;
        }
        let _ = lines.read(&mut input, false, &mut inspect);
        raw.pull();
        thread::sleep(POLL);
    }
}

fn write_percent(body: &str) -> Option<f32> {
    let value: f32 = body
        .strip_prefix("info: {percent files transferred")?
        .split_once('%')?
        .0
        .trim()
        .parse()
        .ok()?;
    (0.0..=100.0).contains(&value).then_some(value)
}

#[derive(Default)]
struct WriteState {
    percent: Option<f32>,
    last_progress: Duration,
    last_notice: Option<Duration>,
    failure: bool,
    finished: bool,
}

impl WriteState {
    fn fraction(&self) -> f32 {
        0.1 + 0.89 * self.percent.unwrap_or_default() / 100.
    }

    fn line(&mut self, line: &str, elapsed: Duration, tx: &Tx) {
        let body = body(line);
        self.failure |= host_error(&body)
            || body.starts_with("got a nak. target *did not* like")
            || body.starts_with("info: got a nak. target *did not* like");
        let complete = body == "info: {all finished successfully}" && !self.finished;
        self.finished |= complete;
        let progress = write_percent(&body)
            .filter(|&percent| self.percent.is_none_or(|previous| percent > previous));
        if let Some(percent) = progress {
            self.percent = Some(percent);
        }
        if complete || progress.is_some() {
            self.last_progress = elapsed;
            let resumed = self.last_notice.take().is_some();
            if let Some(percent) = progress {
                let message = if resumed {
                    format!("파티션 쓰기 진행 재개 · {percent:.2}%")
                } else {
                    format!("파티션 쓰기 · {percent:.2}%")
                };
                note(tx, self.fraction(), message);
            } else {
                note(
                    tx,
                    self.fraction(),
                    "파티션 전송 완료 · 도구 종료 대기 중 · USB 연결을 유지하세요.",
                );
            }
        }
    }

    fn check_stall(&mut self, elapsed: Duration, tx: &Tx) {
        let idle = elapsed.saturating_sub(self.last_progress);
        if idle >= STALL
            && self
                .last_notice
                .is_none_or(|last| elapsed.saturating_sub(last) >= WRITE_NOTICE)
        {
            self.last_notice = Some(elapsed);
            let message = if self.finished {
                format!(
                    "파티션 전송 완료 · 도구 종료 {}초 대기 중 · USB 연결을 유지하세요.",
                    idle.as_secs()
                )
            } else {
                format!(
                    "파티션 쓰기 진행 확인 지연 · {}초 경과 · USB 연결을 유지하세요.",
                    idle.as_secs()
                )
            };
            note(tx, self.fraction(), message);
        }
    }
}

pub fn write(c: &mut Command, log: &Path, tx: &Tx) -> Result<()> {
    monitor_transfer(c, log, tx, None)
}

// Only pre-write, read-only XML may pass a control. Partition writes always
// wait for the native tool to finish, including after a log or polling error.
pub fn monitor_transfer(
    c: &mut Command,
    log: &Path,
    tx: &Tx,
    read: Option<&prewrite::Control>,
) -> Result<()> {
    let output = File::create_new(log)?;
    // The reader needs its own file cursor so it cannot move the child's output cursor.
    let mut input = File::open(log)?;
    let mut raw = tool_log::ToolLog::start(c, log);
    let mut child = raw.spawned(c.stdout(output.try_clone()?).stderr(output).spawn())?;
    let started = Instant::now();
    let mut lines = Lines::default();
    let mut state = WriteState::default();
    loop {
        // Polling and log errors may be temporary. Keep the write in progress until
        // the child has exited, even if we saw a failure message or no progress.
        let status = match read {
            Some(ctl) => ctl.poll(&mut child)?,
            None => child.try_wait().ok().flatten(),
        };
        let elapsed = started.elapsed();
        let read = lines.read(&mut input, status.is_some(), |line| {
            state.line(line, elapsed, tx);
        });
        if let Some(status) = status {
            raw.end(status);
            if !status.success() || state.failure || read.is_err() || !state.finished {
                diagnostics::tool_file(log);
            }
            if !status.success() || state.failure {
                return Err(format!("쓰기 실패 ({status}) · {}", log.display()).into());
            }
            if read.is_err() || !state.finished {
                return Err(format!(
                    "쓰기 결과를 확인할 수 없습니다 · 로그 확인 · {}",
                    log.display()
                )
                .into());
            }
            return Ok(());
        }
        state.check_stall(elapsed, tx);
        raw.pull();
        thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulate_loader_stop_and_write_exit() {
        let temp = tempfile::tempdir().unwrap();
        let (tx, _) = mpsc::channel();
        let ctl = prewrite::Control::default();
        let other = ctl.clone();
        let stop = thread::spawn(move || {
            for _ in 0..100 {
                if other.cancel(prewrite::Phase::Loader) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            panic!("loader did not run");
        });
        let err = sahara(ps().arg("Start-Sleep -Seconds 10"), &tx, &ctl).unwrap_err();
        stop.join().unwrap();
        assert!(err
            .to_string()
            .contains("파티션 쓰기를 시작하지 않았습니다"));
        let fresh = prewrite::Control::default();
        sahara(ps().arg("Start-Sleep -Milliseconds 600"), &tx, &fresh).unwrap();
        assert!(sahara(ps().arg("Write-Output 'ERROR: bad'"), &tx, &fresh).is_err());
        assert!(!fresh.cancel(prewrite::Phase::Loader));
        for (i,(line,ok)) in [
            ("Write-Output '12:34:56: INFO: {All Finished Successfully}'",true),
            ("Write-Output '12:34:56: INFO: {percent files transferred 100.00%}'",false),
            ("Write-Output '12:34:56: INFO: {All Finished Successfully}'; exit 2",false),
            ("Write-Output '12:34:56: ERROR: Failed'; Write-Output '12:34:56: INFO: {All Finished Successfully}'",false)
        ].iter().enumerate(){
            let path=temp.path().join(format!("mock-{i}.log"));
            assert_eq!(write(ps().arg(line),&path,&tx).is_ok(),*ok,"case {i}");
            assert!(path.metadata().unwrap().len()>0);
        }
    }

    #[test]
    fn the_log_holds_the_output_of_every_run() {
        let temp = tempfile::tempdir().unwrap();
        let (tx, _) = mpsc::channel();
        let ctl = prewrite::Control::default();
        let text = diagnostics::logged(|_| {
            sahara(ps().arg("'loader sent'"), &tx, &ctl).unwrap();
            assert!(sahara(ps().arg("'before'; 'ERROR: bad'; 'after'; exit 1"), &tx, &ctl).is_err());
            let done = "'12:34:56: INFO: one'; '12:34:56: INFO: {All Finished Successfully}'";
            write(ps().arg(done), &temp.path().join("a.log"), &tx).unwrap();
        });
        for want in ["] loader sent", "] before", "] ERROR: bad", "] after", "] 12:34:56: INFO: one"] {
            assert_eq!(text.matches(want).count(), 1, "{want}: {text}");
        }
        assert_eq!(text.matches("exit=0 after=").count(), 2, "{text}");
        assert_eq!(text.matches("exit=1 after=").count(), 1, "{text}");
        assert_eq!(text.matches("tool_error=ERROR: bad").count(), 1, "{text}");
        let text = diagnostics::logged(|path| {
            let (other, path) = (ctl.clone(), path.to_owned());
            // The line can be read while the loader still runs. Only then is it stopped.
            let stop = thread::spawn(move || {
                for _ in 0..200 {
                    if fs::read_to_string(&path).unwrap().contains("] waiting") {
                        return other.cancel(prewrite::Phase::Loader);
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                false
            });
            assert!(sahara(ps().arg("'waiting'; Start-Sleep 30"), &tx, &ctl).is_err());
            assert!(stop.join().unwrap());
        });
        assert!(text.contains("stopped_by_flash after="), "{text}");
    }

    #[test]
    #[ignore = "requires saved logs from successful transfers"]
    fn replay_local_finished_logs_if_supplied() {
        let folder =
            std::env::var_os("TB371FC_QA_SUCCESS_LOGS").expect("Set TB371FC_QA_SUCCESS_LOGS");
        let (tx, _) = mpsc::channel();
        let mut count = 0;
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            if !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("flash-")
                || path.extension().is_none_or(|s| s != "log")
            {
                continue;
            }
            let mut state = WriteState::default();
            Lines::default()
                .read(&mut File::open(path).unwrap(), true, |line| {
                    state.line(line, Duration::ZERO, &tx)
                })
                .unwrap();
            assert!(state.finished && !state.failure && state.percent == Some(100.));
            count += 1;
        }
        println!("Replayed {count} successful transfer logs");
        assert!(count > 0);
    }

    #[test]
    fn reconstructs_split_lines_and_flushes_unterminated_tail() {
        let mut lines = Lines::default();
        let mut output = Vec::new();
        lines.push(b"INFO: {percent files trans", |line| {
            output.push(line.to_owned())
        });
        assert!(output.is_empty());
        lines.push(b"ferred  99.93%}\r\ninfo: done", |line| {
            output.push(line.to_owned())
        });
        assert_eq!(output, ["INFO: {percent files transferred  99.93%}"]);
        lines.finish(|line| output.push(line.to_owned()));
        assert_eq!(
            output,
            ["INFO: {percent files transferred  99.93%}", "info: done"]
        );
    }

    #[test]
    fn stall_notices_repeat_and_fractional_progress_recovers() {
        let (tx, rx) = mpsc::channel();
        let mut state = WriteState::default();
        let seconds = Duration::from_secs;
        state.line(
            "12:00:00: INFO: {percent files transferred  52.03%}",
            seconds(1),
            &tx,
        );
        assert!(rx.try_recv().unwrap().1.contains("52.03%"));
        state.line(
            "12:00:00: INFO: {percent files transferred  52.03%}",
            seconds(30),
            &tx,
        );
        state.check_stall(seconds(60), &tx);
        assert!(rx.try_recv().is_err());
        state.check_stall(seconds(61), &tx);
        assert!(rx.try_recv().unwrap().1.contains("60초"));
        state.check_stall(seconds(90), &tx);
        assert!(rx.try_recv().is_err());
        state.check_stall(seconds(91), &tx);
        assert!(rx.try_recv().unwrap().1.contains("90초"));
        state.line(
            "12:00:00: INFO: {percent files transferred  52.04%}",
            seconds(92),
            &tx,
        );
        assert!(rx.try_recv().unwrap().1.contains("진행 재개 · 52.04%"));
        state.check_stall(seconds(151), &tx);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn target_chatter_is_distinct_from_a_host_error_and_success_marker() {
        let (tx, _) = mpsc::channel();
        let mut state = WriteState::default();
        let t = Duration::ZERO;
        state.line(
            "12:00:00: INFO: TARGET SAID: 'ERROR: Trying to free an already freed buffer 0'",
            t,
            &tx,
        );
        state.line(
            "Target returned NAK for your <configure> but it does not seem to be an error.",
            t,
            &tx,
        );
        state.line(
            "12:00:00: INFO: {percent files transferred 100.00%}",
            t,
            &tx,
        );
        assert!(!state.failure);
        assert!(!state.finished);
        state.line("12:00:00: {ERROR: Could not open port}", t, &tx);
        state.line("12:00:00: INFO: {All Finished Successfully}", t, &tx);
        assert!(state.failure);
        assert!(state.finished);
    }
}
