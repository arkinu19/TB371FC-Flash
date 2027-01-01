use super::*;

fn reply(ok: bool, output: &str) -> Reply {
    Reply {
        ok,
        output: output.into(),
    }
}

#[test]
fn selectors_arguments_and_timeouts_match_r5() {
    for (op, args, seconds) in [
        (Op::List, "devices", 3),
        (
            Op::GetVar("USB", "partition-size:proinfo"),
            "-s USB getvar partition-size:proinfo",
            10,
        ),
        (Op::RebootBootloader("USB"), "-s USB reboot bootloader", 15),
        (Op::Reboot("USB"), "-s USB reboot", 15),
        (Op::Lock("USB"), "-s USB flashing lock", 30),
    ] {
        let mut cmd = Command::new("fake");
        assert_eq!(op.command(&mut cmd), Duration::from_secs(seconds));
        assert!(cmd.get_args().eq(args.split_whitespace()));
    }
}

#[test]
fn reads_stderr_and_stops_a_stalled_child_even_after_okay() {
    let read = execute(
        crate::ps().arg("[Console]::Error.WriteLine('unlocked: yes')"),
        Duration::from_secs(10),
    )
    .unwrap();
    assert_eq!(read.var("unlocked"), Some("yes"));
    let start = Instant::now();
    let mut stalled = crate::ps();
    stalled.arg("[Console]::Error.WriteLine('OKAY'); Start-Sleep -Seconds 30");
    let late = execute(&mut stalled, Duration::from_secs(2)).unwrap();
    assert!(!late.ok);
    assert!(late.accepted());
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_app_requires_one_fastboot_device_before_starting() {
    assert!(device(None).unwrap().is_none());
    assert!(device(Some(reply(true, ""))).unwrap().is_none());
    assert!(device(Some(reply(true, "A fastboot\nB fastboot"))).is_err());
    assert_eq!(
        device(Some(reply(true, "A\tfastboot\n")))
            .unwrap()
            .as_deref(),
        Some("A")
    );
}

#[test]
fn getvar_uses_the_first_matching_name_and_the_whole_partition_key() {
    let output = reply(
        false,
        "other: no\n UNLOCKED: Yes \nunlocked: no\npartition-size:proinfo: 0x1000",
    );
    assert_eq!(output.var("unlocked"), Some("Yes"));
    assert_eq!(output.var("partition-size:proinfo"), Some("0x1000"));
    assert_eq!(output.var("is-userspace"), None);
}

#[test]
fn no_proinfo_never_sends_lock() {
    for missing in [
        None,
        Some(reply(false, "FAILED (remote: 'not found')")),
        Some(reply(
            true,
            "partition-size:proinfo: \nFinished. Total time: 0.001s",
        )),
        Some(reply(true, "partition-size:rawdump: 0x8000000")),
    ] {
        let mut steps = 0;
        let result = invoke(
            "MOCK_USB".into(),
            |op| {
                steps += 1;
                match op {
                    Op::GetVar(_, "is-userspace") => Some(reply(true, "is-userspace: no")),
                    Op::GetVar(_, "unlocked") => Some(reply(true, "unlocked: yes")),
                    Op::GetVar(_, "partition-size:proinfo") => missing.clone(),
                    _ => panic!("unexpected {op:?}"),
                }
            },
            |_| panic!("not fastbootd"),
            |_, _| {},
        );
        assert_eq!(result.unwrap_err().to_string(), PROINFO);
        assert_eq!(steps, 3);
    }
}

#[test]
fn multiple_devices_on_reconnect_stop_before_lock() {
    let result = invoke(
        "MOCK_USB".into(),
        |op| match op {
            Op::GetVar(_, "is-userspace") => Some(reply(true, "is-userspace: yes")),
            Op::RebootBootloader(_) => None,
            Op::List => Some(reply(true, "MOCK_USB fastboot\nOTHER fastboot")),
            _ => panic!("unexpected {op:?}"),
        },
        |_| {},
        |_, _| {},
    );
    assert_eq!(result.unwrap_err().to_string(), TARGET);
}

// Offline calls recorded from Get-FastbootVar and Invoke-FastbootRelock in
// TB371FC_R5_Flasher.ps1 (89c49ee3e6a44f12…). No device or vendor binary is used.
#[test]
fn replay_r5_command_sequences_and_results() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("r5_cases.json")).unwrap();
    assert!(cases.len() >= 14);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let steps = case["steps"].as_array().unwrap();
        let mut cursor = steps.iter();
        let mut waits = 0;
        let mut locks = 0;
        let outcome = invoke(
            "MOCK_USB".into(),
            |op| {
                let step = cursor
                    .next()
                    .unwrap_or_else(|| panic!("{name} extra command {op:?}"));
                let mut cmd = Command::new("fake");
                let timeout = op.command(&mut cmd);
                let args = cmd
                    .get_args()
                    .map(|v| v.to_str().unwrap())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert_eq!(args, step["args"].as_str().unwrap(), "{name}");
                assert_eq!(
                    timeout.as_secs(),
                    step["seconds"].as_u64().unwrap(),
                    "{name}"
                );
                locks += usize::from(matches!(op, Op::Lock(_)));
                Some(reply(
                    step["ok"].as_bool().unwrap(),
                    step["output"].as_str().unwrap(),
                ))
            },
            |duration| {
                assert_eq!(duration, Duration::from_secs(1));
                waits += 1;
            },
            |_, msg| assert!(!msg.contains("MOCK_")),
        );
        assert!(cursor.next().is_none(), "{name} missing command");
        assert!(locks <= 1, "{name}");
        assert_eq!(
            waits,
            steps.iter().filter(|s| s["args"] == "devices").count(),
            "{name}"
        );
        assert_eq!(
            outcome.is_ok(),
            case["success"].as_bool().unwrap(),
            "{name}"
        );
        if let Ok(message) = outcome {
            assert_eq!(
                message,
                if locks == 1 {
                    LOCK_SENT
                } else {
                    ALREADY_LOCKED
                },
                "{name}"
            );
        }
        println!(
            "PASS {name} steps={} waits={waits} lock={locks}",
            steps.len()
        );
    }
}

#[test]
fn relock_messages_translate_in_all_bundled_languages() {
    let table = crate::Languages::parse(include_str!("../languages.txt")).unwrap();
    for message in [
        TARGET,
        MODE,
        PROINFO,
        SWITCHING,
        ALREADY_LOCKED,
        LOCK_SENT,
        UNCONFIRMED,
        "부트로더 잠금 명령 전송 중입니다.",
    ] {
        for lang in 1..7 {
            let translated = table.translate(lang, message);
            assert!(
                !translated.chars().any(|c| ('가'..='힣').contains(&c)),
                "{lang}: {translated}"
            );
        }
    }
}
