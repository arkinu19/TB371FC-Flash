#![windows_subsystem = "windows"]
mod backup;
mod base_hint;
mod diagnostics;
mod download;
mod edl;
mod flash_session;
mod fresh_data;
mod avb;
mod force49;
mod guard;
mod force_layout;
mod force_transfer;
mod force_catalog;
mod kernel_edl;
mod kernel_family;
mod kernel_signature;
mod kota_feed;
mod manual_port;
mod workspace;
mod monitor;
mod ota_edl;
mod prepared;
mod prewrite;
mod presentation;
mod sn;
mod tool_log;
mod transfer_watch;
mod update;
mod usb_location;
mod usb_speed;
use edl::ports;
mod linear;
mod live_child;
mod releases;
mod slot_mark;
mod stock_kernel;
mod stock_tab;
use eframe::egui::{self, Color32, RichText};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const G: u64 = 1 << 30;
fn kind(p: &Value) -> &str {
    p["kind"].as_str().unwrap_or("")
}
mod delta;
mod profile;
use profile::{package_category, rom_programs, set_boot_lun_one, valid_kind, valid_profile};
#[cfg(test)]
fn catalog() -> Vec<Value> {
    releases::parse(&serde_json::from_str(include_str!("catalog_test_fixture.json")).unwrap())
        .unwrap()
}
fn home() -> PathBuf {
    std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned()
}
fn cmd(p: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(p);
    c.creation_flags(0x08000000);
    c
}
fn tool(name: &str) -> Command {
    cmd(home().join("tools").join(name))
}
fn run(c: &mut Command) -> Result<String> {
    let o = c.output()?;
    let s = format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    if !o.status.success() {
        return Err(format!(
            "실행 실패 {}  {}",
            o.status,
            s.chars().take(300).collect::<String>()
        )
        .into());
    }
    Ok(s.trim().to_owned())
}
fn ps() -> Command {
    let mut c = cmd(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command"]);
    c
}
fn devices(fast: bool) -> Result<Vec<String>> {
    let s = run(tool(if fast { "fastboot.exe" } else { "adb.exe" }).arg("devices"))?;
    Ok(s.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let id = w.next()?;
            let state = w.next()?;
            (state == if fast { "fastboot" } else { "device" }).then(|| id.to_string())
        })
        .collect())
}
fn one(v: Vec<String>) -> Result<String> {
    if v.len() != 1 {
        return Err("해당 모드의 기기를 한 대만 연결하고 USB 승인을 확인하세요.".into());
    }
    Ok(v[0].clone())
}
fn adb_target() -> Result<String> {
    let id = one(devices(false)?)?;
    let model = run(tool("adb.exe").args(["-s", &id, "shell", "getprop", "ro.product.device"]))?;
    if !model.eq_ignore_ascii_case("TB371FC") {
        return Err(format!("대상 모델 불일치 ({model})").into());
    }
    Ok(id)
}
fn fastvar(id: &str, key: &str) -> Result<String> {
    let s = run(tool("fastboot.exe").args(["-s", id, "getvar", key]))?;
    s.lines()
        .find_map(|l| {
            l.trim()
                .trim_start_matches("(bootloader)")
                .trim()
                .strip_prefix(&format!("{key}:"))
                .map(|v| v.trim().to_string())
        })
        .ok_or_else(|| format!("{key} 확인 실패").into())
}
fn relock() -> Result<String> {
    let id = one(devices(true)?)?;
    let product = fastvar(&id, "product")?;
    if !product.eq_ignore_ascii_case("TB371FC") {
        return Err(format!("Fastboot 모델 확인 필요 ({product})").into());
    }
    let state = fastvar(&id, "unlocked")?;
    if state != "yes" {
        return Err(format!("현재 잠금 해제 여부={state} · 전환 중단").into());
    }
    {
        let size = fastvar(&id, "partition-size:proinfo")?;
        if u64::from_str_radix(size.trim_start_matches("0x"), 16).unwrap_or(0) == 0 {
            return Err("proinfo 파티션을 확인하지 못했습니다.".into());
        }
    }
    run(tool("fastboot.exe").args(["-s", &id, "flashing", "lock"]))?;
    Ok("명령 전달 완료 · 태블릿에서 승인 후 재부팅하고 잠금 상태를 다시 확인하세요.".into())
}
fn hash(r: &mut impl Read, n: u64) -> Result<String> {
    let mut h = Sha256::new();
    if io::copy(&mut r.take(n), &mut h)? != n {
        return Err("파일이 불완전합니다.".into());
    }
    Ok(format!("{:x}", h.finalize()))
}
type Tx = Sender<(f32, String)>;
/// In place of a progress: a line of a 9008 tool, only for the log.
const RAW: f32 = f32::INFINITY;
fn note(tx: &Tx, f: f32, s: impl Into<String>) {
    let _ = tx.send((f, s.into()));
}
fn verify(p: &Value, path: &Path, tx: &Tx) -> Result<File> {
    diagnostics::event("stage=verify_zip");
    let mut file = File::open(path)?;
    let size = p["size"].as_u64().unwrap();
    if file.metadata()?.len() != size {
        return Err("ZIP 크기가 맞지 않습니다. 원본을 확인하세요.".into());
    }
    for (i, sum) in p["parts"].as_array().unwrap().iter().enumerate() {
        note(
            tx,
            i as f32 * G as f32 / size as f32,
            format!("SHA-256 검증 · {}번 조각", i + 1),
        );
        if hash(&mut file, G.min(size - i as u64 * G))? != sum.as_str().unwrap() {
            diagnostics::event(&format!("zip_hash_mismatch part={}", i + 1));
            return Err(format!("{}번 조각 손상 · 설치 중단", i + 1).into());
        }
    }
    Ok(file)
}
fn obtain(p: &Value, dir: &Path, tx: &Tx, dl: &download::Job) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = p["file"].as_str().unwrap();
    let path = dir.join(name);
    if !path.exists() {
        let resolved = dl.tag().map(str::to_owned);
        let mut out = tempfile::NamedTempFile::new_in(dir)?;
        let parts = p["parts"].as_array().unwrap();
        for (i, sum) in parts.iter().enumerate() {
            let part = format!("{name}.{:03}", i + 1);
            let local = dir.join(&part);
            let n = G.min(p["size"].as_u64().unwrap() - G * i as u64);
            note(
                tx,
                i as f32 / parts.len() as f32,
                format!("조각 {}/{} · {part}", i + 1, parts.len()),
            );
            if !local.exists() {
                let tag = resolved.as_deref().ok_or("미게시")?;
                let tmp = dir.join(format!("{part}.partial"));
                let asset = if i == 0 && parts.len() == 1 && p["_whole_asset"] == true {
                    name
                } else {
                    part.as_str()
                };
                let url = releases::asset_url(tag, asset)?;
                let part_info = download::Part {
                    before: i as u64 * G,
                    length: n,
                    total: p["size"].as_u64().unwrap(),
                    index: i + 1,
                    count: parts.len(),
                };
                dl.fetch(&url, &tmp, part_info, true).map_err(|e| {
                    format!(
                        "GitHub 조각 다운로드 실패 · 원본 ZIP을 패키지 폴더에 넣어도 됩니다. {e}"
                    )
                })?;
                if tmp.metadata()?.len() != n
                    || hash(&mut File::open(&tmp)?, n)? != sum.as_str().unwrap()
                {
                    fs::remove_file(tmp)?;
                    return Err("다운로드 검증 실패 · 다시 시도하세요.".into());
                }
                tempfile::TempPath::try_from_path(tmp)?.persist_noclobber(&local)?;
            }
            if local.metadata()?.len() != n
                || hash(&mut File::open(&local)?, n)? != sum.as_str().unwrap()
            {
                return Err(format!("손상된 조각 {part}").into());
            }
            io::copy(&mut File::open(local)?, &mut out)?;
            dl.finish();
        }
        out.as_file().sync_all()?;
        verify(p, out.path(), tx)?;
        out.persist_noclobber(&path)?;
    }
    Ok(path)
}
const LOADER: &str = "prog_firehose_ddr.elf";
const FLASH_TOOLS: [(&str, &str); 4] = [
    (
        LOADER,
        "974e9d8cf8b8daa04efd31a64f6b63719ca87e7fcbcfe1f5ed1d3e0b5b483429",
    ),
    (
        "QSaharaServer.exe",
        "42a5cdd3daa1798099625962a569a72656f28dd7d408be0e532bb12ee35ec4aa",
    ),
    (
        "fh_loader.exe",
        "dea55ec366c9b9a85c6b16b91b6796d8bace3c834850d7307ae17cacb91c5145",
    ),
    (
        "libwinpthread-1.dll",
        "6712db9c72a863d6b1f3ba63f183b9f2cf194033c3a03e1b3ecdbdfb94a79b58",
    ),
];
fn installed_tools(root: &Path) -> Result<()> {
    // Never execute a Windows binary or USB bootloader obtained from a firmware ZIP.
    let dest = root.join("tools");
    fs::create_dir(&dest)?;
    for (name, expected) in FLASH_TOOLS {
        let buf = fs::read(home().join("tools").join(name))?;
        if buf.len() > 4 * 1024 * 1024 || format!("{:x}", Sha256::digest(&buf)) != expected {
            return Err("Missing or changed flasher tools. Extract the complete app ZIP.".into());
        }
        io::copy(&mut buf.as_slice(), &mut File::create_new(dest.join(name))?)?;
    }
    Ok(())
}
fn prepare(
    p: &Value,
    dir: &Path,
    tx: &Tx,
    dl: &download::Job,
) -> Result<(Option<tempfile::TempDir>, PathBuf)> {
    diagnostics::event("stage=select_profile");
    let program = kernel_edl::programs(p);
    if program.is_empty() {
        return Err("Unknown flashing profile".into());
    }
    if p["_local_test"] != true {
        if let Some(root) = prepared::find(p, dir) {
            diagnostics::event("verified_cache=hit");
            note(tx, 0., "검증된 압축 해제 파일 재사용");
            return Ok((None, root));
        }
    }
    diagnostics::event("stage=obtain_zip");
    let path = obtain(p, dir, tx, dl)?;
    let mut z = zip::ZipArchive::new(verify(p, &path, tx)?)?;
    // The bundled 2019 loader cannot open long Win32 paths. Local kernels
    // are never cached, so keep their staging tree independent of the ZIP path.
    let stage = if p["_local_test"] == true {
        tempfile::tempdir()?
    } else {
        tempfile::Builder::new()
            .prefix(&format!("prepared-{}-", p["file"].as_str().unwrap()))
            .tempdir_in(dir)?
    };
    let dest = stage.path();
    let root = dest.join(p["root"].as_str().unwrap());
    diagnostics::event("stage=extract_archive");
    let count = if p["_kota"] == true {
        diagnostics::event("stage=prepare_signed_kota");
        kernel_edl::extract_kota(p, &mut z, &root.join("image"))?;
        0
    } else {
        z.len()
    };
    if p["_local_test"] == true && count > 3 * program.split(',').count() + 12 {
        return Err("Unexpected test package entries".into());
    }
    let mut hashes = prepared::Hashes::new();
    for j in 0..count {
        let mut f = z.by_index(j)?;
        let rel = f.enclosed_name().ok_or("잘못된 ZIP 경로")?;
        let target = dest.join(rel);
        let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ext = target.extension().and_then(|n| n.to_str()).unwrap_or("");
        if f.is_dir()
            || target.parent() != Some(root.join("image").as_path())
            || name.eq_ignore_ascii_case(LOADER)
            || !name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            || !(matches!(ext, "img" | "bin" | "mbn" | "elf")
                || (kind(p) == "edl_delta" && profile::raw_name(name))
                || program.split(',').any(|allowed| allowed == name))
        {
            continue;
        }
        if p["_local_test"] == true && f.size() > 100663296 {
            return Err("Oversize test image".into());
        }
        fs::create_dir_all(target.parent().unwrap())?;
        note(
            tx,
            j as f32 / count as f32,
            format!(
                "압축 해제 · {}",
                target.file_name().unwrap().to_string_lossy()
            ),
        );
        if p["_local_test"] == true {
            let size = f.size();
            if io::copy(&mut f.take(size + 1), &mut File::create_new(target)?)? != size {
                return Err("Test image length mismatch".into());
            }
        } else {
            let sum = prepared::copy(&mut f, &mut File::create_new(&target)?)?;
            hashes.insert(name.to_owned(), sum);
        }
    }
    for name in program.split(',') {
        if !root.join("image").join(name).is_file() {
            diagnostics::event("missing_required_xml_or_manifest");
            return Err(format!("{name} 누락").into());
        }
    }
    if kind(p) == "kernel_edl" {
        diagnostics::event("stage=verify_kernel");
        kernel_edl::verify_images(p, &root.join("image"))?;
        if p["_local_test"] == true {
            return Ok((Some(stage), root));
        }
    }
    if kind(p) == "edl_delta" {
        diagnostics::event("stage=verify_delta");
        delta::validate(&root.join("image"))?;
    }
    if prepared::save(p, dest, &hashes).is_ok() {
        let _ = stage.keep();
        Ok((None, root))
    } else {
        note(
            tx,
            0.,
            "압축 해제 파일 저장 실패 · 이번 작업에서만 사용합니다.",
        );
        Ok((Some(stage), root))
    }
}
fn edl_prompt(authorized: bool) -> &'static str {
    if authorized {
        "EDL 모드로 진입합니다"
    } else {
        "ADB 연결 감지 안됨 · 9008 대기 · 전원을 끈 뒤 볼륨 + 를 누른 채 USB 연결"
    }
}
fn firehose_args(p: &Value, port: &str, img: &Path, program: &str) -> Vec<String> {
    let mut args = vec![
        format!("--port={port}"),
        format!("--search_path={}", img.display()),
        format!("--sendxml={program}"),
        "--memoryname=ufs".into(),
        "--noprompt".into(),
        "--showpercentagecomplete".into(),
        "--zlpawarehost=1".into(),
    ];
    if set_boot_lun_one(p) {
        args.push("--setactivepartition=1".into());
    }
    // slot_mark::complete restarts the tablet after the slot flags are checked.
    args
}

// Keep loader arguments short even when the cache is under a long Unicode path.
// Disposable cwd is a sibling of image, so logs never affect the cache receipt.
const IMAGE_PATH: &str = r"..\image";
fn loader_workspace(p: &Value, firmware: &Path, tx: &Tx, ctl: &prewrite::Control) -> Result<workspace::Workspace> {
    ctl.run(prewrite::Phase::Check, || {
        guard::package(&firmware.join("image"))?;
        let work = workspace::Workspace::new(firmware)?;
        installed_tools(work.path())?;
        fresh_data::prepare(p, &firmware.join("image"), work.path())?;
        if kind(p) == "edl_force49" {
            force_transfer::validate(p, &firmware.join("image"), ctl)?;
        }
        if p["_local_test"] == true || p["_kota"] == true || package_category(p) == 0
            || kind(p) == "edl_force49" || kernel_edl::recovery_rom(p).is_some() {
            check_loader(p, work.path(), tx, ctl)?;
        }
        Ok(work)
    })
}
fn check_loader(p: &Value, root: &Path, tx: &Tx, ctl: &prewrite::Control) -> Result<()> {
    use std::process::Stdio;
    note(tx, 0., "EDL 전환 전 XML 및 이미지 경로 검사 중");
    let names = kernel_edl::programs(p);
    let names = fresh_data::names(&names, root);
    let groups: Vec<&str> = if package_category(p) == 0 {
        vec![&*names]
    } else {
        names.split(',').collect()
    };
    for xml in groups {
        if ctl.cancelled() { return Err("Cancelled".into()); }
        let log = root.join("simulation.log");
        let output = File::create(&log)?;
        let mut command = cmd(root.join("tools/fh_loader.exe"));
        command
            .current_dir(root)
            .args([
                "--simulate",
                "--memoryname=ufs",
                "--noprompt",
                "--showpercentagecomplete",
                "--zlpawarehost=1",
            ])
            .arg(format!("--search_path={IMAGE_PATH}"))
            .arg(format!("--sendxml={xml}"))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(output);
        let mut raw = tool_log::ToolLog::start(&command, &log);
        let mut child = raw.spawned(command.spawn())?;
        let status = loop {
            if let Some(exit) = ctl.poll(&mut child)? {
                raw.end(exit);
                break exit;
            }
            raw.pull();
            thread::sleep(Duration::from_millis(100));
        };
        let text = String::from_utf8_lossy(&fs::read(&log)?).into_owned();
        if !status.success()
            || !text.contains("COM PORT NOT OPENED")
            || !text.contains("{All Finished Successfully}")
            || text.contains("{ERROR:")
        {
            diagnostics::event(&format!(
                "loader_simulation exit={:?} port_unopened={} complete={}",
                status.code(),
                text.contains("COM PORT NOT OPENED"),
                text.contains("{All Finished Successfully}")
            ));
            diagnostics::tool(&text);
            return Err(format!("PC 파일 검사 실패 · {xml} 및 이미지 경로를 확인하세요. 기기에 전송하지 않았습니다.").into());
        }
    }
    Ok(())
}

const CHANGED_FILES: &str = "압축 해제 파일이 변경되어 쓰기를 중단했습니다.";
fn flash(
    p: &Value,
    dir: &Path,
    tx: &Tx,
    dl: &download::Job,
    prompts: &Sender<manual_port::Prompt>,
    recovery: Option<&str>,
) -> Result<String> {
    if matches!(kind(p), "kernel_edl" | "stock_kernel") {
        diagnostics::event("stage=destination_base");
        let xml = flash_session::destination(p, recovery)?;
        if !xml.is_empty() {
            diagnostics::event(&format!("destination_xml={xml}"));
            note(tx, 0., format!("EDL · {xml}"));
        }
    }
    diagnostics::event("stage=initial_usb_check");
    let session = flash_session::Plan::capture(kind(p))?;
    diagnostics::event("stage=prepare_package");
    let (temporary, firmware) = prepare(p, dir, tx, dl)?;
    let img = firmware.join("image");
    diagnostics::event("stage=loader_preflight");
    let run_dir = loader_workspace(p, &firmware, tx, &dl.prewrite)?;
    let root = run_dir.path();
    let tools = root.join("tools");
    if kind(p) == "edl_delta" {
        diagnostics::event("stage=verify_delta");
        delta::validate(&img)?;
    }
    // Looking inside changed files takes time, so do it before 9008.
    if temporary.is_none() && !prepared::valid(p, &firmware) {
        return Err(CHANGED_FILES.into());
    }
    diagnostics::event("stage=connect");
    let force_id = match &session {
        flash_session::Plan::Automatic(id, _) if kind(p) == "edl_force49" => Some(id.clone()),
        _ => None,
    };
    let (target, mut program, late) = session.connect(p, tx, recovery, &dl.prewrite)?;
    // Nobody is asked again here: "one TB371FC only" was ticked before the start,
    // more than one 9008 device stops, and the same device is checked below.
    diagnostics::event(&format!("late_9008={late}"));
    flash_session::before_transfer(&target)?;
    note(tx, 0.05, "9008 연결됨 · Firehose 로더 전송 중");
    diagnostics::event("stage=sahara");
    // A reset of the 9008 state may have given the tablet another port.
    let target = transfer_watch::loader(&tools, root, target, tx, &dl.prewrite)?;
    let port = format!(r"\\.\{}", target.port);
    thread::sleep(Duration::from_secs(2));
    let transfer = || -> Result<String> {
        if kind(p) == "edl_force49" {
            let mut cancelled = false;
            let result = force_transfer::apply(p, &img, &target, tx, &dl.prewrite, || {
                let answer = manual_port::confirm_write(prompts, &target, tx);
                cancelled = answer.is_err();
                answer
            });
            if cancelled {
                return Err("강제 업데이트 취소 · 기록하지 않았습니다.".into());
            }
            result?;
            slot_mark::complete(&tools, &target, root, dir, tx)?;
            if let Some(id) = force_id {
                return flash_session::verify_force_boot(&id, &force_transfer::release(p)?.digest, prompts, tx);
            }
            return Ok("기록 검증 완료 · 재부팅 후 ROM과 커널을 확인하세요. 이전 ROM이 표시되면 안내서를 확인하세요.".into());
        }
        if kind(p) == "edl_delta" {
            flash_session::before_transfer(&target)?;
            diagnostics::event("stage=delta_base_check");
            let base = dl.prewrite.run(prewrite::Phase::Read, || {
                delta::read(&tools, &port, tx, false, Some(&dl.prewrite))
            })?;
            program = delta::select(&img, &base)?;
            note(tx, 0.09, format!("EDL · {program}"));
        }
        if kind(p) == "kernel_edl" {
            diagnostics::event("stage=verify_kernel");
            kernel_edl::verify_images(p, &img)?;
            flash_session::before_transfer(&target)?;
            program = dl.prewrite.run(prewrite::Phase::Read, || {
                kernel_family::check(p, &program, &img, &tools, &port, tx, Some(&dl.prewrite))
            })?;
            if program.is_empty() || !kernel_edl::programs(p).split(',').any(|xml| xml == program) {
                return Err("Invalid kernel XML".into());
            }
            if kernel_edl::recovery_rom(p).is_some() {
                diagnostics::event(&format!("destination_xml={program}"));
                note(tx, 0.09, format!("EDL · {program}"));
            }
        }
        let mut fh = cmd(tools.join("fh_loader.exe"));
        fh.current_dir(root)
            .args(firehose_args(p, &port, Path::new(IMAGE_PATH), &fresh_data::names(&program, root)));
        if temporary.is_none() && !prepared::valid(p, &firmware) {
            return Err(CHANGED_FILES.into());
        }
        diagnostics::event("stage=guard");
        guard::programs(&img, &program)?;
        fresh_data::check(p, &img, root)?;
        flash_session::before_transfer(&target)?;
        note(tx, 0.1, "파티션 쓰기 중 · USB 연결을 유지하세요.");
        let log = dir.join(format!(
            "flash-{}.log",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        diagnostics::event("stage=partition_write");
        transfer_watch::write(&mut fh, &log, tx)?;
        if kind(p) == "edl_delta" {
            flash_session::before_transfer(&target)?;
            diagnostics::event("stage=verify_written_delta");
            delta::verify_after(&img, &delta::read(&tools, &port, tx, true, None)?)?;
        }
        slot_mark::complete(&tools, &target, root, dir, tx)?;
        Ok(format!(
            "EDL 전송 완료 · 재부팅 후 기기에서 확인하세요. 로그 {}",
            log.display()
        ))
    };
    let result = transfer();
    if result.is_err() && put_back(kind(p), &diagnostics::seen(), dl.prewrite.cancelled()) {
        let _ = slot_mark::reset(&tools, &target, root);
    }
    result
}
/// What the Windows driver tool answered. Whether the driver is there now decides.
fn driver_result(code: Option<i32>, now: edl::Driver) -> Result<String> {
    match code {
        // 259: added, but no 9008 tablet is connected, or it already uses this
        // driver. 1641 and 3010: added, and Windows wants a restart.
        Some(0 | 259 | 1641 | 3010) if now == edl::Driver::Ready => Ok(now.message().into()),
        Some(0 | 259 | 1641 | 3010) => Err(now.message().into()),
        Some(1223) => Err("9008 드라이버 설치를 취소했거나 관리자 권한을 받지 못했습니다.".into()),
        code => Err(format!("9008 드라이버 설치 실패 ({})", code.unwrap_or(-1)).into()),
    }
}
#[test]
fn a_driver_added_without_a_tablet_is_installed() {
    use edl::Driver::*;
    for code in [0, 259, 1641, 3010] {
        assert!(driver_result(Some(code), Ready).is_ok(), "{code}");
        assert!(driver_result(Some(code), Missing).is_err(), "{code}");
    }
    for code in [Some(1223), Some(5), None] {
        assert!(driver_result(code, Ready).is_err());
    }
}
/// Whether a job that failed on 9008 should restart the tablet. Without that the
/// loader would stay and the next try could not send it again.
fn put_back(kind: &str, seen: &[String], cancelled: bool) -> bool {
    let wrote = seen.iter().any(|s| s == "stage=partition_write");
    // A stopped read may leave the loader busy. The kernel check reads 64 KiB.
    !wrote && (!cancelled || kind == "kernel_edl")
}
#[test]
fn only_an_untouched_tablet_is_restarted_after_a_failure() {
    let seen = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    let before = seen(&["stage=sahara", "stage=delta_base_check"]);
    let after = seen(&["stage=sahara", "stage=partition_write"]);
    assert!(put_back("edl_delta", &before, false) && !put_back("edl_delta", &before, true));
    assert!(put_back("kernel_edl", &before, true));
    for kind in ["edl_delta", "kernel_edl", "edl_force49", "oneui_full"] {
        assert!(!put_back(kind, &after, false) && !put_back(kind, &after, true));
    }
}
fn task(
    action: usize,
    item: Option<Value>,
    dir: PathBuf,
    tx: &Tx,
    dl: &download::Job,
    prompts: &Sender<manual_port::Prompt>,
    recovery: Option<&str>,
) -> Result<String> {
    match action {
        0 => {
            let p = item.as_ref().ok_or("No verified firmware selection")?;
            if p["_local_test"] == true {
                let (_stage, root) = prepare(p, &dir, tx, dl)?;
                loader_workspace(p, &root, tx, &dl.prewrite)?;
                return Ok(format!("검증 완료 · {}", p["title"]));
            }
            diagnostics::event("stage=obtain_zip");
            let path = obtain(p, &dir, tx, dl)?;
            verify(p, &path, tx)?;
            Ok(format!("검증 완료 · {}", path.display()))
        }
        1 => flash(
            item.as_ref().ok_or("No verified firmware selection")?,
            &dir,
            tx,
            dl,
            prompts,
            recovery,
        ),
        2 => {
            let a = devices(false)?;
            let b = devices(true)?;
            let e = ports()?;
            let mut s = format!(
                "ADB {}    Fastboot {}    EDL {}",
                a.len(),
                b.len(),
                if e.is_empty() {
                    "없음".into()
                } else {
                    e.join(", ")
                }
            );
            if a.len() == 1 {
                s += &format!(
                    "    {}",
                    run(tool("adb.exe").args([
                        "-s",
                        &a[0],
                        "shell",
                        "getprop",
                        "ro.product.device"
                    ]))?
                )
            }
            if b.len() == 1 {
                s += &format!(
                    "    {}   unlocked={}",
                    fastvar(&b[0], "product")?,
                    fastvar(&b[0], "unlocked")?
                )
            }
            Ok(s)
        }
        3 => {
            let id = adb_target()?;
            run(tool("adb.exe").args(["-s", &id, "reboot", "bootloader"]))?;
            Ok("Fastboot 전환 요청 완료".into())
        }
        4 => relock(),
        5 => Err("sn.img required".into()), // Cannot dispatch unlock through a generic task.
        6 => {
            let tool = ps().env("TB_DRIVER",home().join("driver/qcser.inf")).arg(r#"$ErrorActionPreference='Stop';try{$p=Start-Process -FilePath "$env:SystemRoot\System32\pnputil.exe" -ArgumentList ('/add-driver "' + $env:TB_DRIVER + '" /install') -Verb RunAs -WindowStyle Hidden -Wait -PassThru}catch{exit 1223}; exit $p.ExitCode"#).output()?;
            driver_result(tool.status.code(), edl::scan(true).1)
        }
        _ => Err("Unsupported action".into()),
    }
}
struct Languages {
    names: Vec<String>,
    rows: Vec<Vec<String>>,
}
impl Languages {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text
            .trim_start_matches(char::from_u32(0xfeff)?)
            .lines()
            .filter(|s| !s.trim().is_empty());
        let names: Vec<_> = lines.next()?.split('|').map(str::to_owned).collect();
        let mut rows: Vec<Vec<_>> = lines
            .map(|line| line.split('|').map(str::to_owned).collect())
            .collect();
        if names.len() < 2
            || rows.is_empty()
            || rows
                .iter()
                .any(|r| r.len() != names.len() || r.iter().any(|x| x.trim().is_empty()))
        {
            return None;
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r[0].len()));
        Some(Self { names, rows })
    }
    fn translate(&self, i: usize, text: &str) -> String {
        if i == 0 {
            return text.to_string();
        }
        let mut value = text.to_owned();
        for row in &self.rows {
            if value.contains(&row[0]) {
                value = value.replace(&row[0], &row[i]);
            }
        }
        value
    }
}
/// The same line with other amounts, such as "Reading 1.2 GiB / 118.5 GiB" or "Writing 12.5%".
fn same_amount(a: &str, b: &str) -> bool {
    let words = |s: &str| s.replace(|c: char| c.is_ascii_digit() || c == '.', "");
    (a.contains(" GiB / ") || a.ends_with('%')) && words(a) == words(b)
}
/// One line of the log on the screen.
struct Line {
    text: String,
    /// Printed by a 9008 tool: shown and copied as it is.
    raw: bool,
    /// Its height, and the width, text size and language it was measured for.
    tall: std::cell::Cell<Option<([f32; 2], usize, f32)>>,
}
impl std::ops::Deref for Line {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}
impl Line {
    fn show(&self, tr: &dyn Fn(&str) -> String) -> String {
        if self.raw { self.text.clone() } else { tr(&self.text) }
    }
    fn bad(&self) -> bool {
        !self.raw && self.text.contains("]  ERROR  ")
    }
}
/// The tools print a few thousand lines in one installation. All of them stay.
const LOG_LINES: usize = 100_000;
struct History {
    dropped: u64,
    start: std::time::Instant,
    lines: std::collections::VecDeque<Line>,
}
impl History {
    fn new() -> Self {
        Self {
            start: std::time::Instant::now(),
            dropped: 0,
            lines: Default::default(),
        }
    }
    fn push(&mut self, area: &str, msg: &str) {
        // A running amount keeps one line, so it cannot push the rest out. The
        // tools may have printed something since.
        let new = format!("{area}  ·  {msg}");
        let last = self.lines.iter().rposition(|l| !l.raw);
        let old = last.and_then(|i| self.lines[i].split_once("]  "));
        if old.is_some_and(|(_, old)| same_amount(old, &new)) {
            last.and_then(|i| self.lines.remove(i));
        }
        self.add(area, &msg.chars().take(2048).collect::<String>(), false);
    }
    /// A line of a 9008 tool, whole.
    fn raw(&mut self, text: &str) {
        self.add("9008 LOG", text, true);
    }
    fn add(&mut self, area: &str, msg: &str, raw: bool) {
        let t = self.start.elapsed().as_secs();
        if self.lines.len() >= LOG_LINES {
            self.lines.pop_front();
            self.dropped = self.dropped.wrapping_add(1);
        }
        let text = format!("[+{:02}:{:02}:{:02}]  {area}  ·  {msg}", t / 3600, t / 60 % 60, t % 60);
        self.lines.push_back(Line { text, raw, tall: Default::default() });
    }
    /// The whole log as it is copied.
    fn copy(&self, tr: &dyn Fn(&str) -> String) -> String {
        self.lines.iter().map(|l| l.show(tr)).collect::<Vec<_>>().join("\r\n")
    }
}
struct App {
    updater: update::Updater,
    force_warning: bool,
    force_list: bool,
    port_prompts: Option<Receiver<manual_port::Prompt>>,
    port_prompt: Option<manual_port::Prompt>,
    download: download::Job,
    sn: sn::Selection,
    link: Option<Receiver<sn::Link>>,
    review: bool,
    scan: Option<Receiver<monitor::Snapshot>>,
    scan_due: std::time::Instant,
    scan_paused: bool,
    manual_scan: bool,
    driver: Option<edl::Driver>,
    state: Option<monitor::State>,
    usb: Option<usb_speed::Link>,
    feed: Option<Receiver<Option<releases::Feed>>>,
    items: Vec<Value>,
    catalog_page: usize,
    refresh_due: std::time::Instant,
    remote: Option<releases::Releases>,
    history: History,
    flow: linear::Flow,
    languages: std::sync::Arc<Languages>,
    fonts: egui::FontDefinitions,
    language: usize,
    automatic: bool,
    lock_choice: usize,
    pick: usize,
    tab: usize,
    dir: String,
    kernel_base: Option<String>,
    base_hint: Option<base_hint::Probe>,
    confirm: String,
    ack: bool,
    status: String,
    progress: f32,
    worker: Option<Receiver<(f32, String)>>,
}
impl App {
    fn start(&mut self, n: usize) {
        #[cfg(test)]
        if n < 9 {
            linear::STARTED.with_borrow_mut(|v| v.push(n.to_string()));
            return;
        }
        if self.worker.is_some()
            || std::env::args().any(|a| matches!(a.as_str(), "--preview" | "--ui-smoke"))
        {
            return;
        }
        if n > 6 || (n == 1 && (!self.ack || self.driver != Some(edl::Driver::Ready))) {
            return;
        }
        if !self.updater.hold() {
            return;
        }
        let recovery = self.kernel_base.take();
        // Capture the exact item and release before starting the worker.
        let item = if n <= 1 {
            let Some(p) = self.items.get(self.pick) else {
                return;
            };
            if (kind(p) == "edl_force49") != self.force_list || self.force_warning {
                return;
            }
            let mut selection = p.clone();
            presentation::inherit(&mut selection, &self.items);
            Some(selection)
        } else {
            None
        };
        let authorization = if n == 5 {
            if self.tab != 1 || self.lock_choice != 5 || !self.sn.consent(self.ack, &self.confirm) {
                return;
            }
            let Some(token) = self.sn.take() else { return };
            Some((
                token,
                self.language,
                self.link.take().and_then(|rx| rx.try_recv().ok()),
            ))
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let (prompts, requests) = mpsc::channel();
        self.port_prompts = (n == 1).then_some(requests);
        self.scan_paused = matches!(n, 4 | 5);
        let op = [
            "SHA-256", "EDL", "ADB", "Fastboot", "LOCK", "UNLOCK", "9008",
        ][n];
        self.history.push(
            op,
            &item.as_ref().map_or_else(
                || "처리 중…".into(),
                |p| presentation::title(p, self.language),
            ),
        );
        self.progress = 0.;
        self.status = "처리 중…".into();
        self.ack = false;
        self.confirm.clear();
        if n == 3 && self.tab == 1 && self.lock_choice == 5 {
            let (sender, receiver) = mpsc::channel();
            self.link = Some(receiver);
            let lang = self.language;
            thread::spawn(move || match sn::reboot_for_unlock(sender) {
                Ok(()) => note(&tx, 1., "Fastboot 전환 요청 완료"),
                Err(e) => note(&tx, -1., e.label(lang).to_owned()),
            });
            return;
        }
        // Discard the old display snapshot. Only the bounded Fastboot enumeration
        // needs to finish before a lock operation, not the whole PnP scan.
        if self.scan_paused {
            self.scan = None;
        }
        let dir = PathBuf::from(&self.dir);
        let tag = item
            .as_ref()
            .and_then(|p| self.remote.as_ref()?.get(p["file"].as_str()?).cloned());
        let dl = download::Job::new(tag);
        self.download = dl.clone();
        let lang = self.language;
        thread::spawn(move || {
            let _exclusive = matches!(n, 4 | 5).then(monitor::fastboot_guard);
            if let Some((token, lang, link)) = authorization {
                sn::submit(token, link, &tx, lang);
                return;
            }
            let trace = diagnostics::begin(n, item.as_ref(), &tx);
            let result = task(n, item, dir, &tx, &dl, &prompts, recovery.as_deref());
            let saved = diagnostics::finish(&result, dl.stopped() || dl.prewrite.cancelled());
            if trace.is_some() && !saved {
                note(&tx, 0., "진단 로그 일부를 저장하지 못했습니다.");
            }
            match result {
                Err(e) if dl.prewrite.cancelled() => note(&tx, 0., e.to_string()),
                Err(_) if dl.stopped() => note(&tx, 0., download::stopped_label(lang)),
                Ok(s) => note(&tx, 1., s),
                Err(e) => note(&tx, -1., format!("중단 · {e}")),
            }
        });
    }
}
impl App {
    /// What a job says about itself.
    fn told(&mut self, n: f32, s: String) {
        if n == RAW {
            return self.history.raw(&s);
        }
        let area = if n < 0. {
            "ERROR"
        } else if n == 1. {
            "OK"
        } else {
            "INFO"
        };
        self.history.push(area, &s);
        self.flow.hear(&s);
        self.status = s;
        self.progress = n;
    }
}
impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let (languages, lang) = (self.languages.clone(), self.language);
        self.updater.leave(&|s| languages.translate(lang, s));
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if std::env::args().any(|a| matches!(a.as_str(), "--preview" | "--ui-smoke")) {
            ctx.input_mut(|i| {
                i.pointer = Default::default();
                i.events
                    .retain(|e| matches!(e, egui::Event::Screenshot { .. }));
            });
        }
        if self.worker.is_some() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
            }
            ctx.request_repaint_after(Duration::from_millis(150));
            while let Some(news) = self.worker.as_ref().map(|rx| rx.try_recv()) {
                match news {
                    Ok((n, s)) => self.told(n, s),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.worker = None;
                        self.port_prompts = None;
                        self.port_prompt = None;
                        self.download = Default::default();
                        self.scan_paused = false;
                        self.scan_due = std::time::Instant::now();
                        break;
                    }
                }
            }
        }
        if std::env::args().any(|a| a == "--ui-smoke") {
            ctx.request_repaint();
            if ctx.cumulative_pass_nr() > 2 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if std::env::args().any(|a| a == "--preview") {
            ctx.request_repaint();
            if self.worker.is_none()
                && self.scan.is_none()
                && self.feed.is_none()
                && ctx.cumulative_pass_nr() >= 10
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let events = ctx.input(|i| i.events.clone());
            {
                for e in &events {
                    if let egui::Event::Screenshot { image, .. } = e {
                        let data: Vec<u8> =
                            image.pixels.iter().flat_map(|c| c.to_array()).collect();
                        image::save_buffer(
                            home().join("preview.png"),
                            &data,
                            image.width() as u32,
                            image.height() as u32,
                            image::ColorType::Rgba8,
                        )
                        .unwrap();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            if ctx.cumulative_pass_nr() > 1800 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let languages = self.languages.clone();
        let lang = self.language;
        let tr = |s: &str| languages.translate(lang, s);
        let inert = std::env::args().any(|a| matches!(a.as_str(), "--preview" | "--ui-smoke"));
        if !inert {
            let now = std::time::Instant::now();
            if self.feed.is_none() && self.worker.is_none() && now >= self.refresh_due {
                self.feed = Some(releases::refresh());
                self.refresh_due = now + releases::PERIOD;
            }
            ctx.request_repaint_after(
                self.refresh_due
                    .saturating_duration_since(now)
                    .max(Duration::from_millis(250)),
            );
        }
        if let Some(rx) = &self.feed {
            ctx.request_repaint_after(Duration::from_millis(250));
            if self.worker.is_none() {
                match rx.try_recv() {
                    Ok(Some(feed)) if feed.partial && self.remote.is_some() && !self.items.is_empty() => {
                        // Keep the last complete list while admitting newly verified packages.
                        for row in feed.items.iter().filter(|p| matches!(kind(p), "edl_force49" | "kernel_edl")) {
                            let file = row["file"].as_str().unwrap();
                            if let Some(tag) = feed.tags.get(file) {
                                if let Some(existing) = self.items.iter().find(|p| p["file"] == file) {
                                    if existing != row { continue; }
                                } else {
                                    self.items.push(row.clone());
                                }
                                self.remote.as_mut().unwrap().insert(file.to_owned(), tag.clone());
                            }
                        }
                        self.history
                            .push("GitHub", "일부 목록 조회 실패 · 기존 목록 유지");
                        self.feed = None;
                    }
                    Ok(Some(mut feed)) => {
                        force_catalog::add_local(&mut feed.items, Path::new(&self.dir));
                        if feed.partial {
                            self.history
                                .push("GitHub", "일부 목록 조회 실패 · 새로고침하세요");
                        }
                        let changed =
                            self.items != feed.items || self.remote.as_ref() != Some(&feed.tags);
                        if changed {
                            let prior = self.items.get(self.pick).and_then(|p| {
                                feed.items
                                    .iter()
                                    .position(|candidate| candidate["file"] == p["file"])
                            });
                            self.pick = prior.unwrap_or(0);
                            if prior.is_none() {
                                self.catalog_page = 0;
                            }
                            if matches!(self.tab, 0 | 3) {
                                self.clear_consent();
                            }
                            self.history.push(
                                "GitHub",
                                &format!("{} · {}", feed.items.len(), feed.tags.len()),
                            );
                            self.items = feed.items;
                            self.remote = Some(feed.tags);
                        }
                        self.feed = None;
                    }
                    Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                        // Keep the last valid in-session catalog; never fill from unverified JSON.
                        self.history.push("GitHub", "조회 실패");
                        self.feed = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if !inert && !self.scan_paused {
            if let Some(rx) = &self.scan {
                ctx.request_repaint_after(Duration::from_millis(80));
                match rx.try_recv() {
                    Ok(monitor::Snapshot {
                        devices,
                        driver,
                        manual,
                        usb,
                    }) => {
                        let result = sn::display_devices(devices, self.language);
                        let old = if manual { None } else { self.state.as_ref() };
                        monitor::log_changes(&mut self.history, old, &result);
                        if let Some(link) = usb.filter(|_| manual || self.usb != usb) {
                            self.history.push("USB", &self.usb_words(link));
                        }
                        self.usb = usb;
                        if manual {
                            self.manual_scan = false;
                        }
                        if manual || self.driver != Some(driver) {
                            self.history.push("USB", driver.message());
                        }
                        self.driver = Some(driver);
                        self.state = Some(result);
                        self.scan = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.scan = None;
                        self.manual_scan = false;
                        self.state = None;
                        self.usb = None;
                        self.driver = Some(edl::Driver::Unknown);
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if self.scan.is_none() {
                let now = std::time::Instant::now();
                if now >= self.scan_due {
                    self.scan = Some(monitor::scan(self.manual_scan));
                    self.scan_due = now + monitor::PERIOD;
                    ctx.request_repaint_after(Duration::from_millis(80));
                } else {
                    ctx.request_repaint_after(self.scan_due - now);
                }
            }
        }
        if !inert && self.worker.is_none() {
            self.updater.poll(ctx, &mut self.history);
        }
        let audit = std::env::args().any(|a| a == "--layout-audit");
        Self::fit_window(ctx);
        self.workspace(ctx, &tr, lang);
        if self.language != lang {
            ctx.set_fonts(localized_fonts(self.fonts.clone(), self.language));
        }
        if self.port_prompt.is_none() {
            self.port_prompt = self.port_prompts.as_ref().and_then(|rx| rx.try_recv().ok());
        }
        if self
            .port_prompt
            .as_mut()
            .is_some_and(|p| p.display(ctx, &tr))
        {
            self.port_prompt = None;
        }
        let idle = self.can_update(ctx);
        self.updater.follow(ctx, idle && self.flow.at_start());
        self.updater.show(ctx, &tr, idle);
        if audit && self.scan.is_none() && self.feed.is_none() && ctx.cumulative_pass_nr() >= 9 {
            let mut checks = Vec::new();
            let screen = ctx.screen_rect();
            ctx.graphics(|g| {
                if let Some(p) = g.get(egui::LayerId::background()) {
                    for e in p.all_entries() {
                        if let egui::Shape::Text(t) = &e.shape {
                            let text = t.galley.text();
                            if text.is_empty() || text.contains(":\\") {
                                continue;
                            }
                            let r = t.galley.rect.translate(t.pos.to_vec2());
                            let clip = e.clip_rect.intersect(screen);
                            if text.starts_with("[+") && text.contains("QA  ·  Sample 24 / 24") {
                                // Only this synthetic log scrolls; inspect its visible rows rather
                                // than requiring the entire history to fit in the clipped viewport.
                                let visible: Vec<_> = t
                                    .galley
                                    .rows
                                    .iter()
                                    .filter(|row| {
                                        let bounds = row.rect.translate(t.pos.to_vec2());
                                        bounds.top() >= clip.top() - 0.51
                                            && bounds.bottom() <= clip.bottom() + 0.51
                                            && bounds.right() <= clip.right() + 1.
                                            && bounds.left() >= clip.left() - 1.
                                    })
                                    .collect();
                                let last = visible
                                    .last()
                                    .is_some_and(|row| row.text().contains("Sample 24 / 24"));
                                let pass = visible.len() >= 6 && last && !t.galley.elided;
                                checks.push(format!(
                                    "{} LOG_ROWS {} latest={last} {clip:?}",
                                    if pass { "OK" } else { "WARN" },
                                    visible.len()
                                ));
                                continue;
                            }
                            if r.max.x > clip.max.x + 1.
                                || r.min.x < clip.min.x - 1.
                                || r.min.y < clip.min.y - 1.
                                || r.max.y > clip.max.y + 1.
                                || t.galley.elided
                                || (lang != 0 && text.chars().any(|c| ('가'..='힣').contains(&c)))
                                || text.contains("474-test")
                            {
                                checks.push(format!("WARN {text} {r:?} {clip:?}"));
                            } else {
                                checks.push(format!("OK {text}"));
                            }
                        }
                    }
                }
            });
            let _ = fs::write(home().join("qa.txt"), checks.join("\n"));
        }
    }
}
fn split_archive(path: &Path) -> Result<()> {
    let packages = releases::fetch()?.items;
    let item = packages
        .iter()
        .find(|p| path.file_name().and_then(|n| n.to_str()) == p["file"].as_str())
        .ok_or("Unknown package")?;
    let (tx, _) = mpsc::channel();
    verify(item, path, &tx)?;
    let mut input = File::open(path)?;
    let folder = path.parent().unwrap().join("edl-v1");
    fs::create_dir_all(&folder)?;
    for (i, sum) in item["parts"].as_array().unwrap().iter().enumerate() {
        let name = format!("{}.{:03}", item["file"].as_str().unwrap(), i + 1);
        let output = folder.join(name);
        let mut temp = tempfile::NamedTempFile::new_in(&folder)?;
        let n = io::copy(&mut (&mut input).take(G), &mut temp)?;
        temp.as_file().sync_all()?;
        if hash(&mut File::open(temp.path())?, n)? != sum.as_str().unwrap() {
            return Err("split verification failed".into());
        }
        if output.exists()
            && output.metadata()?.len() == n
            && hash(&mut File::open(&output)?, n)? == sum.as_str().unwrap()
        {
            continue;
        }
        temp.persist_noclobber(output)?;
    }
    Ok(())
}
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}
fn windows_language(id: u16) -> &'static str {
    match id & 0x3ff {
        0x12 => "한국어",
        0x11 => "日本語",
        0x2a => "Tiếng Việt",
        0x19 => "Русский",
        4 if matches!(id, 0x0404 | 0x0c04 | 0x1404 | 0x7c04) => "繁體中文",
        4 => "简体中文",
        _ => "English",
    }
}
fn preferred(names: &[String], saved: &str, id: u16) -> (usize, bool) {
    let find = |n: &str| names.iter().position(|s| s == n);
    let manual = find(saved.trim().trim_start_matches('\u{feff}'));
    (
        manual
            .or_else(|| find(windows_language(id)))
            .or_else(|| find("English"))
            .unwrap_or(0),
        manual.is_none(),
    )
}
#[test]
fn display_language() {
    let data = Languages::parse(include_str!("languages.txt")).unwrap();
    for (id, index) in [
        (0x412, 0),
        (0x409, 1),
        (0x411, 2),
        (0x804, 3),
        (0x1004, 3),
        (0x404, 4),
        (0xc04, 4),
        (0x1404, 4),
        (0x42a, 5),
        (0x419, 6),
        (0x40c, 1),
        (0, 1),
    ] {
        assert_eq!(preferred(&data.names, "", id), (index, true));
        assert_eq!(preferred(&data.names, "auto", id), (index, true));
        assert_eq!(preferred(&data.names, "English", id), (1, false));
    }
}
// Avoid mixing Chinese glyphs from Korean and Japanese fonts on one baseline.
fn localized_fonts(mut fonts: egui::FontDefinitions, lang: usize) -> egui::FontDefinitions {
    let cjk = ["YuGothM.ttc", "msyh.ttc", "msjh.ttc"];
    let primary = match lang {
        3 => Some(cjk[1]),
        4 => Some(cjk[2]),
        _ => None,
    };
    for family in fonts.families.values_mut() {
        family.retain(|name| !cjk.contains(&name.as_str()));
        for name in cjk {
            if fonts.font_data.contains_key(name) {
                if primary == Some(name) {
                    family.insert(0, name.into());
                } else {
                    family.push(name.into());
                }
            }
        }
    }
    fonts
}
fn load_fonts() -> Result<egui::FontDefinitions> {
    let mut fonts = egui::FontDefinitions::default();
    for name in ["YuGothM.ttc", "msyh.ttc", "msjh.ttc", "segoeui.ttf"] {
        if let Ok(bytes) = fs::read(Path::new(r"C:\Windows\Fonts").join(name)) {
            let mut font = egui::FontData::from_owned(bytes);
            if name == "YuGothM.ttc" {
                // It only fills in what Malgun Gothic lacks. Its ascent is lower, which
                // would put those characters above the others in the same word.
                font.tweak.y_offset_factor = 0.21;
            }
            fonts.font_data.insert(name.into(), font.into());
            for family in fonts.families.values_mut() {
                family.push(name.into());
            }
        }
    }
    let data = fs::read(r"C:\Windows\Fonts\malgun.ttf")
        .or_else(|_| fs::read(r"C:\Windows\Fonts\segoeui.ttf"))?;
    fonts
        .font_data
        .insert("ko".into(), egui::FontData::from_owned(data).into());
    for f in fonts.families.values_mut() {
        f.insert(0, "ko".into());
    }
    let mut heading = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Ok(data) = fs::read(r"C:\Windows\Fonts\malgunbd.ttf") {
        fonts.font_data.insert(
            "malgun-bold".into(),
            egui::FontData::from_owned(data).into(),
        );
        heading.insert(0, "malgun-bold".into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("heading".into()), heading);
    Ok(fonts)
}
fn main() -> Result<()> {
    // The updater asks a staged program for its version before installing it.
    if let Some(v) = std::env::args()
        .nth(1)
        .and_then(|v| v.strip_prefix("--version-check=").map(str::to_owned))
    {
        std::process::exit((v != env!("CARGO_PKG_VERSION")) as i32);
    }
    if let Some(path) = std::env::args()
        .nth(1)
        .and_then(|v| v.strip_prefix("--check-manifest=").map(str::to_owned))
    {
        let path = Path::new(&path).canonicalize()?;
        let dir = path.parent().ok_or("No manifest directory")?;
        let packages = releases::parse(&serde_json::from_slice(&fs::read(&path)?)?)?;
        if packages.is_empty() {
            return Err("Empty manifest".into());
        }
        let (tx, _rx) = mpsc::channel();
        let mut checked = Vec::new();
        for p in &packages {
            let (_stage, root) = prepare(p, dir, &tx, &Default::default())?;
            verify(p, &dir.join(p["file"].as_str().unwrap()), &tx)?;
            let image = root.join("image");
            if kind(p) == "edl_delta" {
                diagnostics::event("stage=verify_delta");
                delta::validate(&image)?;
            }
            if kind(p) == "kernel_edl" {
                diagnostics::event("stage=verify_kernel");
                kernel_edl::verify_images(p, &image)?;
            }
            if package_category(p) == 0 || kind(p) == "edl_force49" || kernel_edl::recovery_rom(p).is_some() {
                loader_workspace(p, &root, &tx, &Default::default())?;
            }
            checked.push(serde_json::json!({"file":p["file"],"category":package_category(p),"programs":kernel_edl::programs(p)}));
        }
        fs::write(
            dir.join("flash-check.json"),
            serde_json::to_vec_pretty(&checked)?,
        )?;
        return Ok(());
    }
    if let Some(arg) = std::env::args()
        .nth(1)
        .filter(|a| a.starts_with("--catalog-report="))
    {
        let snapshot = releases::fetch()?;
        fs::write(
            Path::new(&arg[17..]),
            serde_json::to_vec_pretty(&serde_json::json!({
                "titles":snapshot.items.iter().map(|p|presentation::title(p,0)).collect::<Vec<_>>(),
                "items":snapshot.items, "tags":snapshot.tags
            }))?,
        )?;
        return Ok(());
    }
    if let Some(arg) = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("--split="))
    {
        return split_archive(Path::new(&arg[8..]));
    }

    if let Some(arg) = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("--dry-run="))
    {
        let (tx, _) = mpsc::channel();
        let dir = Path::new(&arg[10..]);
        let mut report = File::create(home().join("dry-run.txt"))?;
        use std::io::Write;
        for (i, p) in releases::fetch()?.items.into_iter().enumerate() {
            let path = dir.join(p["file"].as_str().unwrap());
            if !path.is_file() {
                return Err("missing local archive".into());
            }
            let (_stage, root) = prepare(&p, dir, &tx, &Default::default())?;
            writeln!(
                report,
                "{} OK {} {}",
                i,
                root.file_name().unwrap().to_string_lossy(),
                kernel_edl::programs(&p)
            )?;
        }
        return Ok(());
    }

    if let Some(dir) = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("--verify="))
    {
        let (tx, _) = mpsc::channel();
        for p in releases::fetch()?.items {
            verify(
                &p,
                &Path::new(&dir[9..]).join(p["file"].as_str().unwrap()),
                &tx,
            )?;
        }
        return Ok(());
    }
    let languages = std::sync::Arc::new(
        fs::read_to_string(home().join("languages.txt"))
            .ok()
            .and_then(|t| Languages::parse(&t))
            .unwrap_or_else(|| Languages::parse(include_str!("languages.txt")).unwrap()),
    );
    let selected = fs::read_to_string(home().join("language.txt")).unwrap_or_default();
    let (language, automatic) = preferred(&languages.names, &selected, unsafe {
        GetUserDefaultUILanguage()
    });
    let preview = std::env::args().any(|s| s == "--preview");
    let inert = preview || std::env::args().any(|s| s == "--ui-smoke");
    let preview_items = if inert {
        std::env::args()
            .find_map(|a| a.strip_prefix("--preview-catalog=").map(str::to_owned))
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| releases::parse(&value).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let preview_pick = if let Some(c) = std::env::args()
        .find_map(|a| a.strip_prefix("--preview-category=")?.parse::<usize>().ok())
        .filter(|_| preview)
    {
        preview_items
            .iter()
            .position(|p| package_category(p) == c)
            .unwrap_or(0)
    } else if preview && std::env::args().any(|s| s == "--preview-stock-kernel") {
        preview_items
            .iter()
            .position(|p| kind(p) == "stock_kernel")
            .unwrap_or(0)
    } else {
        0
    };
    let language = if preview {
        std::env::args()
            .find_map(|a| a.strip_prefix("--preview-lang=")?.parse::<usize>().ok())
            .filter(|n| *n < languages.names.len())
            .unwrap_or(language)
    } else {
        language
    };
    let size = if preview && std::env::args().any(|s| s == "--preview-min") {
        linear::SMALLEST
    } else if preview && std::env::args().any(|s| s == "--preview-max") {
        [1800., 960.]
    } else {
        linear::DESIGN
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size(linear::SMALLEST),
        ..Default::default()
    };
    eframe::run_native(
        "TB371FC Flash",
        opts,
        Box::new(|cc| {
            let fonts = load_fonts().map_err(|e| e.to_string())?;
            cc.egui_ctx
                .set_fonts(localized_fonts(fonts.clone(), language));
            linear::theme(&cc.egui_ctx);
            let mut history = History::new();
            let preview_driver = preview.then(|| {
                if std::env::args().any(|s| s == "--preview-driver-missing") {
                    edl::Driver::Missing
                } else {
                    edl::Driver::Ready
                }
            });
            if inert {
                history.push("USB", "미연결");
                if let Some(driver) = preview_driver {
                    history.push("USB", driver.message());
                }
                history.push("GitHub", "arkinu19 / TB371FC-OneUI9");
                if preview && std::env::args().any(|s| s == "--preview-log") {
                    for n in 1..=24 {
                        history.push(
                            "QA",
                            &format!(
                                "Sample {:02} / 24   ·   TB371FC   ·   {}",
                                n,
                                ["USB", "GitHub", "ZIP", "SHA-256"][(n - 1) % 4]
                            ),
                        );
                    }
                }
            }
            if std::env::args().any(|s| s == "--updated") {
                history.push("UPDATE", concat!("업데이트 설치 완료 · v", env!("CARGO_PKG_VERSION")));
            }
            let packages = if inert {
                PathBuf::from(r".\packages")
            } else {
                home().join("packages")
            };
            Ok(Box::new(App {
                updater: if !inert {
                    update::Updater::new()
                } else if std::env::args().any(|s| s == "--preview-update") {
                    update::Updater::preview()
                } else {
                    Default::default()
                },
                fonts,
                force_warning: preview && std::env::args().any(|s| s == "--preview-force-warning"),
                force_list: preview && std::env::args().any(|s| s == "--preview-category=4"),
                port_prompts: None,
                port_prompt: (preview && std::env::args().any(|s| s == "--preview-port"))
                    .then(manual_port::preview),
                download: if preview && std::env::args().any(|s| s == "--preview-transfer") {
                    download::Job::preview(preview_items.get(preview_pick)
                        .filter(|p| kind(p) == "edl_force49").and_then(|p| p["size"].as_u64()))
                } else {
                    Default::default()
                },
                sn: Default::default(),
                link: None,
                review: preview && std::env::args().any(|s| s == "--preview-dialog"),
                scan: None,
                scan_due: std::time::Instant::now(),
                scan_paused: false,
                usb: None,
                manual_scan: false,
                driver: preview_driver,
                state: inert.then(|| {
                    [
                        Ok(String::new()),
                        Ok(String::new()),
                        Ok(if preview_driver == Some(edl::Driver::Missing) {
                            "설치 필요".into()
                        } else {
                            String::new()
                        }),
                    ]
                }),
                feed: (!inert).then(releases::refresh),
                catalog_page: if preview_items.len() > 9 {
                    preview_pick / 8
                } else {
                    0
                },
                items: preview_items,
                refresh_due: std::time::Instant::now() + releases::PERIOD,
                remote: None,
                history,
                flow: Default::default(),
                languages,
                language,
                automatic,
                lock_choice: if preview && std::env::args().any(|s| s == "--preview-lock") {
                    4
                } else {
                    5
                },
                pick: preview_pick,
                tab: if std::env::args().any(|a| a == "--preview") {
                    std::env::args()
                        .nth(2)
                        .and_then(|x| x.parse().ok())
                        .filter(|n| matches!(*n, 0 | 1 | 3 | 4))
                        .unwrap_or(0)
                } else {
                    3
                },
                dir: packages.display().to_string(),
                kernel_base: None,
                base_hint: None,
                confirm: String::new(),
                ack: false,
                status: "작업 대기 중".into(),
                progress: 0.,
                worker: None,
            }))
        }),
    )?;
    update::finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_loaders_use_short_search_path() {
        let p = serde_json::json!({"kind":"kernel_edl","_local_test":true});

        let args = firehose_args(
            &p,
            "dummy",
            Path::new(IMAGE_PATH),
            "rawprogram_kernel_r93.xml",
        );
        assert_eq!(args[1], r"--search_path=..\image");
    }
    fn r10_release_fixture() -> Value {
        // github.com/arkinu19/TB371FC-OneUI9/releases/tag/oneui9-edl-r10
        let manifest = serde_json::from_str(include_str!("r10_release_test_fixture.json")).unwrap();
        releases::parse(&manifest).unwrap().pop().unwrap()
    }

    #[test]
    fn r10_full_and_r5_full_match_bundled_powershell() {
        // argv parity with TB371FC_R10_Flasher.ps1 and TB371FC_R5_Flasher.ps1.
        let r5 = catalog()
            .into_iter()
            .find(|p| kind(p) == "oneui_r5_full")
            .unwrap();
        for p in [r10_release_fixture(), r5] {
            assert_eq!(
                firehose_args(
                    &p,
                    r"\\.\COM123",
                    Path::new(r"C:\firmware folder\image"),
                    &kernel_edl::programs(&p),
                ),
                [
                    r"--port=\\.\COM123",
                    r"--search_path=C:\firmware folder\image",
                    "--sendxml=rawprogram0.xml,rawprogram1.xml,rawprogram2.xml,rawprogram3.xml,rawprogram4.xml,rawprogram5.xml,patch0.xml,patch1.xml,patch2.xml,patch3.xml,patch4.xml,patch5.xml",
                    "--memoryname=ufs",
                    "--noprompt",
                    "--showpercentagecomplete",
                    "--zlpawarehost=1",
                    "--setactivepartition=1",
                ]
            );
        }
    }

    #[test]
    fn boot_lun_change_requires_exact_r10_profile_and_preserves_other_routes() {
        let r10 = r10_release_fixture();
        for (key, replacement) in [
            ("model", serde_json::json!("other")),
            ("file", serde_json::json!("other.zip")),
            ("root", serde_json::json!("other")),
            ("size", serde_json::json!(6_313_187_280u64)),
            ("parts", Value::Null),
        ] {
            let mut other = r10.clone();
            other[key] = replacement;
            assert!(!set_boot_lun_one(&other), "{key}");
        }
        for i in 0..r10["parts"].as_array().unwrap().len() {
            let mut other = r10.clone();
            other["parts"][i] = serde_json::json!("0".repeat(64));
            assert!(!set_boot_lun_one(&other), "part {i}");
        }
        let mut renamed = r10.clone();
        renamed["title"] = serde_json::json!("Localized release");
        assert!(set_boot_lun_one(&renamed));
        let mut generic = r10.clone();
        generic["parts"].as_array_mut().unwrap().reverse();
        assert!(!set_boot_lun_one(&generic));
        for k in [
            "zui_full",
            "r6_update",
            "r6_delta",
            "r7_update",
            "r7_delta",
            "kernel_su",
            "kernel_edl",
            "stock_kernel",
            "unknown",
        ] {
            let mut other = r10.clone();
            other["kind"] = serde_json::json!(k);
            let args = firehose_args(&other, "test", Path::new("image"), &rom_programs(&other));
            assert_eq!(args.len(), 7, "{k}");
            assert_eq!(args.last().unwrap(), "--zlpawarehost=1", "{k}");
        }
        assert_eq!(
            firehose_args(
                &generic,
                "test",
                Path::new("image"),
                &rom_programs(&generic)
            )
            .len(),
            7
        );
    }

    #[test]
    fn r10_prepared_receipt_rejects_identity_and_metadata_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = r10_release_fixture();
        let stage = dir
            .path()
            .join("prepared-TB371FC_OneUI9.0_R10_EDL_Full.zip-test");
        let root = stage.join("tb371fc-edl-r10");
        let img = root.join("image");
        fs::create_dir_all(&img).unwrap();
        for name in kernel_edl::programs(&p).split(',') {
            fs::write(img.join(name), "<data/>").unwrap();
        }
        // Exercise the protected receipt and metadata checks only, with a
        // small local fixture; this deliberately does not claim ZIP verification.
        prepared::save(&p, &stage, &Default::default()).unwrap();
        assert_eq!(prepared::find(&p, dir.path()), Some(root.clone()));
        let mut other = p.clone();
        other["parts"][0] = serde_json::json!("0".repeat(64));
        assert!(!prepared::valid(&other, &root));
        fs::write(img.join("patch0.xml"), "<data changed='yes'/>").unwrap();
        assert!(prepared::find(&p, dir.path()).is_none());
    }
    /// What stopped a real install: Windows moved the change time of files that
    /// were still exactly what had been extracted.
    #[test]
    fn prepared_files_with_moved_times_are_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let p = r10_release_fixture();
        let stage = dir.path().join("prepared-TB371FC_OneUI9.0_R10_EDL_Full.zip-test");
        let root = stage.join("tb371fc-edl-r10");
        let img = root.join("image");
        fs::create_dir_all(&img).unwrap();
        for name in kernel_edl::programs(&p).split(',') {
            fs::write(img.join(name), "<data/>").unwrap();
        }
        let file = img.join("tz.mbn");
        fs::write(&file, b"good").unwrap();
        prepared::save(&p, &stage, &Default::default()).unwrap();
        let touch = |data: &[u8]| {
            let time = fs::metadata(&file).unwrap().modified().unwrap();
            thread::sleep(Duration::from_millis(30));
            fs::write(&file, data).unwrap();
            let f = File::options().write(true).open(&file).unwrap();
            f.set_modified(time).unwrap();
        };
        let receipt = || fs::read(stage.join("ready.dpapi")).unwrap();
        let old = receipt();
        touch(b"good");
        assert_eq!(prepared::find(&p, dir.path()), Some(root.clone()));
        // The new times are kept, so the next look is quick again.
        let new = receipt();
        assert_ne!(old, new);
        assert!(prepared::valid(&p, &root) && receipt() == new);
        // Other contents of the same size and date are still found out.
        touch(b"evil");
        assert!(!prepared::valid(&p, &root));
        touch(b"good");
        assert!(prepared::valid(&p, &root));
        fs::write(img.join("extra.bin"), b"x").unwrap();
        assert!(!prepared::valid(&p, &root));
    }
    #[test]
    fn join_and_reject_corrupt_part() {
        let d = tempfile::tempdir().unwrap();
        let (tx, _) = mpsc::channel();
        let spec = serde_json::json!({"file":"demo.zip","size":3,"parts":["ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"]});
        let part = d.path().join("demo.zip.001");
        fs::write(&part, b"bad").unwrap();
        assert!(obtain(&spec, d.path(), &tx, &Default::default()).is_err());
        assert!(!d.path().join("demo.zip").exists());
        fs::write(&part, b"abc").unwrap();
        let result = obtain(&spec, d.path(), &tx, &Default::default()).unwrap();
        assert_eq!(fs::read(&result).unwrap(), b"abc");
        fs::write(&result, b"ab").unwrap();
        assert!(verify(&spec, &result, &tx).is_err());
    }
    #[test]
    fn prepare_does_not_stage_programs_from_firmware_zip() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("guard.zip");
        let mut w = zip::ZipWriter::new(File::create(&zip).unwrap());
        for (name, contents) in [
            ("guard/image/rawprogram_ksu.xml", b"<data/>".as_slice()),
            ("guard/image/boot.img", b"fixture boot".as_slice()),
            (
                "guard/image/prog_firehose_ddr.elf",
                b"not the bundled USB loader".as_slice(),
            ),
            (
                "guard/tools/QSaharaServer.exe",
                b"not a bundled Windows tool".as_slice(),
            ),
            ("guard/image/local.exe", b"not executable input".as_slice()),
        ] {
            w.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(contents).unwrap();
        }
        w.finish().unwrap();
        let bytes = fs::read(zip).unwrap();
        let item = serde_json::json!({"file":"guard.zip","root":"guard","kind":"kernel_su",
            "size":bytes.len(),"parts":[format!("{:x}",Sha256::digest(bytes))]});
        let (tx, _) = mpsc::channel();
        let (_stage, ready) = prepare(&item, dir.path(), &tx, &Default::default()).unwrap();
        assert!(ready.join("image/boot.img").exists());
        assert!(!ready.join("image/prog_firehose_ddr.elf").exists());
        assert!(!ready.join("image/local.exe").exists());
        assert!(!ready.join("tools").exists());
        let (tx, rx) = mpsc::channel();
        let (_, again) = prepare(&item, dir.path(), &tx, &Default::default()).unwrap();
        assert_eq!(ready, again);
        assert_eq!(
            rx.try_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            ["검증된 압축 해제 파일 재사용"]
        );
        let mut changed = item.clone();
        changed["parts"][0] = Value::from("a".repeat(64));
        assert!(prepared::find(&changed, dir.path()).is_none());
        fs::write(ready.join("image/boot.img"), b"altered boot").unwrap();
        assert!(prepared::find(&item, dir.path()).is_none());
        let (_, repaired) = prepare(&item, dir.path(), &tx, &Default::default()).unwrap();
        assert_eq!(
            fs::read(repaired.join("image/boot.img")).unwrap(),
            b"fixture boot"
        );
        fs::remove_file(repaired.join("image/rawprogram_ksu.xml")).unwrap();
        assert!(prepared::find(&item, dir.path()).is_none());
    }
    /// Extracts a whole downloaded package twice, as two installs would.
    #[test]
    #[ignore = "requires TB371FC_QA_PACKAGE, a downloaded full package ZIP; prepares files only"]
    fn a_real_package_is_extracted_once() {
        let zip = PathBuf::from(std::env::var_os("TB371FC_QA_PACKAGE").unwrap());
        let name = zip.file_name().unwrap().to_str().unwrap();
        let feed = releases::fetch().unwrap();
        let p = feed.items.into_iter().find(|p| p["file"] == name).unwrap();
        // Next to the ZIP, so that a link is enough and nothing of the user's is touched.
        let dir = tempfile::Builder::new().prefix("qa-once-").tempdir_in(zip.parent().unwrap()).unwrap();
        fs::hard_link(&zip, dir.path().join(name)).unwrap();
        let (tx, _rx) = mpsc::channel();
        let clock = std::time::Instant::now();
        let (kept, root) = prepare(&p, dir.path(), &tx, &Default::default()).unwrap();
        println!("first {:.1}s", clock.elapsed().as_secs_f32());
        assert!(kept.is_none());
        let receipt = || fs::read(root.parent().unwrap().join("ready.dpapi")).unwrap();
        for wait in [4, 0] {
            thread::sleep(Duration::from_secs(wait));
            let (old, clock) = (receipt(), std::time::Instant::now());
            let (_, again) = prepare(&p, dir.path(), &tx, &Default::default()).unwrap();
            println!("again {:.2}s, times moved: {}", clock.elapsed().as_secs_f32(), old != receipt());
            assert_eq!(again, root);
        }
    }
    #[test]
    #[ignore = "local R5 ZIP, prepares files only"]
    fn prepare_r5_offline() {
        let dir = PathBuf::from(std::env::var_os("TB371FC_QA_FIRMWARE").unwrap());
        let p = catalog()
            .into_iter()
            .find(|p| kind(p) == "oneui_r5_full")
            .unwrap();
        assert!(dir.join(p["file"].as_str().unwrap()).is_file());
        let (tx, _) = mpsc::channel();
        let (_, root) = prepare(&p, &dir, &tx, &Default::default()).unwrap();
        assert_eq!(prepared::find(&p, &dir).unwrap(), root);
        let (tx, rx) = mpsc::channel();
        let (_, again) = prepare(&p, &dir, &tx, &Default::default()).unwrap();
        assert_eq!(again, root);
        assert_eq!(
            rx.try_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            ["검증된 압축 해제 파일 재사용"]
        );
    }
    #[test]
    #[ignore = "requires the firmware ZIPs named in src/catalog_test_fixture.json"]
    fn check_xml_and_payloads() {
        let folder = PathBuf::from(
            std::env::var_os("TB371FC_QA_FIRMWARE")
                .expect("Set TB371FC_QA_FIRMWARE to the firmware ZIP directory"),
        );
        for item in &catalog() {
            let mut z = zip::ZipArchive::new(
                File::open(folder.join(item["file"].as_str().unwrap())).unwrap(),
            )
            .unwrap();
            let prefix = format!("{}/image/", item["root"].as_str().unwrap());
            for name in kernel_edl::programs(item).split(',') {
                let mut content = String::new();
                z.by_name(&format!("{prefix}{name}"))
                    .unwrap()
                    .read_to_string(&mut content)
                    .unwrap();
                if name.starts_with("rawprogram") {
                    for entry in content.split("filename=\"").skip(1) {
                        let file = entry.split('"').next().unwrap();
                        if !file.is_empty() {
                            assert!(
                                z.by_name(&format!("{prefix}{file}")).is_ok(),
                                "{name} {file}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn a_running_amount_keeps_one_line() {
        let (mut history, mut flow) = (History::new(), linear::Flow::default());
        let mut say = |s: &str| {
            history.push("INFO", s);
            flow.hear(s);
        };
        say("연결");
        for n in 0..3000 {
            say(&format!("읽는 중 {}.{} GiB / 300.0 GiB", n / 10, n % 10));
        }
        say("확인 중 1.0 GiB / 300.0 GiB");
        say("끝");
        say("끝");
        say("쓰기 · 1.25%");
        say("쓰기 · 97.50%");
        let lines: Vec<_> = history.lines.iter().map(|l| l.split_once("·  ").unwrap().1).collect();
        let wanted = ["연결", "읽는 중 299.9 GiB / 300.0 GiB", "확인 중 1.0 GiB / 300.0 GiB", "끝", "끝", "쓰기 · 97.50%"];
        assert_eq!(lines, wanted);
        assert_eq!(flow.heard, wanted);
    }
    #[test]
    fn a_running_amount_keeps_one_line_between_the_lines_of_a_tool() {
        let mut history = History::new();
        for n in 0..1000 {
            history.push("INFO", &format!("쓰기 · {}.{}%", n / 10, n % 10));
            history.raw(&format!("[fh_loader] {n}% of 100%"));
        }
        assert_eq!(history.lines.iter().filter(|l| !l.raw).count(), 1);
        assert!(history.lines[999].ends_with("쓰기 · 99.9%"));
        // Neither shortened nor translated.
        let long = "x 끝 ".repeat(2000);
        history.raw(&long);
        assert!(history.copy(&|_| String::new()).ends_with(&format!("  9008 LOG  ·  {long}")));
        assert_eq!(history.lines.len(), 1002);
    }
    #[test]
    fn language_table() {
        let data = Languages::parse(include_str!("languages.txt")).unwrap();
        assert_eq!(data.names.len(), 7);
        for i in 1..7 {
            for row in &data.rows {
                assert_eq!(data.translate(i, &row[0]), row[i]);
            }
        }
    }
    #[test]
    fn only_catalog_zip_downloads_and_known_actions() {
        let (tx, _) = mpsc::channel();
        for n in [7, 8, 9, 10, usize::MAX] {
            let err = task(
                n,
                None,
                PathBuf::new(),
                &tx,
                &Default::default(),
                &mpsc::channel().0,
                None,
            )
            .unwrap_err();
            assert_eq!(err.to_string(), "Unsupported action");
        }
        let list = catalog();
        assert!(!list.is_empty());
        assert!(list
            .iter()
            .all(|item| item["file"].as_str().unwrap().ends_with(".zip")));
        assert!(list
            .iter()
            .any(|item| item["file"] == "TB371FC_ZUI_16.0.474_Stock_Restore_EDL.zip"));
        assert!(list
            .iter()
            .any(|item| item["file"] == "TB371FC_OneUI9.0_R9.3_EDL_Full.zip"));
    }
    #[test]
    fn edl_guidance_matches_authorization() {
        assert_eq!(edl_prompt(true), "EDL 모드로 진입합니다");
        assert_eq!(
            edl_prompt(false),
            "ADB 연결 감지 안됨 · 9008 대기 · 전원을 끈 뒤 볼륨 + 를 누른 채 USB 연결"
        );
        let table = Languages::parse(include_str!("languages.txt")).unwrap();
        for lang in 1..7 {
            for text in [
                edl_prompt(false),
                edl_prompt(true),
                edl::INSTALL,
                edl::REPAIR,
                "검사 중단", "대기 중단", "로더 중단", "읽기 중단", "중단 처리 중",
                "PC 검사를 중단했습니다. 기기에 전송하지 않았습니다.",
                "EDL 작업을 중단했습니다. 파티션 쓰기를 시작하지 않았습니다.",
            ] {
                assert!(!table
                    .translate(lang, text)
                    .chars()
                    .any(|c| ('가'..='힣').contains(&c)));
            }
        }
    }
}
