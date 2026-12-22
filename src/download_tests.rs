use super::*;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
fn server(len: u64, start: u64, slow: bool) -> (Job, thread::JoinHandle<()>) {
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let SocketAddr::V4(addr) = tcp.local_addr().unwrap() else {
        unreachable!()
    };
    tcp.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let clock = Instant::now();
        let mut conn = loop {
            if let Ok((s, _)) = tcp.accept() {
                break s;
            }
            assert!(
                clock.elapsed().as_secs() < 5,
                "curl never connected to loopback"
            );
            thread::sleep(Duration::from_millis(10));
        };
        conn.set_nonblocking(false).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        conn.set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut req = Vec::new();
        while !req.ends_with(b"\r\n\r\n") {
            let mut b = [0; 128];
            let n = conn.read(&mut b).unwrap();
            assert!(n > 0 && req.len() < 10000);
            req.extend_from_slice(&b[..n]);
        }
        let req = String::from_utf8(req).unwrap().to_ascii_lowercase();
        assert!(req.starts_with("get /part "));
        let status = if start == 0 {
            assert!(!req.contains("range: bytes="));
            "200 OK".to_string()
        } else {
            assert!(req.contains(&format!("range: bytes={start}-")));
            format!(
                "206 Partial Content\r\nContent-Range: bytes {start}-{}/{len}",
                len - 1
            )
        };
        write!(
            conn,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            len - start
        )
        .unwrap();
        let mut left = (len - start) as usize;
        let buf = [b'x'; 32768];
        while left > 0 {
            let n = left.min(buf.len());
            if conn.write_all(&buf[..n]).is_err() {
                return;
            }
            left -= n;
            if slow {
                thread::sleep(Duration::from_millis(38));
            }
        }
    });
    (
        Job {
            prewrite: Default::default(),
            current: Default::default(),
            tag: Some("fixture".to_string()),
            local: Some(addr),
        },
        handle,
    )
}
fn spec(len: u64) -> Value {
    let digest = format!("{:x}", Sha256::digest(vec![b'x'; len as usize]));
    serde_json::json!({"file":"test.zip","size":len,"parts":[digest]})
}
fn wait_and_stop(job: &Job, expected: u64) {
    let clock = Instant::now();
    loop {
        if let Some(v) = job.view().filter(|v| v.rate.is_some_and(|b| b > 0.)) {
            assert!(v.received > 0 && v.received < expected && v.seconds().is_some());
            assert_eq!(v.part.total, expected);
            assert!(job.stop());
            assert!(!job.stop());
            assert!(job.stopped());
            eprintln!(
                "Stopped at {} / {} bytes · {:.2} MiB/s · response sampled at {:?}",
                v.received,
                expected,
                v.rate.unwrap() / 1048576.,
                clock.elapsed()
            );
            break;
        }
        assert!(clock.elapsed().as_secs() < 4, "no progress");
        thread::sleep(Duration::from_millis(40));
    }
}
#[test]
fn flash_real_transport_stop_resume_and_noclobber() {
    let dir = tempfile::tempdir().unwrap();
    let n = 4 * 1024 * 1024;
    let data = spec(n);
    let (tx, _) = mpsc::channel();
    let (job, s) = server(n, 0, true);
    thread::scope(|scope| {
        let tk = scope.spawn(|| obtain(&data, dir.path(), &tx, &job).is_err());
        wait_and_stop(&job, n);
        assert!(tk.join().unwrap())
    });
    s.join().unwrap();
    let temp = dir.path().join("test.zip.001.partial");
    let offset = temp.metadata().unwrap().len();
    assert!(
        offset > 0
            && offset < n
            && !dir.path().join("test.zip").exists()
            && !dir.path().join("test.zip.001").exists()
    );
    let (retry, s) = server(n, offset, false);
    let path = obtain(&data, dir.path(), &tx, &retry).unwrap();
    s.join().unwrap();
    assert!(!temp.exists() && !retry.stop());
    assert_eq!(path.metadata().unwrap().len(), n);
    assert!(verify(&data, &path, &tx).is_ok());
    assert_eq!(fs::read(path).unwrap(), vec![b'x'; n as usize]);
}
#[test]
fn temp_transfer_success_and_checked_phase_cannot_stop() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = tempfile::NamedTempFile::new_in(dir.path())
        .unwrap()
        .into_temp_path();
    let len = 512 * 1024;
    let (job, s) = server(len, 0, false);
    let piece = Part {
        length: len,
        total: len + 500,
        before: 500,
        index: 2,
        count: 2,
    };
    job.fetch("fixture", &tmp, piece, false).unwrap();
    s.join().unwrap();
    assert_eq!(fs::read(&tmp).unwrap(), vec![b'x'; len as usize]);
    assert!(!job.stop() && job.view().unwrap().stage == Stage::Checking);
    assert!(job.view().unwrap().seconds().is_none());
    assert_eq!(job.view().unwrap().percent(), Some(100));
    job.finish();
    assert!(job.view().is_none() && !job.stop());
}
#[test]
fn resumed_speed_unknown_size_stall_and_boundary() {
    let mut m = Meter::new(5000);
    assert_eq!(m.update(Duration::from_millis(150), 6000), None);
    assert_eq!(m.update(Duration::from_secs(1), 7000), Some(2000.));
    for i in 2..=5 {
        let _ = m.update(Duration::from_secs(i), 7000);
    }
    assert_eq!(m.update(Duration::from_secs(6), 7000), Some(0.));
    let part = Part {
        length: 9000,
        total: 0,
        before: 0,
        index: 1,
        count: 1,
    };
    let job = Job::default();
    job.update(part, 7999, Some(1500.), Stage::Receiving)
        .unwrap();
    let view = job.view().unwrap();
    assert_eq!((view.seconds(), view.percent()), (None, None));
    let part = Part {
        total: 9000,
        ..part
    };
    job.update(part, 7999, Some(0.), Stage::Receiving).unwrap();
    assert!(job.view().unwrap().seconds().is_none());
    job.update(part, 8999, Some(1000.), Stage::Receiving)
        .unwrap();
    assert_eq!(
        (job.view().unwrap().seconds(), job.view().unwrap().percent()),
        (Some(1), Some(99))
    );
    assert!(job.stop());
    assert!(job.update(part, 9000, None, Stage::Checking).is_err());
}
#[test]
fn flash_reject_bad_hash_keep_existing() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = spec(65536);
    p["parts"][0] = "bad".into();
    let (job, s) = server(65536, 0, false);
    let (tx, _) = mpsc::channel();
    assert!(obtain(&p, dir.path(), &tx, &job).is_err());
    s.join().unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let safe = dir.path().join("verified.zip");
    fs::write(&safe, b"retained").unwrap();
    fs::hard_link(&safe, dir.path().join("test.zip.001.partial")).unwrap();
    assert!(obtain(&p, dir.path(), &tx, &job).is_err());
    assert_eq!(fs::read(safe).unwrap(), b"retained");
}

#[test]
fn transfer_failure_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("isolated.partial");
    let (job, s) = server(32768, 0, false);
    let p = Part {
        length: 32768,
        total: 32768,
        before: 0,
        index: 1,
        count: 1,
    };
    job.fetch("fixture", &path, p, true).unwrap();
    s.join().unwrap();
    assert_eq!(job.view().unwrap().stage, Stage::Checking);
    assert!(!job.stop());
    let job = Job::default();
    let previous = fs::read(&path).unwrap();
    assert!(job
        .fetch("invalid", &path, Part { length: 1, ..p }, true)
        .is_err());
    assert!(job.fetch("invalid", &path, p, false).is_err());
    assert_eq!(fs::read(path).unwrap(), previous);
}
