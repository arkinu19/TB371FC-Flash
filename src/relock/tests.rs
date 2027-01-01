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
    assert!(execute(&mut stalled, Duration::from_secs(2)).is_none());
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn userspace_classification_accepts_only_explicit_states() {
    assert_eq!(
        reply(true, "is-userspace: YES\nFinished. Total time: 0.001s").userspace(),
        Some(true)
    );
    assert_eq!(
        reply(true, "(bootloader) is-userspace: no\nOKAY [  0.001s]").userspace(),
        Some(false)
    );
    for unsupported in [
        "getvar:is-userspace FAILED (remote: 'GetVar Variable Not found')\nFinished. Total time: 0.001s",
        "getvar:is-userspace FAILED (remote: 'Variable not found')\nfastboot: error: Command failed",
        "FAILED (remote: 'Unknown variable')",
    ] {
        assert_eq!(reply(false,unsupported).userspace(), Some(false), "{unsupported}");
    }
    for invalid in [
        "",
        "is-userspace:\nFinished. Total time: 0.001s",
        "is-userspace: maybe",
        "is-userspace: yes\nis-userspace: no",
        "FAILED (status read failed (Too many links))",
        "FAILED (remote: 'unknown command')",
        "< waiting for any device >",
        "is-userspace: yes\nFAILED (remote: 'GetVar Variable Not found')",
    ] {
        for status in [false, true] {
            assert_eq!(reply(status, invalid).userspace(), None, "{invalid}");
        }
    }
}

#[test]
fn proinfo_must_have_a_nonzero_size() {
    for (s, size) in [("0x300000", 0x300000), ("0X10", 0x10), ("010", 16)] {
        let text =
            format!("(bootloader) partition-size:proinfo: {s}\nFinished. Total time: 0.001s");
        assert_eq!(reply(true, &text).proinfo(), Some(size));
        assert_eq!(reply(false, &text).proinfo(), None);
    }
    for bad in [
        "0x0",
        "0",
        "",
        "nothex",
        "0x0x1",
        "+10",
        "0x10000000000000000",
    ] {
        assert_eq!(
            reply(true, &format!("partition-size:proinfo: {bad}")).proinfo(),
            None
        );
    }
}

const LIST: &str = "MOCK_USB\tfastboot";
const BOOT: &str = "is-userspace: no";
const USER: &str = "is-userspace: yes";
const MODEL: &str = "product: spinel";
const OPEN: &str = "unlocked: yes";
const SIZE: &str = "partition-size:proinfo: 0x300000";
const OK: &str = "OKAY [ 0.031s]\nFinished. Total time: 0.032s";
const DIRECT: &[&str] = &[LIST, BOOT, MODEL, OPEN, SIZE, LIST, OK];

fn simulate(
    script: &[&str],
    fault: Option<(usize, Option<Reply>)>,
) -> (Vec<String>, Result<String>) {
    simulate_link(script, fault, None)
}

fn simulate_link(
    script: &[&str],
    fault: Option<(usize, Option<Reply>)>,
    link: Option<&sn::Link>,
) -> (Vec<String>, Result<String>) {
    let mut calls = Vec::new();
    let res = workflow(
        link,
        |op, deadline| {
            let step = calls.len();
            let mut cmd = Command::new("fake");
            op.command(&mut cmd);
            let args = cmd
                .get_args()
                .map(|v| v.to_str().unwrap())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(args == "devices" || args.starts_with("-s MOCK_USB "));
            if deadline.is_some() {
                assert!(matches!(op, Op::List | Op::GetVar(_, "is-userspace")));
            }
            calls.push(args.trim_start_matches("-s MOCK_USB ").to_owned());
            if let Some((_, r)) = fault.as_ref().filter(|(pos, _)| *pos == step) {
                return r.clone();
            }
            Some(reply(true, script[step]))
        },
        |duration| assert!(duration <= POLL_INTERVAL),
        |_, msg| assert!(!msg.contains("MOCK_USB")),
    );
    let msg = match &res {
        Ok(m) => m.clone(),
        Err(e) => e.to_string(),
    };
    assert!(!msg.contains("MOCK_USB") && !msg.contains("RAW_SECRET"));
    (calls, res)
}

#[test]
fn only_a_fresh_adb_link_can_identify_a_generic_platform() {
    let fresh = sn::Link::for_relock_test("MOCK_USB", Duration::ZERO);
    let old = sn::Link::for_relock_test("MOCK_USB", Duration::from_secs(601));
    let other = sn::Link::for_relock_test("OTHER", Duration::ZERO);
    let kona = || Some((2, Some(reply(true, "product: kona"))));
    assert_eq!(
        simulate_link(DIRECT, kona(), Some(&fresh)).1.unwrap(),
        LOCK_SENT
    );
    assert!(simulate_link(DIRECT, kona(), Some(&old)).1.is_err());
    assert_eq!(
        simulate_link(DIRECT, None, Some(&old)).1.unwrap(),
        LOCK_SENT
    );
    let (calls, result) = simulate_link(DIRECT, None, Some(&other));
    assert_eq!(calls, ["devices"]);
    assert!(result.is_err());
}

#[test]
fn normal_bootloader_relock_order_and_single_lock() {
    for model in [MODEL, "product: TB371FC"] {
        let (calls, result) = simulate(DIRECT, Some((2, Some(reply(true, model)))));
        assert_eq!(result.unwrap(), LOCK_SENT);
        assert_eq!(
            calls,
            [
                "devices",
                "getvar is-userspace",
                "getvar product",
                "getvar unlocked",
                "getvar partition-size:proinfo",
                "devices",
                "flashing lock"
            ]
        );
    }
}

#[test]
fn already_locked_only_reboots_and_never_locks() {
    let script = [LIST, BOOT, MODEL, "unlocked: no", "Rebooting\nOKAY"];
    let (calls, result) = simulate(&script, None);
    assert_eq!(result.unwrap(), ALREADY_LOCKED);
    assert_eq!(
        calls,
        [
            "devices",
            "getvar is-userspace",
            "getvar product",
            "getvar unlocked",
            "reboot"
        ]
    );
    assert!(simulate(&script, Some((4, None))).1.is_err());
}

#[test]
fn fastbootd_waits_for_the_same_device_in_bootloader() {
    let script = [
        LIST, USER, OK, "", LIST, USER, LIST, BOOT, MODEL, OPEN, SIZE, LIST, OK,
    ];
    let (calls, result) = simulate(&script, None);
    assert_eq!(result.unwrap(), LOCK_SENT);
    assert_eq!(
        calls,
        [
            "devices",
            "getvar is-userspace",
            "reboot bootloader",
            "devices",
            "devices",
            "getvar is-userspace",
            "devices",
            "getvar is-userspace",
            "getvar product",
            "getvar unlocked",
            "getvar partition-size:proinfo",
            "devices",
            "flashing lock"
        ]
    );
    for receipt in [None, Some(reply(false, "FAILED (Status read failed)"))] {
        let (attempt, result) = simulate(&script, Some((2, receipt)));
        assert_eq!(result.unwrap(), LOCK_SENT);
        assert_eq!(attempt, calls);
    }
    for fault in [
        (4, Some(reply(true, "OTHER\tfastboot"))),
        (4, Some(reply(true, "MOCK_USB fastboot\nOTHER fastboot"))),
    ] {
        let (calls, result) = simulate(&script, Some(fault));
        assert!(result.is_err() && !calls.iter().any(|s| s == "flashing lock"));
    }
    let mut missing = vec![LIST, USER, OK];
    missing.extend([""; 25]);
    let (calls, result) = simulate(&missing, Some((2, None)));
    assert!(result.is_err());
    assert_eq!(calls.len(), missing.len());
    assert!(calls[3..].iter().all(|s| s == "devices"));
}

#[test]
fn relock_messages_translate_in_all_bundled_languages() {
    let table = crate::Languages::parse(include_str!("../languages.txt")).unwrap();
    for message in [
        TARGET,
        MODE,
        STATE,
        PROINFO,
        SWITCHING,
        ALREADY_LOCKED,
        LOCK_SENT,
        UNCONFIRMED,
        "Fastboot 모델 확인 필요",
        "재부팅 요청에 실패했습니다.",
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

#[test]
fn failed_checks_never_send_lock_or_log_ids() {
    let check = |step, fault| {
        let (calls, result) = simulate(DIRECT, Some((step, fault)));
        assert!(result.is_err());
        assert_eq!(calls.len(), step + 1);
        assert!(!calls.iter().any(|s| s == "flashing lock"));
    };
    for step in 0..6 {
        for fault in [
            None,
            Some(reply(true, "")),
            Some(reply(false, "FAILED RAW_SECRET")),
        ] {
            check(step, fault);
        }
    }
    for (step, text) in [
        (0, "MOCK_USB fastboot\nOTHER fastboot"),
        (1, "is-userspace: maybe"),
        (2, "product: kona"),
        (2, "product: TB320FC"),
        (2, "product: TB371FC\nproduct: spinel"),
        (3, "unlocked: unknown"),
        (3, "unlocked: yes\nunlocked: no"),
        (4, "partition-size:proinfo: 0x0"),
        (5, "OTHER fastboot"),
        (5, "MOCK_USB fastboot\nOTHER fastboot"),
    ] {
        check(step, Some(reply(true, text)));
    }
}

#[test]
fn lock_receipt_is_not_a_completed_relock_and_is_never_retried() {
    for (response, accepted) in [
        (Some(reply(true, "")), true),
        (Some(reply(false, OK)), true),
        (Some(reply(true, "OKAY\nFAILED RAW_SECRET")), false),
        (Some(reply(false, "error")), false),
        (None, false),
    ] {
        let (calls, result) = simulate(DIRECT, Some((6, response)));
        assert_eq!(calls.iter().filter(|s| *s == "flashing lock").count(), 1);
        if accepted {
            assert_eq!(result.unwrap(), LOCK_SENT);
        } else {
            assert_eq!(result.unwrap_err().to_string(), UNCONFIRMED);
        }
    }
}
