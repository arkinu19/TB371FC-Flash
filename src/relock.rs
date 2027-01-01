//! Standalone R5 Invoke-FastbootRelock. The caller holds the Fastboot scan guard.
//! Never put tool output or USB transport IDs into the UI or history.
use crate::{note, tool, Result, Tx};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const REBOOT_POLLS: usize = 25;
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const MAX_OUTPUT: u64 = 16 * 1024;
const TARGET: &str = "해당 모드의 기기를 한 대만 연결하고 USB 승인을 확인하세요.";
const MODE: &str = "부트로더 Fastboot를 확인하지 못했습니다.";
const PROINFO: &str =
    "proinfo 파티션을 확인할 수 없어 리락을 중단했습니다. 파티션 표는 변경하지 않았습니다.";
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
// the child is running. R5 checks for OKAY even if the process exits late.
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
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < limit => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let stdout = out.join().ok()??;
    let stderr = err.join().ok()??;
    if stdout.len() + stderr.len() > MAX_OUTPUT as usize {
        return None;
    }
    Some(Reply {
        ok,
        output: format!("{stdout}\n{stderr}"),
    })
}

impl Reply {
    // Get-FastbootVar reads the first matching line of combined stdout/stderr.
    // The key can contain a colon. A failed getvar may still have printed a value.
    fn var(&self, key: &str) -> Option<&str> {
        self.output.lines().find_map(|line| {
            let line = line.trim_start();
            if !line.get(..key.len())?.eq_ignore_ascii_case(key) {
                return None;
            }
            let value = line[key.len()..].strip_prefix(':')?.trim();
            (!value.is_empty()).then_some(value)
        })
    }

    fn accepted(&self) -> bool {
        self.ok || self.output.to_ascii_uppercase().contains("OKAY")
    }
}

// The app asks the owner to connect just one tablet and enter LOCK. Fastbootd
// and the bootloader can enumerate under different USB transport identifiers.
fn device(list: Option<Reply>) -> Result<Option<String>> {
    let Some(list) = list else { return Ok(None) };
    let mut devices = list.output.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let id = words.next()?;
        (words.next()?.eq_ignore_ascii_case("fastboot")).then_some(id)
    });
    let first = devices.next();
    if devices.next().is_some() {
        return Err(TARGET.into());
    }
    Ok(first.map(str::to_owned))
}

fn is_userspace(reply: Option<Reply>) -> bool {
    reply
        .as_ref()
        .and_then(|r| r.var("is-userspace"))
        .is_some_and(|v| v.eq_ignore_ascii_case("yes"))
}

// Mirrors Invoke-FastbootRelock only. Do not prepare a GPT, start an EDL job,
// or require a product value or a previous ADB session here.
fn invoke(
    mut id: String,
    mut run: impl FnMut(Op<'_>) -> Option<Reply>,
    mut wait: impl FnMut(Duration),
    mut progress: impl FnMut(f32, &str),
) -> Result<String> {
    if is_userspace(run(Op::GetVar(&id, "is-userspace"))) {
        progress(0.25, SWITCHING);
        let _ = run(Op::RebootBootloader(&id));
        let mut bootloader = None;
        for _ in 0..REBOOT_POLLS {
            wait(POLL_INTERVAL);
            if let Some(candidate) = device(run(Op::List))? {
                if !is_userspace(run(Op::GetVar(&candidate, "is-userspace"))) {
                    bootloader = Some(candidate);
                    break;
                }
            }
        }
        id = bootloader.ok_or(MODE)?;
    }

    // In R5 only an explicit "no" takes the already-locked branch.
    let state = run(Op::GetVar(&id, "unlocked"));
    if state
        .as_ref()
        .and_then(|r| r.var("unlocked"))
        .is_some_and(|v| v.eq_ignore_ascii_case("no"))
    {
        let _ = run(Op::Reboot(&id));
        return Ok(ALREADY_LOCKED.into());
    }

    // R5 tests whether the variable has a value. It does not parse a size or
    // try to create the partition. No value means no lock command.
    let partition = run(Op::GetVar(&id, "partition-size:proinfo"));
    partition
        .as_ref()
        .and_then(|r| r.var("partition-size:proinfo"))
        .ok_or(PROINFO)?;
    progress(0.9, "부트로더 잠금 명령 전송 중입니다.");
    if !run(Op::Lock(&id)).is_some_and(|r| r.accepted()) {
        return Err(UNCONFIRMED.into());
    }
    Ok(LOCK_SENT.into())
}

fn fastboot(op: Op<'_>) -> Option<Reply> {
    let mut cmd = tool("fastboot.exe");
    let limit = op.command(&mut cmd);
    execute(&mut cmd, limit)
}

pub(crate) fn run(tx: &Tx) -> Result<String> {
    let id = device(fastboot(Op::List))?.ok_or(TARGET)?;
    invoke(id, fastboot, thread::sleep, |p, msg| note(tx, p, msg))
}

#[cfg(test)]
mod tests;
