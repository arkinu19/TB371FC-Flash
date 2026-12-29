//! Match an already signed KOTA target against live vbmeta_a before programming.
use super::*;

const SIZE: usize = 16 * 4096;

// Matches work/r11-4/policy/catalog.py family_fingerprint. The boot descriptor
// changes with the kernel. Keep all other descriptors and the AVB public key.
fn fingerprint(data: &[u8]) -> Result<String> {
    if data.len() != SIZE {
        return Err("Invalid vbmeta_a size".into());
    }
    let image = avb::parse(data)?;
    let mut sha = Sha256::new();
    sha.update(image.key);
    let mut boots = 0;
    for d in image.rows {
        if avb::hash_row(d).is_some_and(|h| h.name == b"boot") {
            boots += 1;
        } else {
            sha.update(d);
        }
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
        if !kernel_edl::permitted(p, &row)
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

// A previous kernel may no longer boot. Compare the unchanged descriptors of
// its top-level vbmeta, then compute the *new* chain with the live child.
fn resolve(p: &Value, img: &Path, live: &[u8], child: &[u8]) -> Result<String> {
    let family = fingerprint(live)?;
    if child.len() != 4096 { return Err("Invalid vbmeta_system size".into()); }
    let system = avb::parse(child)?;
    let mut found = None;
    for base in kernel_edl::available(p) {
        let xml = format!("rawprogram_kernel_{base}.xml");
        if target(p, &xml)? != Some(family.as_str()) { continue; }
        let text = fs::read_to_string(img.join(&xml))?;
        let name = text.split("filename=\"").nth(2).and_then(|s| s.split_once('"'))
            .map(|(name, _)| name).filter(|name| releases::token(name, 80))
            .ok_or("Invalid recovery vbmeta filename")?;
        let data = fs::read(img.join(name))?;
        let top = avb::parse(&data)?;
        top.chain("vbmeta_system", &system)?;
        let digest = format!("{:x}", Sha256::new().chain_update(top.signed)
            .chain_update(system.signed).finalize());
        if p["edl_recovery"]["chains"][base] != digest { continue; }
        if found.replace(xml).is_some() { return Err("Ambiguous kernel recovery base".into()); }
    }
    found.ok_or_else(|| "호환되는 커널 복구 기반이 없습니다. / No matching signed recovery chain.".into())
}

pub(super) fn check(p: &Value, program: &str, img: &Path, tools: &Path, port: &str, tx: &Tx, ctl: Option<&prewrite::Control>) -> Result<String> {
    let recovery = kernel_edl::recovery_rom(p).is_some();
    let expected = if recovery { None } else { target(p, program)? };
    if !recovery && expected.is_none() { return Ok(program.to_owned()); }
    note(tx, 0.07, "EDL · vbmeta_a kernel family");
    let dir = tempfile::tempdir()?;
    let system = if recovery {
        r#"<read SECTOR_SIZE_IN_BYTES="4096" filename="system.img" physical_partition_number="0" num_partition_sectors="1" start_sector="3205640" />"#
    } else { "" };
    fs::write(
        dir.path().join("read.xml"),
        format!(r#"<?xml version="1.0" ?><data><read SECTOR_SIZE_IN_BYTES="4096" filename="live.img" physical_partition_number="4" num_partition_sectors="16" start_sector="155450" />{system}</data>"#),
    )?;
    let log = dir.path().join("read.log");
    let out = File::create_new(&log)?;
    let mut command = cmd(tools.join("fh_loader.exe"));
    command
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
        .stderr(out);
    let mut raw = tool_log::ToolLog::start(&command, &log);
    let mut child = raw.spawned(command.spawn())?;
    prewrite::wait_for_read(&mut child, &mut raw, ctl, &log, "EDL vbmeta_a read failed")?;
    let mut live = Vec::new();
    File::open(dir.path().join("live.img"))?
        .take((SIZE + 1) as u64)
        .read_to_end(&mut live)?;
    if let Some(expected) = expected {
        confirm(&live, expected)?;
        return Ok(program.to_owned());
    }
    let mut child = Vec::new();
    File::open(dir.path().join("system.img"))?.take(4097).read_to_end(&mut child)?;
    resolve(p, img, &live, &child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the archived release and offline vbmeta fixtures"]
    fn offline_edl_recovery() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let qa = work.join("kernel-v9-flash-edl");
        let dir = qa.join("qa");
        let input = fs::read(dir.join("tb371fc-flash-v1.json")).unwrap();
        let doc: Value = serde_json::from_slice(&input).unwrap();
        let items = releases::parse(&doc).unwrap();
        assert_eq!(items.len(), 2);
        let child = fs::read(qa.join("r13.img")).unwrap();
        let (tx, _) = mpsc::channel();
        let archive = work.join("kernel-v3/v3.2-chgfix");
        let candidate = work.join("r14-1-editor-ota/release38/pack/candidate");
        for p in items {
            assert_eq!(kernel_edl::recovery_rom(&p), Some("R14.1"));
            assert_eq!(kernel_edl::available(&p).count(), 2);
            assert_eq!(flash_session::destination(&p, None).unwrap(), "");
            assert!(flash_session::destination(&p, Some("r93")).is_err());
            let (_tmp, root) = prepare(&p, &dir, &tx, &Default::default()).unwrap();
            let img = root.join("image");
            kernel_edl::verify_images(&p, &img).unwrap();
            for variant in ["nonroot", "ksunext"] {
                let from = fs::read(archive.join(variant).join("r93/vbmeta.img")).unwrap();
                assert_eq!(resolve(&p, &img, &from, &child).unwrap(), "rawprogram_kernel_r93.xml");
                let wrong = fs::read(archive.join(variant).join("r7/vbmeta.img")).unwrap();
                assert!(resolve(&p, &img, &wrong, &child).is_err());
                let other = fs::read(candidate.join("r113").join(variant).join("vbmeta.img")).unwrap();
                assert_eq!(resolve(&p, &img, &other, &child).unwrap(), "rawprogram_kernel_r113.xml");
                let mut broken = child.clone();
                broken[256] ^= 1;
                assert!(resolve(&p, &img, &from, &broken).is_err());
                let orig = fs::read(candidate.join("r93").join(variant).join("vbmeta_system.img")).unwrap();
                assert!(resolve(&p, &img, &from, &orig).is_err());
            }
        }
        for field in ["edl_recovery", "variant", "build", "kota_sha256"] {
            let mut bad = doc.clone();
            bad["packages"][0].as_object_mut().unwrap().remove(field);
            assert!(releases::parse(&bad).is_err(), "{field}");
        }
        let mut bad = doc.clone();
        bad["packages"][0]["edl_recovery"]["min_rom"] = 0.into();
        assert!(releases::parse(&bad).is_err());
        let mut bad = doc.clone();
        bad["packages"][0]["edl_recovery"]["chains"] = doc["packages"][1]["edl_recovery"]["chains"].clone();
        assert!(releases::parse(&bad).is_err());
        let mut bad = doc.clone();
        bad["kernel_index"] = doc["kernel_index"].as_str().unwrap().replace("|38|", "|37|").into();
        assert!(releases::parse(&bad).is_err());
    }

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
