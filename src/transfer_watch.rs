use super::*;
use std::time::Instant;

#[cfg(test)]
mod pipe_tests;

const POLL: Duration = Duration::from_millis(200);
const STALL: Duration = Duration::from_secs(60);
const LOADER_NOTICE: Duration = Duration::from_secs(15);
const HELLO_LIMIT: Duration = Duration::from_secs(30);
const RESET_LIMIT: Duration = Duration::from_secs(20);
const LOADER_LIMIT: Duration = Duration::from_secs(120);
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

// QSaharaServer prints the first eight bytes as two little-endian integers.
// An XML prefix is enough to rule out a Sahara HELLO, not to trust the loader.
fn xml_reply(line: &str) -> bool {
    if line.starts_with("<?xml") || line.starts_with("<data>") {
        return true;
    }
    let Some((cmd, size)) = line.split_once("header indicates command ")
        .and_then(|(_, header)| header.split_once(" and packet length ")) else {
        return false;
    };
    let (Ok(cmd), Some(size)) = (cmd.parse::<u32>(),
        size.split_whitespace().next().and_then(|s| s.parse::<u32>().ok())) else {
        return false;
    };
    let (a, b) = (cmd.to_le_bytes(), size.to_le_bytes());
    (a == *b"<?xm" && b[0] == b'l') || (a == *b"<dat" && b[0] == b'a')
}

/// What QSaharaServer said about a try that failed.
#[derive(Default)]
struct Refused {
    /// The port was open and the tool waited for the tablet.
    waited: bool,
    /// Something of the tablet arrived.
    heard: bool,
    /// The wait ended without one byte.
    empty: bool,
    xml: bool,
    port_error: bool,
    failure: bool,
    error: String,
}
impl Refused {
    /// Reads the lines that "-v 1" prints.
    fn line(&mut self, body: &str) {
        self.waited |= body.contains("sahara_wait_hello");
        // QSaharaServer also prints an all-zero header after receiving zero bytes.
        let bytes_read = body.split_once(" bytes, header indicates command ")
            .and_then(|(prefix, _)| prefix.split_whitespace().last())
            .and_then(|s| s.parse::<usize>().ok());
        self.xml |= bytes_read != Some(0) && xml_reply(body);
        self.heard |= self.xml || body.contains("received <--") || body.contains("requested id")
            || bytes_read.is_some_and(|n| n > 0)
            || body.split_once("received ").and_then(|(_, words)| words.split_whitespace().next())
                .and_then(|s| s.parse::<usize>().ok()).is_some_and(|n| n > 0);
        self.failure |= host_error(body) || body.contains("sahara protocol error")
            || body.contains("using sahara protocol failed");
        self.port_error |= body.contains("error occurred while reading from com port");
        self.empty |= body.contains("unable to read packet header. only read 0 bytes");
    }
    /// Only then is it certain that no part of the loader was sent.
    fn silent(&self) -> bool {
        self.waited && self.empty && !self.heard
    }
    /// The connection broke before the tablet said anything.
    fn cut(&self) -> bool {
        self.waited && self.port_error && !self.empty && !self.heard
    }
}

const RESET: &str = "태블릿이 응답하지 않습니다 · 9008 상태를 초기화하고 한 번 더 시도합니다.";
const XML_ACTIVE: &str = "Firehose XML 응답이 감지되어 전송을 중단했습니다. 전원 버튼을 길게 눌러 9008에서 나온 뒤 다시 진입하세요.";
const LOADER_TIMEOUT: &str = "9008 로더 전송 시간이 초과되었습니다. 전원 버튼을 길게 눌러 9008에서 나온 뒤 다시 진입하세요.";
const RESET_TIMEOUT: &str = "9008 초기화 응답 시간이 초과되었습니다. 전원 버튼을 길게 눌러 9008에서 나온 뒤 다시 진입하세요.";
const BACK: &str = "초기화 후 9008 연결이 바뀌었습니다 · 태블릿을 다시 찾는 중입니다.";
const SILENT: &str = "9008 상태를 초기화해도 태블릿이 응답하지 않습니다. 전원 버튼을 길게 눌러 9008에서 나온 뒤 다시 연결하세요.";

/// Sends the loader. A tablet that says nothing gets its 9008 state reset and one
/// more try. Returns the tablet, since the reset may give it another port.
pub fn loader(
    tools: &Path,
    root: &Path,
    target: edl::Target,
    tx: &Tx,
    ctl: &prewrite::Control,
) -> Result<edl::Target> {
    let program = tools.join("QSaharaServer.exe");
    let command = |target: &edl::Target, reset| command(&program, root, target, reset);
    // One phase for all of it, so that a stop also counts between the tries.
    ctl.run(prewrite::Phase::Loader, || {
        let check = flash_session::before_transfer;
        send_loader(target, command, check, |old| edl::again(old, ctl), tx, ctl)
    })
}

fn command(program: &Path, root: &Path, target: &edl::Target, reset: bool) -> Command {
    let mut c = cmd(program);
    // "-v 1" only prints more: each step and packet of the connection.
    c.current_dir(root).args(["-v", "1", "-p", &format!(r"\\.\{}", target.port)]);
    if reset {
        c.arg("-k");
    }
    c.args(["-s", &format!("13:{}", Path::new("tools").join(LOADER).display())]);
    c
}

fn send_loader(
    target: edl::Target,
    command: impl Fn(&edl::Target, bool) -> Command,
    check: impl Fn(&edl::Target) -> Result<()>,
    again: impl Fn(&edl::Target) -> Result<Option<edl::Target>>,
    tx: &Tx,
    ctl: &prewrite::Control,
) -> Result<edl::Target> {
    let ready = |target: &edl::Target| -> Result<()> {
        check(target)?;
        if ctl.cancelled() {
            return Err("Cancelled".into());
        }
        Ok(())
    };
    let Some(first) = run_loader(&mut command(&target, false), tx, ctl)? else {
        return Ok(target);
    };
    if !first.silent() {
        ready(&target)?;
        return Err(first.error.into());
    }
    ready(&target)?;
    diagnostics::event("sahara_retry=reset");
    note(tx, 0.05, RESET);
    let Some(second) = run_loader(&mut command(&target, true), tx, ctl)? else {
        return Ok(target);
    };
    if !second.cut() {
        ready(&target)?;
        if second.silent() {
            return Err(SILENT.into());
        }
        return Err(second.error.into());
    }
    // The reset made the tablet connect anew. That needs no second reset.
    diagnostics::event("sahara_retry=reconnected");
    note(tx, 0.05, BACK);
    let target = again(&target)?.ok_or(edl::LINK_LOST)?;
    ready(&target)?;
    match run_loader(&mut command(&target, false), tx, ctl)? {
        None => Ok(target),
        Some(third) => {
            ready(&target)?;
            if third.silent() { Err(SILENT.into()) } else { Err(third.error.into()) }
        }
    }
}

#[cfg(test)]
pub fn sahara(c: &mut Command, tx: &Tx, ctl: &prewrite::Control) -> Result<()> {
    ctl.run(prewrite::Phase::Loader, || {
        run_loader(c, tx, ctl)?.map_or(Ok(()), |refused| Err(refused.error.into()))
    })
}

/// None when the loader was sent.
fn run_loader(c: &mut Command, tx: &Tx, ctl: &prewrite::Control) -> Result<Option<Refused>> {
    let reset = c.get_args().any(|arg| arg == "-k");
    let first = if reset { RESET_LIMIT } else { HELLO_LIMIT };
    run_loader_bounded(c, tx, ctl, first, LOADER_LIMIT, reset)
}

fn run_loader_bounded(
    c: &mut Command, tx: &Tx, ctl: &prewrite::Control,
    first: Duration, total: Duration, reset: bool,
) -> Result<Option<Refused>> {
    let log = tempfile::NamedTempFile::new()?;
    let mut input = log.reopen()?;
    let mut raw = tool_log::ToolLog::start(c, log.path());
    let mut child = raw.spawned(live_child::spawn(c, log.as_file()))?;
    let started = Instant::now();
    let mut notice = LOADER_NOTICE;
    let mut lines = Lines::default();
    let mut refused = Refused::default();
    loop {
        let status = ctl.poll(child.as_mut())?;
        let elapsed = started.elapsed();
        if status.is_none() {
            let _ = lines.read(&mut input, false, |s| refused.line(&body(s)));
            raw.pull();
        }
        let expired = elapsed >= total || (!refused.heard && elapsed >= first);
        if status.is_some() || refused.xml || expired {
            let stopped = status.is_none();
            let status = if let Some(exit) = status {
                exit
            } else {
                // Only the pre-write Sahara helper is subject to this deadline.
                let _ = child.kill();
                let until = Instant::now() + Duration::from_secs(2);
                loop {
                    if let Some(exit) = child.try_wait()? { break exit; }
                    if Instant::now() >= until {
                        diagnostics::event("sahara_stop=unconfirmed");
                        return Err(LOADER_TIMEOUT.into());
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            };
            raw.end(status);
            lines.read(&mut input, true, |s| refused.line(&body(s)))?;
            if refused.xml {
                diagnostics::event("sahara_response=firehose_xml");
                diagnostics::tool_file(log.path());
                return Err(XML_ACTIVE.into());
            }
            if stopped {
                let resetting = reset && !refused.heard;
                diagnostics::event(if resetting { "sahara_timeout=reset" }
                    else if refused.heard { "sahara_timeout=loader" } else { "sahara_timeout=hello" });
                diagnostics::tool_file(log.path());
                let why = if resetting { RESET_TIMEOUT } else { LOADER_TIMEOUT };
                if !reset && refused.waited && !refused.heard && !refused.failure && !refused.port_error {
                    refused.empty = true;
                    refused.error = why.into();
                    return Ok(Some(refused));
                }
                // A forced stop after hearing data, without waiting for HELLO, or during reset never retries.
                return Ok(Some(Refused { error: why.into(), ..Default::default() }));
            }
            if !status.success() || refused.failure || refused.empty || refused.port_error {
                diagnostics::tool_file(log.path());
                refused.error = format!("Firehose 로더 전송 실패 ({status})");
                return Ok(Some(refused));
            }
            return Ok(None);
        }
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

    // What the real tool prints, here printed by PowerShell.
    const WAIT: &str = "'12:00:00: EVENT: STATE <-- SAHARA_WAIT_HELLO';";
    const NOTHING: &str = "'12:01:30: INFO: function: rx_data:294 Received 0 bytes'; '12:01:30: INFO: function: sahara_rx_data:271 Read 0 bytes, Header indicates command 0 and packet length 0 bytes'; '12:01:30: ERROR: function: sahara_rx_data:276 Unable to read packet header. Only read 0 bytes.'; '12:01:30: ERROR: function: sahara_main:982 Sahara protocol error'; exit 1";
    const HEARD: &str = "'12:00:00: EVENT: RECEIVED <-- SAHARA_HELLO';";
    const CUT: &str = "'12:00:00: ERROR: function: rx_data:246 Error occurred while reading from COM port'; exit 1";

    type Tries = Vec<(String, bool)>;

    #[test]
    fn partial_rx_or_xml_never_triggers_a_reset() {
        let header = "20:30:06: INFO: function: sahara_rx_data:271 Read 8 bytes, Header indicates command 1836597052 and packet length 1702240364 bytes";
        assert!(xml_reply(&body(header)));
        assert!(!xml_reply("header indicates command 1 and packet length 48 bytes"));
        let mut state = Refused::default();
        state.line("sahara_wait_hello");
        state.line("info: function: rx_data:294 received 1 bytes");
        state.line("unable to read packet header. only read 0 bytes");
        assert!(!state.silent());
        let xml = format!("{WAIT}'{header}'; exit 0");
        let silent = format!("{WAIT}{NOTHING}");
        for scripts in [vec![xml.clone()], vec![silent, xml]] {
            let (r, calls, _) = tries(&scripts, None, true);
            assert_eq!(r.unwrap_err().to_string(), XML_ACTIVE);
            assert_eq!(calls.len(), scripts.len());
        }
    }

    #[test]
    fn a_stuck_reset_or_loader_is_reaped_without_retry() {
        let (tx, _) = mpsc::channel();
        for (reply, expected) in [("'INFO: tx_data:203 Transmitting 48 bytes';", RESET_TIMEOUT),
                                  (HEARD, LOADER_TIMEOUT)] {
            let ctl = prewrite::Control::default();
            let started = Instant::now();
            let text = diagnostics::logged(|_| {
                let mut cmd = ps();
                cmd.arg(format!("{WAIT}{reply}Start-Sleep -Seconds 60"));
                let failure = ctl.run(prewrite::Phase::Loader, || {
                    run_loader_bounded(&mut cmd, &tx, &ctl,
                        Duration::from_secs(3), Duration::from_secs(4), true)
                }).unwrap().unwrap();
                assert_eq!(failure.error, expected);
                assert!(!failure.silent() && !failure.cut());
            });
            assert!(started.elapsed() < Duration::from_secs(10));
            assert_eq!(text.matches("tool=powershell exit=").count(), 1, "{text}");
            assert_eq!(ctl.active(), None);
        }
    }

    #[test]
    fn a_silent_hello_timeout_qualifies_for_one_reset_retry() {
        let (tx, _) = mpsc::channel();
        let ctl = prewrite::Control::default();
        // 1) First try waits at SAHARA_WAIT_HELLO with zero bytes received -> silent() == true.
        let mut cmd = ps();
        cmd.arg(format!("{WAIT}Start-Sleep -Seconds 60"));
        let failure = ctl.run(prewrite::Phase::Loader, || {
            run_loader_bounded(&mut cmd, &tx, &ctl,
                Duration::from_secs(2), Duration::from_secs(4), false)
        }).unwrap().unwrap();
        assert_eq!(failure.error, LOADER_TIMEOUT);
        assert!(failure.silent() && !failure.cut());

        // 2) Timeout without SAHARA_WAIT_HELLO (e.g. stuck opening port) never retries.
        let mut cmd = ps();
        cmd.arg("Start-Sleep -Seconds 60");
        let failure = ctl.run(prewrite::Phase::Loader, || {
            run_loader_bounded(&mut cmd, &tx, &ctl,
                Duration::from_secs(2), Duration::from_secs(4), false)
        }).unwrap().unwrap();
        assert_eq!(failure.error, LOADER_TIMEOUT);
        assert!(!failure.silent() && !failure.cut());

        // 3) Timeout after receiving HELLO on first try never retries.
        let mut cmd = ps();
        cmd.arg(format!("{WAIT}{HEARD}Start-Sleep -Seconds 60"));
        let failure = ctl.run(prewrite::Phase::Loader, || {
            run_loader_bounded(&mut cmd, &tx, &ctl,
                Duration::from_secs(2), Duration::from_secs(3), false)
        }).unwrap().unwrap();
        assert_eq!(failure.error, LOADER_TIMEOUT);
        assert!(!failure.silent() && !failure.cut());
    }

    fn tries(scripts: &[String], back: Option<&str>, safe: bool) -> (Result<String>, Tries, String) {
        let calls = std::cell::RefCell::new(Vec::new());
        let ctl = prewrite::Control::default();
        let mut result = Err("".into());
        let shown = diagnostics::shown(|tx| {
            let command = |target: &edl::Target, reset| {
                let n = calls.borrow().len();
                calls.borrow_mut().push((target.port.clone(), reset));
                let mut c = ps();
                c.arg(&scripts[n]);
                c
            };
            let check = |_: &_| if safe { Ok(()) } else { Err(edl::CHANGED.into()) };
            let again = |_: &_| Ok(back.map(|port| edl::fixture(port, 1)));
            result = ctl.run(prewrite::Phase::Loader, || {
                send_loader(edl::fixture("COM5", 1), command, check, again, tx, &ctl).map(|t| t.port)
            });
        });
        let shown = shown.into_iter().map(|(_, line)| line + "\n").collect();
        (result, calls.into_inner(), shown)
    }

    #[test]
    fn only_a_silent_tablet_is_reset_and_only_once() {
        let silent = format!("{WAIT}{NOTHING}");
        let late = format!("{WAIT}{HEARD}{NOTHING}");
        let cut = format!("{WAIT}{CUT}");
        let closed = "'ERROR: Could not connect to COM5'; exit 1".to_owned();
        let sent = format!("{WAIT}{HEARD}'File transferred successfully'");
        let failed = "Firehose 로더 전송 실패";
        let com5 = |reset| ("COM5".to_owned(), reset);
        let com9 = ("COM9".to_owned(), false);
        for (scripts, back, want, calls) in [
            (vec![&sent], None, Ok("COM5"), vec![com5(false)]),
            // Not silent: the loader may be on its way, or the port did not open.
            (vec![&late], None, Err(failed), vec![com5(false)]),
            (vec![&cut], None, Err(failed), vec![com5(false)]),
            (vec![&closed], None, Err(failed), vec![com5(false)]),
            (vec![&NOTHING.to_owned()], None, Err(failed), vec![com5(false)]),
            (vec![&silent, &sent], None, Ok("COM5"), vec![com5(false), com5(true)]),
            (vec![&silent, &silent], None, Err(SILENT), vec![com5(false), com5(true)]),
            (vec![&silent, &late], None, Err(failed), vec![com5(false), com5(true)]),
            (vec![&silent, &closed], None, Err(failed), vec![com5(false), com5(true)]),
            // The reset gave the tablet a new port, or it stayed away.
            (vec![&silent, &cut, &sent], Some("COM9"), Ok("COM9"), vec![com5(false), com5(true), com9.clone()]),
            (vec![&silent, &cut, &silent], Some("COM9"), Err(SILENT), vec![com5(false), com5(true), com9.clone()]),
            (vec![&silent, &cut, &cut], Some("COM9"), Err(failed), vec![com5(false), com5(true), com9]),
            (vec![&silent, &cut], None, Err(edl::LINK_LOST), vec![com5(false), com5(true)]),
        ] {
            let scripts: Vec<_> = scripts.into_iter().cloned().collect();
            let (result, made, shown) = tries(&scripts, back, true);
            match (&result, want) {
                (Ok(port), Ok(want)) => assert_eq!(port, want),
                (Err(e), Err(want)) => assert!(e.to_string().starts_with(want), "{e} {scripts:?}"),
                _ => panic!("{result:?} {scripts:?}"),
            }
            assert_eq!(made, calls, "{scripts:?}");
            // Each try is on the screen, and the note stands between the first two.
            assert_eq!(shown.matches("tool=powershell exit=").count(), calls.len(), "{shown}");
            assert_eq!(shown.matches(RESET).count(), usize::from(calls.len() > 1), "{shown}");
            if calls.len() > 1 {
                let (before, after) = shown.split_once(RESET).unwrap();
                assert!(before.contains("] 12:01:30: ERROR") && after.contains("tool=powershell start"));
            }
        }
        // Another device since: nothing more is sent.
        let (result, made, _) = tries(&[silent], None, false);
        assert_eq!(result.unwrap_err().to_string(), edl::CHANGED);
        assert_eq!(made.len(), 1);
    }

    #[test]
    fn a_stop_counts_between_and_during_the_tries() {
        for during in [false, true] {
            let ctl = prewrite::Control::default();
            let calls = std::cell::Cell::new(0);
            let (tx, _) = mpsc::channel();
            let started = Instant::now();
            let e = ctl
                .run(prewrite::Phase::Loader, || {
                    let command = |_: &_, reset: bool| {
                        calls.set(calls.get() + 1);
                        assert_eq!(reset, calls.get() == 2);
                        let mut c = ps();
                        if reset {
                            c.arg("Start-Sleep 60");
                            let other = ctl.clone();
                            thread::spawn(move || {
                                thread::sleep(Duration::from_secs(1));
                                assert!(other.cancel(prewrite::Phase::Loader));
                            });
                        } else {
                            c.arg(format!("{WAIT}{NOTHING}"));
                        }
                        c
                    };
                    let check = |_: &_| {
                        assert!(during || ctl.cancel(prewrite::Phase::Loader));
                        Ok(())
                    };
                    send_loader(edl::fixture("COM5", 1), command, check, |_| panic!(), &tx, &ctl).map(|_| ())
                })
                .unwrap_err();
            assert!(e.to_string().starts_with("EDL 작업을 중단했습니다"), "{e}");
            assert_eq!(calls.get(), if during { 2 } else { 1 });
            assert!(started.elapsed() < Duration::from_secs(40));
        }
    }

    #[test]
    fn the_retry_is_explained_in_every_language() {
        let table = Languages::parse(include_str!("languages.txt")).unwrap();
        for text in [RESET, BACK, SILENT, XML_ACTIVE, LOADER_TIMEOUT, RESET_TIMEOUT, edl::LINK_LOST] {
            for i in 1..table.names.len() {
                let shown = table.translate(i, text);
                assert!(shown.contains("9008") && !shown.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c)), "{shown}");
            }
        }
    }

    /// A pipe that behaves like a tablet in 9008, one letter for each connection.
    /// S says nothing. Z takes the reset and says nothing. X takes the reset and
    /// leaves. H hangs after the reset. R takes the reset and then the loader.
    /// N takes the loader.
    const TABLET: &str = r#"
$ErrorActionPreference='Stop'
$p=New-Object IO.Pipes.NamedPipeServerStream('tb371fc-qa-reset','InOut',1,'Message','Asynchronous')
function get($n){$b=New-Object byte[] $n;$o=0;while($o -lt $n){$k=$p.Read($b,$o,$n-$o);if($k -eq 0){throw 'closed'};$o+=$k};,$b}
function put($w){$b=[byte[]]($w|%{[BitConverter]::GetBytes([uint32]$_)});$p.Write($b,0,$b.Length);$p.Flush()}
foreach($mode in $modes.ToCharArray()){
 $c=$p.BeginWaitForConnection($null,$null)
 if(-not $c.AsyncWaitHandle.WaitOne(15000)){throw 'connect timeout'}
 $p.EndWaitForConnection($c)
 if('ZXRH'.Contains($mode)){$r=get 48;if($r[0] -ne 0x13 -or $r[4] -ne 48){throw 'no reset'};'reset'}
 if('SZ'.Contains($mode)){Start-Sleep -Milliseconds 300;$p.Write((New-Object byte[] 1),0,0);'silent'}
 if('RN'.Contains($mode)){
  put @(1,48,2,1,1024,0,0,0,0,0,0,0)
  $r=get 48;if($r[0] -ne 2){throw 'no answer'}
  $out=[IO.File]::Create($got);$at=0
  while($at -lt $size){$n=[Math]::Min(65536,$size-$at);put @(18,32,13,0,$at,0,$n,0);$d=get $n;$out.Write($d,0,$n);$at+=$n}
  $out.Close()
  put @(4,16,13,0);$r=get 8;if($r[0] -ne 5){throw 'no end'}
  put @(6,12,1);'loader'
 }
 if($mode -ne 'X'){try{if($p.Read((New-Object byte[] 1),0,1) -ne 0){'more'}}catch{}}
 $p.Disconnect()
}"#;

    #[test]
    #[ignore = "requires TB371FC_SAHARA with the path of the bundled QSaharaServer.exe"]
    fn the_real_tool_resets_a_pretend_tablet() {
        let program = PathBuf::from(std::env::var_os("TB371FC_SAHARA").unwrap());
        let data: Vec<u8> = (0..700_001u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        for (modes, want, seen) in [
            ("N", Ok(()), "loader"),
            ("SR", Ok(()), "silent reset loader"),
            ("SZ", Err(SILENT), "silent reset silent"),
            ("SXN", Ok(()), "silent reset loader"),
            ("SH", Err(RESET_TIMEOUT), "silent reset"),
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("tools")).unwrap();
            fs::write(root.path().join("tools").join(LOADER), &data).unwrap();
            let got = root.path().join("got.bin");
            let script = format!("$modes='{modes}';$size={};$got='{}'\n{TABLET}", data.len(), got.display());
            let mut tablet = ps().arg(script).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
            let started = Instant::now();
            while !fs::read_dir(r"\\.\pipe\").unwrap().flatten().any(|f| f.file_name() == "tb371fc-qa-reset") {
                assert!(started.elapsed() < Duration::from_secs(10) && tablet.try_wait().unwrap().is_none(), "missing test pipe");
                thread::sleep(Duration::from_millis(100));
            }
            let ctl = prewrite::Control::default();
            let mut result = Ok(());
            let shown = diagnostics::shown(|tx| {
                result = ctl.run(prewrite::Phase::Loader, || {
                    let command = |t: &_, reset| command(&program, root.path(), t, reset);
                    let again = |_: &_| {
                        thread::sleep(Duration::from_secs(1));
                        Ok(Some(edl::fixture(r"pipe\tb371fc-qa-reset", 1)))
                    };
                    let first = edl::fixture(r"pipe\tb371fc-qa-reset", 1);
                    send_loader(first, command, |_| Ok(()), again, tx, &ctl).map(|_| ())
                });
            });
            let shown: Vec<_> = shown.into_iter().map(|(_, l)| l).collect();
            if modes == "SH" {
                assert!((20..32).contains(&started.elapsed().as_secs()));
            }
            let tablet = tablet.wait_with_output().unwrap();
            let said = String::from_utf8_lossy(&tablet.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
            let errors = String::from_utf8_lossy(&tablet.stderr).into_owned();
            println!("== {modes}: {result:?} | {said} | {errors}");
            for line in shown.iter().filter(|l| !l.contains("Sahara mappings") && l.len() < 200) {
                println!("{line}");
            }
            assert_eq!(result.as_ref().map(|_| ()).map_err(|e| e.to_string()), want.map_err(str::to_owned));
            assert_eq!(said, seen, "{errors}");
            assert_eq!(shown.iter().filter(|l| l.contains(" -k ")).count(), usize::from(modes != "N"));
            assert_eq!(shown.iter().filter(|l| l.starts_with("tool=QSaharaServer exit=")).count(), modes.len());
            if want.is_ok() {
                assert!(fs::read(&got).unwrap() == data);
            } else {
                assert!(!got.exists());
            }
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
