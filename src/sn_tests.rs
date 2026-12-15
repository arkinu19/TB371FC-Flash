use super::*;
const WRITTEN:&str="Sending 'unlock' (1 KB)  OKAY [  0.008s]\nWriting 'unlock'  OKAY [  0.012s]\nFinished. Total time: 0.02s";
const DONE: &str = "OKAY [  0.031s]\nFinished. Total time: 0.03s";
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join(NAME);
    fs::write(&path, b"NOT A TOKEN / synthetic unit test").unwrap();
    (d, path)
}
#[test]
fn seven_locales_no_empty_strings() {
    let raw = include_str!("sn_labels.txt");
    assert_eq!(raw.lines().count(), Policy as usize + 1);
    for line in raw.lines() {
        let words: Vec<_> = line.split('|').collect();
        assert_eq!(words.len(), 7);
        assert!(words.iter().all(|s| !s.trim().is_empty()));
    }
}
#[test]
fn permission_requires_explicit_fresh_selection() {
    let mut s = Selection::default();
    assert!(!s.consent(true, "UNLOCK"));
    let (_dir, p) = fixture();
    s.token = Some(Token::select(p).unwrap());
    for word in ["", "LOCK", "unlock", "TB371FC", "UNLOCK"] {
        for ack in [false, true] {
            assert_eq!(s.consent(ack, word), ack && word == "UNLOCK");
        }
    }
    assert!(s.take().is_some());
    assert!(!s.consent(true, "UNLOCK"));
}
#[test]
fn reject_wrong_name_empty_missing_and_oversize() {
    let (d, p) = fixture();
    for name in ["other.img", "sn.img.txt", "sn.img.bak"] {
        let other = d.path().join(name);
        fs::copy(&p, &other).unwrap();
        assert!(Token::select(other).is_err());
    }
    assert!(Token::select(d.path().join("missing").join(NAME)).is_err());
    fs::write(&p, []).unwrap();
    assert!(Token::select(p.clone()).is_err());
    fs::File::create(&p).unwrap().set_len(MAX + 1).unwrap();
    assert!(Token::select(p).is_err());
}
#[test]
fn changed_after_pick_cannot_issue_even_a_query() {
    let (_dir, p) = fixture();
    let t = Token::select(p.clone()).unwrap();
    fs::write(&p, b"NOT A TOKEN / synthetic unit TEST").unwrap();
    assert_eq!(
        workflow(t, None, |_| panic!("unexpected query"), |_, _| {}),
        Err(Changed)
    );
}
#[test]
fn metadata_is_not_quoted_in_log() {
    let state = display_devices(
        [
            Ok("PRIVATE_ID".into()),
            Ok("PRIVATE_ID".into()),
            Ok(String::new()),
        ],
        0,
    );
    assert!(state
        .iter()
        .all(|x| !x.as_ref().unwrap().contains("PRIVATE_ID")));
}
#[test]
fn mocked_transport_no_command_after_failure() {
    let (_dir, path) = fixture();
    let expected = [
        "list",
        "product",
        "state",
        "permission",
        "list",
        "transfer",
        "list",
        "product",
        "state",
        "permission",
        "list",
        "request",
    ];
    let exercise = |fault: usize, reply: Option<&str>| {
        let t = Token::select(path.clone()).unwrap();
        let mut calls = Vec::new();
        let mut messages = Vec::new();
        let result = workflow(
            t,
            None,
            |op| {
                let (label,response)=match op {
                Op::List=>("list","MOCK\tfastboot\n"),
                Op::Product("MOCK")=>("product","product: TB371FC\nFinished. Total time: 0.001s"),
                Op::State("MOCK")=>("state","unlocked: no\nFinished. Total time: 0.001s"),
                Op::Ability("MOCK")=>("permission","(bootloader) get_unlock_ability: 1\nOKAY [ 0.001s]\nFinished. Total time: 0.001s"),
                Op::Transfer("MOCK",p)=>{
                    assert_eq!(p,path); assert_eq!(fs::read(p).unwrap(),b"NOT A TOKEN / synthetic unit test");
                    assert!(fs::OpenOptions::new().write(true).open(p).is_err());
                    ("transfer",WRITTEN)
                }
                Op::Authorize("MOCK")=>("request",DONE),
                _=>panic!("different transport"),
            };
                let step = calls.len();
                calls.push(label);
                if step == fault {
                    reply.map(str::to_owned)
                } else {
                    Some(response.to_owned())
                }
            },
            |_, m| messages.push(m),
        );
        if fault < expected.len() {
            assert!(result.is_err(), "fault {fault}");
            assert_eq!(calls, &expected[..=fault]);
            if fault < 11 {
                assert!(!calls.contains(&"request"));
            }
        } else {
            assert_eq!(result, Ok(Accepted));
            assert_eq!(calls, expected);
            assert_eq!(messages, [Reading, Transferring, Requesting]);
        }
    };
    exercise(usize::MAX, None);
    for step in 0..expected.len() {
        exercise(step, None);
        exercise(step, Some(""))
    }
    for (pos, response) in [
        (0, "MOCK fastboot\nOTHER fastboot"),
        (0, "MOCK fastboot\nMOCK fastboot"),
        (1, "product: TB320FC"),
        (1, "product: TB371FC\nproduct: OTHER"),
        (2, "unlocked: yes"),
        (2, "unlocked: no\nunlocked: yes"),
        (3, "(bootloader) get_unlock_ability: 0"),
        (3, "OKAY"),
        (3, "get_unlock_ability: 1\nget_unlock_ability: 0"),
        (4, "OTHER fastboot"),
        (5, "Sending 'unlock' (1 KB) OKAY"),
        (5, "Writing 'unlock' OKAY"),
        (
            5,
            "Sending 'unlock' (1 KB) OKAY\nWriting 'unlock' FAILED (remote: Device mismatch)",
        ),
        (
            5,
            "Sending 'unlock' (1 KB) OKAY\n(bootloader) sn mismatch\nWriting 'unlock' OKAY",
        ),
        (
            5,
            "Sending 'unlock' (1 KB) OKAY\nWriting 'unlock' OKAY\n(bootloader) rejected",
        ),
        (5, "Sending 'unlock' (1 KB) OKAY\nWriting 'other' OKAY"),
        (
            5,
            "Sending 'unlock' (1 KB) OKAY\nWriting 'unlock' OKAY\nWriting 'unlock' OKAY",
        ),
        (6, "OTHER fastboot"),
        (7, "product: TB320FC"),
        (8, "unlocked: yes"),
        (9, "get_unlock_ability: 0"),
        (10, "OTHER fastboot"),
        (11, "FAILED"),
        (11, "OKAY\nFAILED"),
        (11, "OKAY\nOKAY"),
    ] {
        exercise(pos, Some(response));
    }
}

#[test]
fn chipset_not_model() {
    assert!(Link::bind("USB-A", "OTHER").is_err());
    assert!(Link::bind("emulator-5554", "TB371FC").is_err());
    assert!(Link::bind("net:port", "TB371FC").is_err());
    assert!(Link::bind("000000", "TB371FC").is_err());
    let mut link = Link::bind("USB-A", "TB371FC").unwrap_or_else(|_| panic!("test"));
    assert!(matches_model("product: TB371FC", "USB-A", None));
    assert!(!matches_model("product: kona", "USB-A", None));
    assert!(matches_model("product: kona", "USB-A", Some(&link)));
    assert!(!matches_model("product: kona", "USB-B", Some(&link)));
    assert!(!matches_model("product: TB371FC", "USB-B", Some(&link)));
    assert!(!matches_model("product: spinel", "USB-A", Some(&link)));
    assert!(!matches_model(
        "product: kona\nproduct: TB371FC",
        "USB-A",
        Some(&link)
    ));
    link.time -= Duration::from_secs(601);
    assert!(!matches_model("product: kona", "USB-A", Some(&link)));
}
#[test]
fn product_must_not_change_after_upload() {
    let (_d, p) = fixture();
    let mut seen = 0;
    let result = workflow(
        Token::select(p).unwrap(),
        Some(Link::bind("MOCK", "TB371FC").unwrap()),
        |op| match op {
            Op::List => Some("MOCK fastboot".into()),
            Op::Product(_) => {
                seen += 1;
                Some(
                    if seen == 1 {
                        "product: kona"
                    } else {
                        "product: TB371FC"
                    }
                    .into(),
                )
            }
            Op::State(_) => Some("unlocked: no".into()),
            Op::Ability(_) => Some("get_unlock_ability: 1".into()),
            Op::Transfer(_, _) => Some(WRITTEN.into()),
            Op::Authorize(_) => panic!("should not authorize after model change"),
        },
        |_, _| {},
    );
    assert_eq!(seen, 2);
    assert_eq!(result, Err(Wrong));
}
