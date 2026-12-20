//! GitHub supplies the visible packages and the signed KOTA3 routing table.
//! The client owns the trust key, device checks and allowed partition layout.
use super::*;
use std::collections::HashSet;

fn base_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
}

fn program_name(base: &str) -> String {
    format!("rawprogram_kernel_{base}.xml")
}

pub fn attach_index(items: &mut [Value], index: &str) -> Result<()> {
    if !kernel_signature::verify(index) {
        return Err("Invalid kernel signature".into());
    }
    let mut lines = index.lines();
    let revision = lines
        .next()
        .and_then(|h| h.strip_prefix("KOTA3|TB371FC|spinel|"))
        .ok_or("Invalid kernel index")?
        .parse::<u32>()?;
    if revision < 2 || lines.next_back().is_none() {
        return Err("Unsupported kernel index".into());
    }
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    for line in lines {
        let r: [&str; 9] = line
            .split('|')
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "Invalid kernel entry")?;
        if !base_token(r[0])
            || !sources.insert(r[4])
            || r[2].parse::<u32>()? == 0
            || !r[4..=6].iter().all(|s| releases::sha_text(s))
            || if r[7] == "-" {
                r[8] != "0"
            } else {
                !releases::sha_text(r[7])
                    || r[8].parse::<u64>()? == 0
                    || !targets.insert((r[0], r[1]))
            }
        {
            return Err("Invalid kernel route".into());
        }
    }
    for item in items.iter_mut().filter(|p| kind(p) == "kernel_edl") {
        item["kernel_index"] = index.into();
        if available(item).next().is_none() {
            return Err("No signed target for this kernel package".into());
        }
        if item["_local_test"] == true {
            let bases = available(item).collect::<Vec<_>>();
            item["title"] = format!(
                "[TEST] {} #{} · {}",
                item["variant"].as_str().unwrap(),
                item["build"],
                bases.join("/")
            )
            .into();
            item["titles"] = Value::Null;
        }
    }
    Ok(())
}

fn rows(p: &Value) -> impl Iterator<Item = [&str; 9]> {
    index_rows(p["kernel_index"].as_str().unwrap_or(""))
}
fn index_rows(index: &str) -> impl Iterator<Item = [&str; 9]> {
    index
        .lines()
        .skip(1)
        .filter_map(|line| line.split('|').collect::<Vec<_>>().try_into().ok())
}

fn matches_target(p: &Value, r: &[&str; 9]) -> bool {
    if p["variant"] != r[1] || r[7] == "-" || r[8] == "0" {
        return false;
    }
    let pins_build = p.get("build").is_some() || p.get("kota_sha256").is_some();
    if !pins_build {
        return p["_local_test"] != true;
    }
    p["kota_sha256"] == r[7]
        && p["build"]
            .as_u64()
            .is_some_and(|build| r[2].parse::<u64>() == Ok(build))
}

pub fn available(p: &Value) -> impl Iterator<Item = &str> {
    rows(p).filter(move |r| matches_target(p, r)).map(|r| r[0])
}

pub fn programs(p: &Value) -> String {
    if kind(p) != "kernel_edl" {
        return rom_programs(p);
    }
    available(p).map(program_name).collect::<Vec<_>>().join(",")
}

// Compare to the fixed TB371FC write layout while allowing the archive to reuse
// a verified image across installation bases.
pub fn verify_images(p: &Value, image: &Path) -> Result<()> {
    let mut checked = HashSet::new();
    let template = include_str!("kernel_program.xml").replace("\r\n", "\n");
    for target in rows(p).filter(|r| matches_target(p, r)) {
        let mut raw = String::new();
        File::open(image.join(program_name(target[0])))?
            .take(16 * 1024 + 1)
            .read_to_string(&mut raw)?;
        let mut names = raw.split("filename=\"").skip(1);
        let mut expected = template.clone();
        for (label, n, digest) in [
            ("boot_a", 100663296, target[5]),
            ("vbmeta_a", 65536, target[6]),
        ] {
            let name = names
                .next()
                .and_then(|s| s.split_once('"'))
                .map(|s| s.0)
                .ok_or("Missing kernel image filename")?;
            let prefix = format!("{label}_");
            if !name
                .strip_prefix(&prefix)
                .and_then(|s| s.strip_suffix(".img"))
                .is_some_and(base_token)
            {
                return Err("Invalid kernel image filename".into());
            }
            expected = expected.replace(&format!("{{{label}}}"), name);
            if checked.insert((name.to_owned(), digest)) {
                let mut f = File::open(image.join(name))?;
                if f.metadata()?.len() != n || hash(&mut f, n)? != digest {
                    return Err("커널 이미지 검증 실패".into());
                }
            }
        }
        if raw != expected {
            return Err("커널 파티션 구성 불일치".into());
        }
    }
    Ok(())
}

// Installed test kernels may not appear in the production index yet.
fn local_base(folder: &Path, digest: &str) -> Result<Option<String>> {
    let mut found = None;
    if !folder.is_dir() {
        return Ok(None);
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Ok(items) = releases::test_catalog(&entry.path()) else {
            continue;
        };
        for p in items {
            for r in rows(&p).filter(|r| r[4] == digest && matches_target(&p, r)) {
                let base = r[0];
                if found.as_deref().is_some_and(|prev| prev != base) {
                    return Err("서명 목록의 설치 기반이 서로 다릅니다.".into());
                }
                found = Some(base.to_owned());
            }
        }
    }
    Ok(found)
}

// Carry only verified source mappings into the worker. Targets always come
// exclusively from the selected package. Never accept an injected internal field.
pub fn bind_sources(p: &mut Value, feed: &[Value]) {
    if kind(p) != "kernel_edl" {
        return;
    }
    let mut indexes = std::collections::BTreeSet::new();
    for other in feed.iter().filter(|v| kind(v) == "kernel_edl") {
        if let Some(index) = other["kernel_index"].as_str() {
            if p["kernel_index"] != index {
                indexes.insert(index.to_owned());
            }
        }
    }
    // Offline recovery also works with previously distributed signed catalogs.
    if let Ok(entries) = fs::read_dir(home().join("profiles")) {
        for entry in entries.flatten().take(128) {
            if entry.path().extension().is_some_and(|v| v == "kmi")
                && entry.file_type().is_ok_and(|v| v.is_file())
                && entry.metadata().is_ok_and(|v| v.len() <= 60000)
            {
                if let Ok(index) = fs::read_to_string(entry.path()) {
                    indexes.insert(index);
                }
            }
        }
    }
    indexes.retain(|i| attach_index(&mut [], i).is_ok());
    p["_sources"] = serde_json::json!(indexes);
}
fn extra_sources(p: &Value) -> impl Iterator<Item = &str> {
    p["_sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn select(p: &Value, digest: &str, recovery: Option<&str>) -> Result<String> {
    let mut bases = rows(p)
        .chain(extra_sources(p).flat_map(index_rows))
        .filter(|r| r[4] == digest)
        .map(|r| r[0]);
    let known = bases.next();
    if bases.any(|b| Some(b) != known) {
        return Err("Conflicting signed installation bases".into());
    }
    let base = match (known, recovery) {
        (Some(a), Some(b)) if a != b => return Err("설치 기반이 기기 정보와 다릅니다. / Installation base mismatch".into()),
        (Some(a), _) => a,
        (None, Some(b)) if base_token(b) => b,
        _ => return Err("미등록 커널입니다. 커널 EDL 확인 창에서 설치 기반을 지정하세요. / Unknown kernel. Specify the installation base in the EDL confirmation.".into()),
    };
    if !rows(p).any(|r| r[0] == base && matches_target(p, &r)) {
        return Err("호환되는 커널을 찾지 못했습니다.".into());
    }
    Ok(program_name(base))
}

// Trusted, fixed read layout. Do not take read commands or paths from a package.
const READ_PAIR: &str = r#"<?xml version="1.0" ?>
<data><read SECTOR_SIZE_IN_BYTES="4096" filename="boot.img" physical_partition_number="4" num_partition_sectors="24576" start_sector="130566" /><read SECTOR_SIZE_IN_BYTES="4096" filename="vbmeta.img" physical_partition_number="4" num_partition_sectors="16" start_sector="155450" /></data>
"#;

fn pair_route(
    p: &Value,
    base: Option<&str>,
    boot: &str,
    vbmeta: &str,
    folder: &Path,
) -> Result<(String, String)> {
    let mut matches = std::collections::BTreeMap::new();
    let mut add = |index: &str| {
        for r in index_rows(index).filter(|r| r[5] == boot && r[6] == vbmeta) {
            matches.insert(r[0].to_owned(), format!("{} #{} · {}", r[1], r[2], r[0]));
        }
    };
    for index in extra_sources(p) {
        add(index);
    }
    add(p["kernel_index"].as_str().ok_or("Missing signed index")?);
    if folder.is_dir() {
        for e in fs::read_dir(folder)? {
            let e = e?;
            if !e.file_type()?.is_dir() {
                continue;
            }
            if let Ok(items) = releases::test_catalog(&e.path()) {
                for item in items {
                    add(item["kernel_index"]
                        .as_str()
                        .ok_or("Missing signed index")?);
                }
            }
        }
    }
    if matches.is_empty() {
        return Err(
            "9008 · 현재 boot_a와 vbmeta_a 조합이 서명 목록과 다릅니다. 기록하지 않았습니다."
                .into(),
        );
    }
    let selected = match base {
        Some(b) => b,
        None if matches.len() == 1 => matches.keys().next().unwrap().as_str(),
        None => return Err("설치 기반을 자동으로 구분할 수 없습니다. 기반을 선택하세요.".into()),
    };
    let installed = matches
        .get(selected)
        .ok_or("기기의 설치 기반이 다릅니다. 기록하지 않았습니다.")?;
    let xml = select(p, "", Some(selected))?;
    Ok((xml.into(), installed.clone()))
}

pub fn read_and_route(
    p: &Value,
    base: Option<&str>,
    tools: &Path,
    port: &str,
    dir: &Path,
    tx: &Tx,
) -> Result<String> {
    use std::io::Write;
    let tmp = tempfile::tempdir()?;
    let work = tmp.path();
    fs::write(work.join("pair.xml"), READ_PAIR)?;
    let path = dir.join(format!(
        "kernel-before-{}.log",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    note(
        tx,
        0.07,
        "9008 · 현재 boot_a 및 vbmeta_a 읽기와 서명 목록 대조 중",
    );
    let mut log = File::create_new(&path)?;
    let status = cmd(tools.join("fh_loader.exe"))
        .current_dir(work)
        .arg(format!("--port={port}"))
        .args([
            "--memoryname=ufs",
            "--noprompt",
            "--zlpawarehost=1",
            "--sendxml=pair.xml",
            "--search_path=.",
        ])
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .status()?;
    let report = fs::read(&path)?;
    let text = String::from_utf8_lossy(&report);
    if !status.success()
        || !text.contains("{All Finished Successfully}")
        || text.contains("{ERROR:")
    {
        return Err(format!("9008 읽기 실패 · 기록하지 않았습니다. {}", path.display()).into());
    }
    let digest = |name: &str, n: u64| -> Result<String> {
        let mut f = File::open(work.join(name))?;
        if f.metadata()?.len() != n {
            return Err("9008 읽기 크기 불일치".into());
        }
        hash(&mut f, n)
    };
    let boot = digest("boot.img", 100663296)?;
    let vb = digest("vbmeta.img", 65536)?;
    writeln!(log, "\nboot_a SHA256={boot}\nvbmeta_a SHA256={vb}")?;
    let (xml, installed) = pair_route(p, base, &boot, &vb, &home().join("packages/Test-Kernels"))?;
    writeln!(log, "source={installed} target={xml}")?;
    note(
        tx,
        0.09,
        format!("설치된 이미지 일치 · {installed} → {xml}"),
    );
    Ok(xml)
}

fn check_boot(mut prop: impl FnMut(&str) -> Result<String>) -> Result<String> {
    for (key, expected) in [
        ("ro.product.vendor.device", "TB371FC"),
        ("ro.product.board", "spinel"),
        ("ro.boot.slot_suffix", "_a"),
        ("ro.boot.verifiedbootstate", "green"),
        ("ro.boot.flash.locked", "1"),
        ("ro.boot.veritymode", "enforcing"),
        ("sys.boot_completed", "1"),
        ("sys.powerctl", ""),
    ] {
        diagnostics::event(&format!("kernel_check={key}"));
        if prop(key)? != expected {
            return Err(format!("커널 설치 조건 불일치 ({key})").into());
        }
    }
    diagnostics::event("kernel_check=vbmeta_digest_format");
    let digest = prop("ro.boot.vbmeta.digest")?.to_ascii_lowercase();
    if !releases::sha_text(&digest) {
        return Err("부팅 정보 또는 커널 버전 불일치".into());
    }
    Ok(digest)
}

pub fn preflight(id: &str, p: &Value, recovery: Option<&str>) -> Result<String> {
    let digest = check_boot(|key| flash_session::adb(&["-s", id, "shell", "getprop", key]))?;
    diagnostics::event("kernel_check=source_base");
    let local = local_base(&home().join("packages/Test-Kernels"), &digest)?;
    if let (Some(known), Some(selected)) = (local.as_deref(), recovery) {
        if known != selected {
            return Err("설치 기반이 기기 정보와 다릅니다. / Installation base mismatch".into());
        }
    }
    select(p, &digest, local.as_deref().or(recovery))
}

#[cfg(test)]
mod tests {
    use super::*;
    const MANIFEST: &str = include_str!("../kernel-edl/tb371fc-flash-v1.json");
    fn packages() -> Vec<Value> {
        releases::parse(&serde_json::from_str(MANIFEST).unwrap()).unwrap()
    }

    #[test]
    fn signed_sources_use_only_their_own_base() {
        let candidates = packages();
        assert_eq!(candidates.len(), 4);
        for from in rows(&candidates[0]) {
            for p in &candidates {
                let xml = format!("rawprogram_kernel_{}.xml", from[0]);
                assert_eq!(select(p, from[4], None).unwrap(), xml);
                for base in available(p) {
                    assert_eq!(select(p, from[4], Some(base)).is_ok(), base == from[0]);
                }
            }
        }
    }

    #[test]
    fn test_kernel_requires_explicit_base_and_signed_target() {
        let digest = "f".repeat(64);
        for mut p in packages() {
            assert!(select(&p, &digest, None).is_err());
            assert!(select(&p, &digest, Some("r10")).is_err());
            for base in available(&p) {
                let choice = Some(base);
                assert_eq!(
                    select(&p, &digest, choice).unwrap(),
                    format!("rawprogram_kernel_{base}.xml")
                );
            }
            p["variant"] = "missing".into();
            assert!(select(&p, &digest, Some("r93")).is_err());
        }
    }

    #[test]
    fn single_base_routes_do_not_cross_profiles() {
        let p = packages().remove(0);
        let row = rows(&p)
            .find(|r| p["variant"] == r[1] && r[7] != "-" && r[0] == "r93")
            .unwrap();
        let mut data = p.clone();
        data["_sources"] = serde_json::json!([p["kernel_index"]]);
        data["_local_test"] = true.into();
        data["build"] = row[2].parse::<u32>().unwrap().into();
        data["kota_sha256"] = row[7].into();
        data["kernel_index"] = format!("header\n{}\n", row.join("|")).into();
        assert_eq!(programs(&data), "rawprogram_kernel_r93.xml");
        for r in rows(&p) {
            assert_eq!(select(&data, r[4], None).is_ok(), r[0] == "r93");
            assert_eq!(select(&data, r[4], Some("r93")).is_ok(), r[0] == "r93");
        }
        assert!(select(&data, &"f".repeat(64), Some("r7")).is_err());
        assert!(select(&data, &"f".repeat(64), Some("r93")).is_ok());
    }

    #[test]
    fn future_sources_trusted_only_after_signature_check() {
        let original = packages().remove(0);
        let mut target = original.clone();
        let line = rows(&original)
            .find(|r| matches_target(&original, r))
            .unwrap();
        let prior = rows(&original)
            .find(|v| v[0] == line[0] && v[4] != line[4])
            .unwrap();
        target["kernel_index"] = format!("stub\n{}\n", line.join("|")).into();
        let mut forged = original.clone();
        forged["kernel_index"] = format!("{}bad", forged["kernel_index"]).into();
        bind_sources(&mut target, &[forged]);
        assert!(extra_sources(&target).all(|s| kernel_signature::verify(s)));
        bind_sources(&mut target, std::slice::from_ref(&original));
        assert_eq!(
            select(&target, prior[4], None).unwrap(),
            program_name(line[0])
        );
        assert_eq!(available(&target).count(), 1);
    }

    #[test]
    fn routes_a_future_installation_base() {
        let mut p = packages().remove(0);
        let mut row = rows(&p).find(|r| matches_target(&p, r)).unwrap();
        row[0] = "future-rom_2027";
        let (from, boot, vbmeta) = (row[4].to_owned(), row[5].to_owned(), row[6].to_owned());
        let build = row[2].parse::<u32>().unwrap();
        let archive = row[7].to_owned();
        p["kernel_index"] = format!("header\n{}\n", row.join("|")).into();
        let xml = "rawprogram_kernel_future-rom_2027.xml";
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(programs(&p), xml);
        assert_eq!(select(&p, &from, None).unwrap(), xml);
        let mut pinned = p.clone();
        pinned["build"] = build.into();
        assert!(available(&pinned).next().is_none());
        pinned["kota_sha256"] = archive.into();
        assert_eq!(programs(&pinned), xml);
        pinned["build"] = u32::MAX.into();
        assert!(available(&pinned).next().is_none());
        assert_eq!(
            pair_route(&p, Some("future-rom_2027"), &boot, &vbmeta, dir.path())
                .unwrap()
                .0,
            xml
        );
        for bad in [
            "../path", "alt/rom", "alt\\rom", "alt,rom", "alt..rom", "ALT",
        ] {
            assert!(!base_token(bad));
        }
    }

    #[test]
    fn edl_routes_only_matching_signed_pairs() {
        let dir = tempfile::tempdir().unwrap();
        let p = packages().remove(0);
        let row = rows(&p).find(|r| r[0] == "r93").unwrap();
        assert_eq!(
            pair_route(&p, None, row[5], row[6], dir.path()).unwrap().0,
            "rawprogram_kernel_r93.xml"
        );
        assert!(pair_route(&p, Some("r7"), row[5], row[6], dir.path()).is_err());
        assert!(pair_route(&p, None, row[5], "wrong", dir.path()).is_err());
        assert!(pair_route(&p, None, "wrong", row[6], dir.path()).is_err());
        assert_eq!(READ_PAIR.matches("<read ").count(), 2);
        assert!(!READ_PAIR.contains("<program"));
    }

    #[test]
    fn test_catalog_is_offline_and_scoped() {
        let temp = tempfile::tempdir().unwrap();
        let mut doc: Value = serde_json::from_str(MANIFEST).unwrap();
        doc["packages"].as_array_mut().unwrap().truncate(1);
        let p = packages().remove(0);
        let row = rows(&p)
            .find(|r| p["variant"] == r[1] && r[7] != "-")
            .unwrap();
        doc["packages"][0]["build"] = row[2].parse::<u32>().unwrap().into();
        doc["packages"][0]["kota_sha256"] = row[7].into();
        let load = |d: &Value| {
            fs::write(
                temp.path().join("tb371fc-flash-v1.json"),
                serde_json::to_vec(d).unwrap(),
            )
            .unwrap();
            releases::test_catalog(temp.path())
        };
        let local = load(&doc).unwrap().remove(0);
        assert_eq!(programs(&local), programs(&p));
        let parent = tempfile::tempdir().unwrap();
        let sub = parent.path().join("test");
        fs::create_dir(&sub).unwrap();
        fs::copy(
            temp.path().join("tb371fc-flash-v1.json"),
            sub.join("tb371fc-flash-v1.json"),
        )
        .unwrap();
        assert_eq!(
            local_base(parent.path(), row[4]).unwrap(),
            Some(row[0].to_owned())
        );
        assert_eq!(local_base(parent.path(), &"f".repeat(64)).unwrap(), None);
        assert!(releases::label(&local, 0).starts_with("[TEST]"));
        for (key, value) in [
            ("build", Value::from(99999)),
            ("kota_sha256", "0".repeat(64).into()),
            ("kind", "oneui_full".into()),
        ] {
            let mut bad = doc.clone();
            bad["packages"][0][key] = value;
            assert!(load(&bad).is_err());
        }
        doc["kernel_index"] = "bad".into();
        assert!(load(&doc).is_err());
    }

    #[test]
    #[ignore = "local test archive, no device"]
    fn offline_test_archive() {
        let dir = PathBuf::from(std::env::var_os("TB371FC_TEST_DIR").unwrap());
        let (tx, _) = mpsc::channel();
        for p in releases::test_catalog(&dir).unwrap() {
            let (_stage, root) = prepare(&p, &dir, &tx, &Default::default()).unwrap();
            let img = root.join("image");
            verify_images(&p, &img).unwrap();
            if std::env::var_os("TB371FC_QA_SIMULATE").is_some() {
                loader_workspace(&p, &root, &tx).unwrap();
                verify_images(&p, &img).unwrap();
            }
            let xml = programs(&p);
            fs::write(img.join(xml.split(',').next().unwrap()), b"changed").unwrap();
            assert!(verify_images(&p, &img).is_err());
        }
    }

    #[test]
    #[ignore = "requires saved before images and signed local recovery catalog, no device"]
    fn saved_recovery_route() {
        let source = PathBuf::from(std::env::var_os("TB371FC_QA_SOURCE").unwrap());
        let folder = PathBuf::from(std::env::var_os("TB371FC_TEST_DIR").unwrap());
        let p = releases::test_catalog(&folder).unwrap().remove(0);
        let boot = hash(&mut File::open(source.join("boot.img")).unwrap(), 100663296).unwrap();
        let vb = hash(&mut File::open(source.join("vbmeta.img")).unwrap(), 65536).unwrap();
        let (xml, name) = pair_route(&p, None, &boot, &vb, folder.parent().unwrap()).unwrap();
        assert_eq!(name, "nonroot #27 · r93");
        assert_eq!(xml, "rawprogram_kernel_r93.xml");
        assert!(pair_route(&p, Some("r7"), &boot, &vb, folder.parent().unwrap()).is_err());
        println!("{name} -> {} {xml}", p["title"]);
    }

    #[test]
    fn github_controls_the_list_but_not_the_image_trust_key() {
        let entries = packages();
        for p in &entries {
            let rom = if p["variant"] == "stock" || p["variant"] == "ksu" {
                "R9.3 "
            } else {
                "R10 "
            };
            for (lang, label) in [
                "커널 패치",
                "Kernel patch",
                "カーネルパッチ",
                "内核补丁",
                "核心修補程式",
                "Bản vá nhân",
                "Патч ядра",
            ]
            .iter()
            .enumerate()
            {
                assert!(releases::label(p, lang).starts_with(&format!("{rom}{label} · ")));
            }
        }
        let mut doc: Value = serde_json::from_str(MANIFEST).unwrap();
        doc["packages"].as_array_mut().unwrap().truncate(1);
        doc["packages"][0]["titles"]["ko"] = "새 커널 이름".into();
        doc["packages"][0]["file"] = "new-name.zip".into();
        let live = releases::parse(&doc).unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(releases::label(&live[0], 0), "새 커널 이름");
        assert_eq!(live[0]["file"], "new-name.zip");
        doc["packages"][0]["variant"] = "unlisted".into();
        assert!(releases::parse(&doc).is_err());
        doc["packages"][0]["variant"] = entries[0]["variant"].clone();
        doc["kernel_index"] = "forged".into();
        assert!(releases::parse(&doc).is_err());
    }

    #[test]
    fn kernel_requires_a_verified_boot_on_slot_a() {
        let entries = packages();
        let props = [
            ("ro.product.vendor.device", "TB371FC"),
            ("ro.product.board", "spinel"),
            ("ro.boot.slot_suffix", "_a"),
            ("ro.boot.verifiedbootstate", "green"),
            ("ro.boot.flash.locked", "1"),
            ("ro.boot.veritymode", "enforcing"),
            ("sys.boot_completed", "1"),
            ("sys.powerctl", ""),
            (
                "ro.boot.vbmeta.digest",
                rows(&entries[0]).next().unwrap()[4],
            ),
        ];
        let run = |bad: &str| {
            check_boot(|key| {
                if key == bad {
                    return Ok("invalid".into());
                }
                Ok(props.iter().find(|(k, _)| *k == key).unwrap().1.to_owned())
            })
        };
        assert!(run("").is_ok());
        for (key, _) in props {
            assert!(run(key).is_err(), "{key}");
        }
    }

    #[test]
    #[ignore = "requires the four EDL release parts, no device"]
    fn prepare_four_kernel_archives() {
        let folder = PathBuf::from(std::env::var_os("TB371FC_KERNEL_PARTS").unwrap());
        let (tx, _) = mpsc::channel();
        for p in packages() {
            let tmp = tempfile::tempdir().unwrap();
            let part = format!("{}.001", p["file"].as_str().unwrap());
            fs::copy(folder.join(&part), tmp.path().join(&part)).unwrap();
            let (_stage, root) = prepare(&p, tmp.path(), &tx, &Default::default()).unwrap();
            verify_images(&p, &root.join("image")).unwrap();
            assert!(prepared::valid(&p, &root));
            let mut changed = p.clone();
            changed["kernel_index"] = "different routing table".into();
            assert!(!prepared::valid(&changed, &root));
            for r in rows(&p).filter(|r| r[1] == p["variant"] && r[7] != "-") {
                let img = root.join("image");
                let xml = fs::read_to_string(img.join(format!("rawprogram_kernel_{}.xml", r[0])))
                    .unwrap();
                let names: Vec<_> = xml
                    .split("filename=\"")
                    .skip(1)
                    .map(|s| s.split('"').next().unwrap())
                    .collect();
                assert_eq!(names.len(), 2);
                for (i, (n, sum)) in [(100663296, r[5]), (65536, r[6])].into_iter().enumerate() {
                    let mut f = File::open(img.join(names[i])).unwrap();
                    assert_eq!(f.metadata().unwrap().len(), n);
                    assert_eq!(hash(&mut f, n).unwrap(), sum);
                }
            }
            fs::write(root.join("image/rawprogram_kernel_r5.xml"), b"<data/>").unwrap();
            assert!(verify_images(&p, &root.join("image")).is_err());
        }
    }
}
