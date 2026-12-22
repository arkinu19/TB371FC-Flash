//! Match an already signed KOTA target against live vbmeta_a before programming.
use super::*;

const SIZE: usize = 16 * 4096;

fn field(data: &[u8], pos: usize) -> Result<usize> {
    let raw = data.get(pos..pos + 8).ok_or("Truncated AVB field")?;
    let n = u64::from_be_bytes(raw.try_into()?);
    if n > SIZE as u64 {
        return Err("Invalid AVB field".into());
    }
    Ok(n as usize)
}

// Matches work/r11-4/policy/catalog.py family_fingerprint. The boot descriptor
// changes with the kernel. Keep all other descriptors and the AVB public key.
fn fingerprint(data: &[u8]) -> Result<String> {
    if data.len() != SIZE || &data[..4] != b"AVB0" || data[120..124] != [0; 4] {
        return Err("Invalid vbmeta_a header or flags".into());
    }
    let auth = field(data, 12)?;
    let aux_len = field(data, 20)?;
    let aux = 256 + auth;
    let limit = aux + aux_len;
    let key = aux + field(data, 64)?;
    let key_len = field(data, 72)?;
    let mut pos = aux + field(data, 96)?;
    let end = pos + field(data, 104)?;
    if auth == 0
        || aux_len == 0
        || limit > SIZE
        || key_len == 0
        || key + key_len > limit
        || end > limit
        || (pos < key + key_len && key < end)
    {
        return Err("Invalid vbmeta_a auxiliary data".into());
    }
    let mut sha = Sha256::new();
    sha.update(&data[key..key + key_len]);
    let mut boots = 0;
    while pos < end {
        if pos + 16 > end {
            return Err("Truncated AVB descriptor".into());
        }
        let len = 16 + field(data, pos + 8)?;
        if len % 8 != 0 || pos + len > end {
            return Err("Invalid AVB descriptor".into());
        }
        let d = &data[pos..pos + len];
        if len >= 136
            && d[..8] == 2u64.to_be_bytes()
            && d[56..60] == 4u32.to_be_bytes()
            && &d[132..136] == b"boot"
        {
            boots += 1;
        } else {
            sha.update(d);
        }
        pos += len;
    }
    if boots != 1 {
        return Err("Expected one boot hash descriptor".into());
    }
    Ok(format!("{:x}", sha.finalize()))
}

fn target<'a>(p: &'a Value, program: &str) -> Result<Option<&'a str>> {
    let index = p["kernel_index"]
        .as_str()
        .ok_or("Missing signed kernel index")?;
    let mut lines = index.lines();
    lines.next().ok_or("Missing KOTA header")?;
    lines.next_back().ok_or("Missing KOTA signature")?;
    let mut width = None;
    let mut found = None;
    for line in lines {
        let row: Vec<_> = line.split('|').collect();
        if !matches!(row.len(), 9 | 12 | 13) || *width.get_or_insert(row.len()) != row.len() {
            return Err("Invalid KOTA row format".into());
        }
        if row.len() != 13
            || row[7] == "-"
            || p["variant"] != row[1]
            || program != format!("rawprogram_kernel_{}.xml", row[0])
            || p["build"].as_u64() != Some(row[2].parse::<u64>()?)
            || p["kota_sha256"] != row[7]
        {
            continue;
        }
        if !matches!(row[9], "normal" | "recommended")
            || row[10] != "0"
            || !releases::sha_text(row[12])
            || found.is_some()
        {
            return Err("Unsupported or ambiguous KOTA family".into());
        }
        found = Some(row[12]);
    }
    if matches!(width, Some(9 | 12)) {
        return Ok(None);
    }
    Ok(Some(
        found.ok_or("No signed kernel family for this program")?,
    ))
}

fn confirm(live: &[u8], expected: &str) -> Result<()> {
    if fingerprint(live)? != expected {
        return Err("선택한 커널 기반과 기기가 일치하지 않습니다. / Kernel base mismatch.".into());
    }
    Ok(())
}

pub(super) fn check(p: &Value, program: &str, tools: &Path, port: &str, tx: &Tx) -> Result<()> {
    let Some(expected) = target(p, program)? else {
        return Ok(());
    };
    note(tx, 0.07, "EDL · vbmeta_a kernel family");
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("read.xml"),
        r#"<?xml version="1.0" ?><data><read SECTOR_SIZE_IN_BYTES="4096" filename="live.img" physical_partition_number="4" num_partition_sectors="16" start_sector="155450" /></data>"#,
    )?;
    let log = dir.path().join("read.log");
    let out = File::create_new(&log)?;
    let mut child = cmd(tools.join("fh_loader.exe"))
        .current_dir(dir.path())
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
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("EDL vbmeta_a read failed".into()),
            Ok(None) if start.elapsed() < Duration::from_secs(45) => {
                thread::sleep(Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("EDL vbmeta_a read stopped or timed out".into());
            }
        }
    }
    let bytes = fs::read(log)?;
    let report = String::from_utf8_lossy(&bytes);
    if !report.contains("All Finished Successfully") || report.contains("{ERROR:") {
        return Err("EDL vbmeta_a read failed".into());
    }
    let mut live = Vec::new();
    File::open(dir.path().join("live.img"))?
        .take((SIZE + 1) as u64)
        .read_to_end(&mut live)?;
    confirm(&live, expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_and_invalid_inputs() {
        let p = serde_json::json!({"kernel_index":include_str!("../profiles/kernel-ota-4.kmi")});
        assert_eq!(target(&p, "rawprogram_kernel_r93.xml").unwrap(), None);
        for size in [0, 256, SIZE - 1, SIZE, SIZE + 1] {
            assert!(fingerprint(&vec![0; size]).is_err());
        }
    }

    #[test]
    #[ignore = "requires local published KOTA releases outside Flash repository"]
    fn v4_published_families() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel-v4/release-v4-48-49/published");
        let index = fs::read_to_string(dir.join("kernel_manifest.kmi")).unwrap();
        assert!(kernel_signature::verify(&index));
        for (variant, build) in [("ksunext", 48), ("nonroot", 49)] {
            let mut file = File::open(dir.join(format!("TB371FC-{variant}.kota"))).unwrap();
            let size = file.metadata().unwrap().len();
            let sha = hash(&mut file, size).unwrap();
            let mut z = zip::ZipArchive::new(file).unwrap();
            let mut p = serde_json::json!({"variant":variant,"build":build,"kota_sha256":sha,"kernel_index":index});
            let mut images = Vec::new();
            for base in ["r5", "r43", "r7", "r93", "r113"] {
                let row = kernel_edl::index_rows(&index)
                    .find(|r| r[0] == base && r[7] == sha)
                    .unwrap();
                let mut live = Vec::new();
                z.by_name(&format!("assets/{}.img", row[6]))
                    .unwrap()
                    .read_to_end(&mut live)
                    .unwrap();
                let program = format!("rawprogram_kernel_{base}.xml");
                let expected = target(&p, &program).unwrap().unwrap();
                confirm(&live, expected).unwrap();
                for offset in [0, 12, 20, 64, 72, 96, 104, 120, 256 + 576 + 8] {
                    let mut broken = live.clone();
                    broken[offset] ^= 0xff;
                    assert!(confirm(&broken, expected).is_err());
                }
                images.push((base, live, expected.to_owned()));
            }
            for (src, image, _) in &images {
                for (dest, _, expected) in &images {
                    let shared = matches!(*src, "r43" | "r7") && matches!(*dest, "r43" | "r7");
                    assert_eq!(confirm(image, expected).is_ok(), src == dest || shared);
                }
            }
            p["build"] = 999.into();
            assert!(target(&p, "rawprogram_kernel_r93.xml").is_err());
        }
    }
}
