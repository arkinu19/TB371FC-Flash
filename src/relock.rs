//! Standalone R5 Invoke-FastbootRelock. The caller holds the Fastboot scan guard.
//! Never put tool output or USB transport IDs into the UI or history.
use crate::{note, sn, tool, Result, Tx};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const REBOOT_WAIT: Duration = Duration::from_secs(25);
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const MAX_OUTPUT: u64 = 16 * 1024;
const TARGET: &str = "같은 Fastboot 기기 한 대만 연결하세요.";
const MODE: &str = "부트로더 Fastboot를 확인하지 못했습니다.";
const STATE: &str = "부트로더 잠금 상태를 확인하지 못했습니다.";
const PROINFO: &str = "proinfo 파티션을 확인하지 못했습니다.";
const SWITCHING: &str = "부트로더 Fastboot로 전환 중입니다.";
pub(crate) const ALREADY_LOCKED: &str = "이미 잠긴 상태라 재부팅을 요청했습니다.";
pub(crate) const LOCK_SENT: &str =
    "볼륨 버튼으로 LOCK THE BOOTLOADER를 선택하고 전원 버튼으로 확정하세요.";
pub(crate) const UNCONFIRMED: &str =
    "리락 결과를 확인할 수 없습니다. 태블릿 화면과 잠금 상태를 확인하세요.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op<'a> {
    List,
    GetVar(&'a str, &'a str),
    RebootBootloader(&'a str),
    Reboot(&'a str),
    Lock(&'a str),
}

impl Op<'_> {
    fn command(self, cmd: &mut Command) -> Duration {
        let seconds = match self {
            Self::List => {
                cmd.arg("devices");
                3
            }
            Self::GetVar(id, var) => {
                cmd.args(["-s", id, "getvar", var]);
                10
            }
            Self::RebootBootloader(id) => {
                cmd.args(["-s", id, "reboot", "bootloader"]);
                15
            }
            Self::Reboot(id) => {
                cmd.args(["-s", id, "reboot"]);
                15
            }
            Self::Lock(id) => {
                cmd.args(["-s", id, "flashing", "lock"]);
                30
            }
        };
        Duration::from_secs(seconds)
    }
}

#[derive(Clone, Debug)]
struct Reply {
    ok: bool,
    output: String,
}

// Fastboot writes getvar and command receipts to stderr. Drain both pipes while
// the child is running, including on failure. A timeout never counts as OKAY.
fn drain(reader: impl Read + Send + 'static) -> thread::JoinHandle<Option<String>> {
    thread::spawn(move || {
        let mut text = String::new();
        reader.take(MAX_OUTPUT + 1).read_to_string(&mut text).ok()?;
        Some(text)
    })
}

fn execute(cmd: &mut Command, limit: Duration) -> Option<Reply> {
    if limit.is_zero() {
        return None;
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let out = drain(child.stdout.take()?);
    let err = drain(child.stderr.take()?);
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < limit => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let stdout = out.join().ok()??;
    let stderr = err.join().ok()??;
    if stdout.len() + stderr.len() > MAX_OUTPUT as usize {
        return None;
    }
    Some(Reply {
        ok: status.success(),
        output: format!("{stdout}\n{stderr}"),
    })
}

fn lines(output: &str) -> impl Iterator<Item = &str> {
    output
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.strip_prefix("(bootloader)").unwrap_or(s).trim())
}

impl Reply {
    // A partition-size key itself contains a colon. Consume the entire key.
    fn var(&self, key: &str) -> Option<&str> {
        if !self.ok || !sn::clean(&self.output) {
            return None;
        }
        let mut values = lines(&self.output).filter(|s| !sn::summary(s) && !sn::ok(s));
        let line = values.next()?;
        if values.next().is_some() || !line.get(..key.len())?.eq_ignore_ascii_case(key) {
            return None;
        }
        let v = line[key.len()..].strip_prefix(':')?.trim();
        (!v.is_empty()).then_some(v)
    }

    fn userspace(&self) -> Option<bool> {
        match self.var("is-userspace") {
            Some(v) if v.eq_ignore_ascii_case("yes") => Some(true),
            Some(v) if v.eq_ignore_ascii_case("no") => Some(false),
            // Older bootloaders may explicitly reject this variable. Do not
            // treat a lost link, a blank reply or conflicting values as "no".
            None if !self.ok => {
                let mut errors = lines(&self.output)
                    .filter(|s| !sn::summary(s) && *s != "fastboot: error: Command failed");
                let line = errors.next()?.to_ascii_lowercase();
                let reason = line
                    .strip_prefix("getvar:is-userspace ")
                    .unwrap_or(&line)
                    .trim_start()
                    .strip_prefix("failed (remote: ")?
                    .trim_end_matches(')')
                    .trim_matches(['\'', '"']);
                (errors.next().is_none()
                    && matches!(
                        reason,
                        "getvar variable not found"
                            | "variable not found"
                            | "unknown variable"
                            | "variable not supported"
                    ))
                .then_some(false)
            }
            _ => None,
        }
    }

    fn proinfo(&self) -> Option<u64> {
        let raw = self.var("partition-size:proinfo")?;
        let hex = raw
            .strip_prefix("0x")
            .or_else(|| raw.strip_prefix("0X"))
            .unwrap_or(raw);
        if !hex.bytes().all(|ch| ch.is_ascii_hexdigit()) {
            return None;
        }
        u64::from_str_radix(hex, 16).ok().filter(|size| *size > 0)
    }

    fn accepted(&self) -> bool {
        // R5 accepts exit 0 OR an OKAY receipt. Explicit failures take priority.
        let text = self.output.trim();
        (text.is_empty() && self.ok) || (sn::clean(text) && (self.ok || lines(text).any(sn::ok)))
    }
}

fn same_device(list: &Reply, id: &str) -> bool {
    list.ok && sn::single(&list.output).as_deref() == Some(id)
}

fn workflow(
    link: Option<&sn::Link>,
    mut run: impl FnMut(Op<'_>, Option<Instant>) -> Option<Reply>,
    mut wait: impl FnMut(Duration),
    mut progress: impl FnMut(f32, &str),
) -> Result<String> {
    let id = run(Op::List, None)
        .filter(|r| r.ok)
        .and_then(|r| sn::single(&r.output))
        .ok_or(TARGET)?;
    if link.is_some_and(|proof| !proof.same_device(&id)) {
        return Err(TARGET.into());
    }
    let mode = Op::GetVar(&id, "is-userspace");
    if run(mode, None).and_then(|r| r.userspace()).ok_or(MODE)? {
        progress(0.25, SWITCHING);
        // A reboot can drop USB before the receipt arrives. Only a new
        // bootloader observation on this same target proves the switch.
        let _ = run(Op::RebootBootloader(&id), None);
        let deadline = Instant::now() + REBOOT_WAIT;
        let mut switched = false;
        for _ in 0..REBOOT_WAIT.as_secs() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            wait(POLL_INTERVAL.min(remaining));
            let Some(list) = run(Op::List, Some(deadline)).filter(|r| r.ok) else {
                continue;
            };
            if list.output.trim().is_empty() {
                continue;
            }
            if !same_device(&list, &id) {
                return Err(TARGET.into());
            }
            if run(mode, Some(deadline)).and_then(|r| r.userspace()) == Some(false) {
                switched = true;
                break;
            }
        }
        if !switched {
            return Err(MODE.into());
        }
    }

    // R5 TB371FC bootloaders also report "spinel". The generic Qualcomm
    // platform "kona" requires a verified ADB transition from this same tablet.
    let product = run(Op::GetVar(&id, "product"), None);
    let model = product
        .as_ref()
        .and_then(|r| r.var("product"))
        .unwrap_or_default();
    if !(model.eq_ignore_ascii_case("TB371FC")
        || model.eq_ignore_ascii_case("spinel")
        || (model.eq_ignore_ascii_case("kona") && link.is_some_and(|p| p.matches(&id))))
    {
        return Err("Fastboot 모델 확인 필요".into());
    }
    let state = run(Op::GetVar(&id, "unlocked"), None).ok_or(STATE)?;
    match state.var("unlocked") {
        Some(v) if v.eq_ignore_ascii_case("no") => {
            if !run(Op::Reboot(&id), None).is_some_and(|r| r.accepted()) {
                return Err("재부팅 요청에 실패했습니다.".into());
            }
            return Ok(ALREADY_LOCKED.into());
        }
        Some(v) if v.eq_ignore_ascii_case("yes") => {}
        _ => return Err(STATE.into()),
    }
    run(Op::GetVar(&id, "partition-size:proinfo"), None)
        .and_then(|r| r.proinfo())
        .ok_or(PROINFO)?;
    if !run(Op::List, None).is_some_and(|r| same_device(&r, &id)) {
        return Err(TARGET.into());
    }
    progress(0.9, "부트로더 잠금 명령 전송 중입니다.");
    if !run(Op::Lock(&id), None).is_some_and(|r| r.accepted()) {
        return Err(UNCONFIRMED.into());
    }
    Ok(LOCK_SENT.into())
}

pub(crate) fn run(link: Option<&sn::Link>, tx: &Tx) -> Result<String> {
    workflow(
        link,
        |op, deadline| {
            let mut cmd = tool("fastboot.exe");
            let limit = op.command(&mut cmd);
            execute(
                &mut cmd,
                deadline.map_or(limit, |end| {
                    limit.min(end.saturating_duration_since(Instant::now()))
                }),
            )
        },
        thread::sleep,
        |p, msg| note(tx, p, msg),
    )
}

#[cfg(test)]
mod tests;
