use super::*;
use std::{
    cell::Cell,
    process::Stdio,
    time::{SystemTime, UNIX_EPOCH},
};

/// Offline named-pipe tablet that sends an 8-byte Firehose XML prefix instead of Sahara HELLO.
const XML_PIPE: &str = r#"
$ErrorActionPreference='Stop'
$p=New-Object IO.Pipes.NamedPipeServerStream($name,'InOut',1,'Message','Asynchronous')
try{
 $c=$p.BeginWaitForConnection($null,$null)
 if(-not $c.AsyncWaitHandle.WaitOne(15000)){throw 'connect timeout'}
 $p.EndWaitForConnection($c)
 $b=[Text.Encoding]::ASCII.GetBytes('<?xml ve')
 $p.Write($b,0,$b.Length);$p.Flush();'sent'
 $buf=New-Object byte[] 1
 $r=$p.BeginRead($buf,0,1,$null,$null)
 if(-not $r.AsyncWaitHandle.WaitOne(15000)){throw 'read timeout'}
 try{if($p.EndRead($r) -gt 0){'wrote'}}catch{}
 if($p.IsConnected){$p.Disconnect()}
}finally{$p.Dispose()}"#;

#[test]
#[ignore = "requires TB371FC_SAHARA with the path of the bundled QSaharaServer.exe"]
fn real_sahara_stops_once_without_writes_when_pipe_sends_xml_prefix() {
    let program = PathBuf::from(std::env::var_os("TB371FC_SAHARA").unwrap());
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("tools")).unwrap();
    fs::write(root.path().join("tools").join(LOADER), b"dummy").unwrap();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let name = format!("tb371fc-qa-xml-{}-{stamp}", std::process::id());
    let port = format!(r"pipe\{name}");
    let mut tablet = ps()
        .arg(format!("$name='{name}'\n{XML_PIPE}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let wait = Instant::now();
    while !fs::read_dir(r"\\.\pipe\").unwrap().flatten().any(|f| f.file_name() == name.as_str()) {
        if wait.elapsed() >= Duration::from_secs(10) {
            let _ = tablet.kill();
            let _ = tablet.wait();
            panic!("named pipe {name} did not appear");
        }
        thread::sleep(Duration::from_millis(50));
    }
    let ctl = prewrite::Control::default();
    let calls = Cell::new(0usize);
    let mut result = Ok(());
    let shown = diagnostics::shown(|tx| {
        result = ctl.run(prewrite::Phase::Loader, || {
            let cmd = |t: &edl::Target, reset: bool| {
                calls.set(calls.get() + 1);
                assert!(!reset, "unexpected -k reset");
                assert_eq!(t.port, port);
                command(&program, root.path(), t, reset)
            };
            let first = edl::fixture(&port, 1);
            send_loader(first, cmd, |_| panic!("unexpected check"), |_| panic!("unexpected again"), tx, &ctl).map(|_| ())
        });
    });
    let out = tablet.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
    let errs = String::from_utf8_lossy(&out.stderr);
    let shown: Vec<_> = shown.into_iter().map(|(_, l)| l).collect();
    let log = shown.join("\n");
    assert!(out.status.success(), "{errs}");
    assert_eq!(said, "sent", "{errs}");
    assert_eq!(result.unwrap_err().to_string(), XML_ACTIVE);
    assert_eq!(calls.get(), 1);
    assert_eq!(shown.iter().filter(|l| l.starts_with("tool=QSaharaServer exit=")).count(), 1, "{log}");
    assert!(!shown.iter().any(|l| l.contains(" -k ")), "{log}");
    assert!(log.contains("1836597052") && log.contains("1702240364"), "{log}");
}
