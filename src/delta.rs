//! Multi-base delta updater. TB371FC LUN 0 geometry is deliberately not set by a release.
use super::*;
const START: u64 = 8968;
const END: u64 = START + 2652160;
const META: u64 = 3205640;
const LAST: &str = r#"<program SECTOR_SIZE_IN_BYTES="4096" file_sector_offset="0" filename="vbmeta_system.img" label="vbmeta_system_a" num_partition_sectors="1" partofsingleimage="false" physical_partition_number="0" readbackverify="false" size_in_KB="4.0" sparse="false" start_byte_hex="0x30ea08000" start_sector="3205640" />"#;

fn table(dir: &Path) -> Result<Value> {
    let mut data = String::new();
    File::open(dir.join("bases_manifest.json"))?
        .take(524289)
        .read_to_string(&mut data)?;
    if data.len() > 524288 {
        return Err("Delta manifest too large".into());
    }
    let t: Value = serde_json::from_str(&data)?;
    if t["super_data_start_sector"] != START
        || t["vbmeta_system_start_sector"] != META
        || !t["target_vbmeta_system_sha256"]
            .as_str()
            .is_some_and(releases::sha_text)
        || !t["bases"]
            .as_object()
            .is_some_and(|rows| (1..=256).contains(&rows.len()))
    {
        return Err("Invalid TB371FC delta profile".into());
    }
    Ok(t)
}
fn meta_hash(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    if f.metadata()?.len() != 4096 {
        return Err("Invalid vbmeta_system size".into());
    }
    hash(&mut f, 4096)
}
pub fn validate(dir: &Path) -> Result<()> {
    let t = table(dir)?;
    if t["target_vbmeta_system_sha256"] != meta_hash(&dir.join("vbmeta_system.img"))? {
        return Err("Delta target hash mismatch".into());
    }
    for (digest, row) in t["bases"].as_object().unwrap() {
        let name = row["xml"]
            .as_str()
            .filter(|s| profile::raw_name(s))
            .ok_or("Unsafe delta XML name")?;
        if !releases::sha_text(digest) || t["target_vbmeta_system_sha256"] == *digest {
            return Err("Invalid delta source".into());
        }
        let mut doc = String::new();
        File::open(dir.join(name))?
            .take(2097153)
            .read_to_string(&mut doc)?;
        let lines = doc.lines().map(str::trim).collect::<Vec<_>>();
        if doc.len() > 2097152
            || lines.len() < 5
            || lines[..2] != [r#"<?xml version="1.0" encoding="utf-8"?>"#, "<data>"]
            || lines[lines.len() - 2..] != [LAST, "</data>"]
        {
            return Err("Unrecognized delta layout".into());
        }
        let mut next = START;
        let mut changed = 0;
        for line in &lines[2..lines.len() - 2] {
            let (offset, count) = line
                .split_once("filename=\"sd_")
                .and_then(|(_, s)| s.split_once(".img\""))
                .and_then(|(s, _)| s.split_once('_'))
                .ok_or("Missing delta extent")?;
            let offset = offset.parse::<u64>()?;
            let count = count.parse::<u64>()?;
            if offset >= END - START
                || count == 0
                || count > END - START - offset
                || START + offset < next
            {
                return Err("Invalid delta range".into());
            }
            let start = START + offset;
            let file = format!("sd_{offset}_{count}.img");
            let expected = format!(
                r#"<program SECTOR_SIZE_IN_BYTES="4096" file_sector_offset="0" filename="{file}" label="super" num_partition_sectors="{count}" physical_partition_number="0" sparse="false" start_sector="{start}" />"#
            );
            if *line != expected || fs::metadata(dir.join(file))?.len() != count * 4096 {
                return Err("Delta extent mismatch".into());
            }
            next = start + count;
            changed += count;
        }
        // The generator coalesces nearby changed sectors into a single write.
        if row["extents"] != lines.len() - 4
            || row["delta_bytes"] != changed * 4096
            || !row["changed_sectors"]
                .as_u64()
                .is_some_and(|n| n > 0 && n <= changed)
        {
            return Err("Incomplete delta".into());
        }
    }
    Ok(())
}
pub fn select(dir: &Path, digest: &str) -> Result<String> {
    let t = table(dir)?;
    if t["target_vbmeta_system_sha256"] == digest {
        return Err("이미 적용된 업데이트입니다.".into());
    }
    Ok(t["bases"][digest]["xml"]
        .as_str()
        .filter(|s| profile::raw_name(s))
        .ok_or("현재 시스템과 일치하는 업데이트 경로가 없습니다. 기록하지 않았습니다.")?
        .to_owned())
}
pub fn read(tools: &Path, port: &str, tx: &Tx, after: bool) -> Result<String> {
    let d = tempfile::tempdir()?;
    note(
        tx,
        if after { 0.96 } else { 0.07 },
        "EDL · vbmeta_system SHA-256",
    );
    fs::write(
        d.path().join("read.xml"),
        format!(
            r#"<?xml version="1.0" ?><data><read SECTOR_SIZE_IN_BYTES="4096" filename="live.img" physical_partition_number="0" num_partition_sectors="1" start_sector="{META}" /></data>"#
        ),
    )?;
    let log = d.path().join("read.log");
    let out = File::create_new(&log)?;
    let mut child = cmd(tools.join("fh_loader.exe"))
        .current_dir(d.path())
        .arg(format!("--port={port}"))
        .args([
            "--memoryname=ufs",
            "--noprompt",
            "--zlpawarehost=1",
            "--sendxml=read.xml",
            "--search_path=.",
        ])
        .stdout(out.try_clone()?)
        .stderr(out)
        .spawn()?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err("EDL read failed".into());
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("EDL read timeout".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let bytes = fs::read(log)?;
    let report = String::from_utf8_lossy(&bytes);
    if !report.contains("All Finished Successfully") || report.contains("{ERROR:") {
        return Err("EDL vbmeta_system read failed".into());
    }
    meta_hash(&d.path().join("live.img"))
}
pub fn verify_after(dir: &Path, digest: &str) -> Result<()> {
    if table(dir)?["target_vbmeta_system_sha256"] != digest {
        return Err("EDL 쓰기 검증 실패 · 자동 재부팅을 중단했습니다.".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_base_and_bounds() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        fs::write(dir.join("vbmeta_system.img"), [0; 4096]).unwrap();
        let target = meta_hash(&dir.join("vbmeta_system.img")).unwrap();
        let mut t = serde_json::json!({"super_data_start_sector":START,"vbmeta_system_start_sector":META,"target_vbmeta_system_sha256":target,"bases":{}});
        let doc=format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<data>\n<program SECTOR_SIZE_IN_BYTES=\"4096\" file_sector_offset=\"0\" filename=\"sd_0_1.img\" label=\"super\" num_partition_sectors=\"1\" physical_partition_number=\"0\" sparse=\"false\" start_sector=\"8968\" />\n{LAST}\n</data>");
        fs::write(dir.join("sd_0_1.img"), [0; 4096]).unwrap();
        for (hash, name) in [
            (&a, "rawprogram_future1.xml"),
            (&b, "rawprogram_future2.xml"),
        ] {
            t["bases"][hash] =
                serde_json::json!({"xml":name,"extents":1,"changed_sectors":1,"delta_bytes":4096});
            fs::write(dir.join(name), &doc).unwrap();
        }
        fs::write(dir.join("bases_manifest.json"), t.to_string()).unwrap();
        validate(dir).unwrap();
        assert_eq!(select(dir, &b).unwrap(), "rawprogram_future2.xml");
        assert!(select(dir, &target).is_err() && select(dir, &"c".repeat(64)).is_err());
        assert!(verify_after(dir, &target).is_ok() && verify_after(dir, &a).is_err());
        fs::write(dir.join("rawprogram_future1.xml"), doc.replace("8968", "0")).unwrap();
        assert!(validate(dir).is_err());
    }
}
