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

// Route exclusively by the signed destination package. The installed boot
// images and previous test packages are not inputs to this decision.
pub fn select_program(p: &Value, choice: Option<&str>) -> Result<String> {
    let mut bases = available(p);
    let first = bases.next().ok_or("No signed kernel target")?;
    let base = match choice {
        Some(base) if base_token(base) && available(p).any(|b| b == base) => base,
        Some(_) => return Err("Invalid destination kernel base".into()),
        None if bases.next().is_none() => first,
        None => return Err("설치 기반을 선택하세요. / Select the installation base.".into()),
    };
    if !base_token(base) {
        return Err("Invalid destination kernel base".into());
    }
    Ok(program_name(base))
}

fn check_boot(mut prop: impl FnMut(&str) -> Result<String>) -> Result<()> {
    for (key, expected) in [
        ("ro.product.vendor.device", "TB371FC"),
        ("ro.product.board", "spinel"),
        ("ro.boot.slot_suffix", "_a"),
        ("ro.boot.flash.locked", "1"),
        ("sys.boot_completed", "1"),
        ("sys.powerctl", ""),
    ] {
        diagnostics::event(&format!("kernel_check={key}"));
        if prop(key)? != expected {
            return Err(format!("커널 설치 조건 불일치 ({key})").into());
        }
    }
    Ok(())
}

pub fn preflight(id: &str) -> Result<()> {
    check_boot(|key| flash_session::adb(&["-s", id, "shell", "getprop", key]))
}

#[cfg(test)]
mod tests {
    use super::*;
    const MANIFEST: &str = include_str!("../kernel-edl/tb371fc-flash-v1.json");
    fn packages() -> Vec<Value> {
        releases::parse(&serde_json::from_str(MANIFEST).unwrap()).unwrap()
    }

    #[test]
    fn restore_ksu_17_without_any_installed_image_or_recovery_catalog() {
        let p = packages()
            .into_iter()
            .find(|p| p["variant"] == "ksunext" && p["size"] == 42363123)
            .unwrap();
        assert!(flash_session::destination(&p, None).is_err());
        for base in ["r43", "r5", "r7", "r93"] {
            assert_eq!(
                flash_session::destination(&p, Some(base)).unwrap(),
                program_name(base)
            );
        }
    }

    #[test]
    fn official_kernels_need_only_a_supported_destination() {
        let candidates = packages();
        assert_eq!(candidates.len(), 4);
        for p in &candidates {
            assert!(available(p).count() > 1);
            assert!(select_program(p, None).is_err());
            for base in available(p) {
                assert_eq!(select_program(p, Some(base)).unwrap(), program_name(base));
            }
            for bad in ["", "../r93", "r93.xml", "unknown", "r5,r7"] {
                assert!(select_program(p, Some(bad)).is_err());
            }
            let mut bad = p.clone();
            bad["variant"] = "missing".into();
            assert!(select_program(&bad, None).is_err());
            assert!(select_program(&bad, Some("r93")).is_err());
        }
    }

    #[test]
    fn only_one_destination_is_automatic() {
        let p = packages().remove(0);
        let row = rows(&p).find(|r| matches_target(&p, r)).unwrap();
        for local in [true, false] {
            let mut data = p.clone();
            data["_local_test"] = local.into();
            data["build"] = row[2].parse::<u32>().unwrap().into();
            data["kota_sha256"] = row[7].into();
            data["kernel_index"] = format!("header\n{}\n", row.join("|")).into();
            assert_eq!(select_program(&data, None).unwrap(), program_name(row[0]));
            assert_eq!(
                select_program(&data, Some(row[0])).unwrap(),
                program_name(row[0])
            );
            assert!(select_program(&data, Some("other")).is_err());
            data["build"] = 0.into();
            assert!(select_program(&data, None).is_err());
        }
    }

    #[test]
    fn routes_a_future_installation_base() {
        let mut p = packages().remove(0);
        let mut row = rows(&p).find(|r| matches_target(&p, r)).unwrap();
        row[0] = "future-rom_2027";
        let build = row[2].parse::<u32>().unwrap();
        let archive = row[7].to_owned();
        p["kernel_index"] = format!("header\n{}\n", row.join("|")).into();
        let xml = "rawprogram_kernel_future-rom_2027.xml";
        assert_eq!(programs(&p), xml);
        assert_eq!(select_program(&p, None).unwrap(), xml);
        let mut pinned = p.clone();
        pinned["build"] = build.into();
        assert!(available(&pinned).next().is_none());
        pinned["kota_sha256"] = archive.into();
        assert_eq!(programs(&pinned), xml);
        pinned["build"] = u32::MAX.into();
        assert!(available(&pinned).next().is_none());
        assert_eq!(select_program(&p, Some("future-rom_2027")).unwrap(), xml);
        for bad in [
            "../path", "alt/rom", "alt\\rom", "alt,rom", "alt..rom", "ALT",
        ] {
            assert!(!base_token(bad));
        }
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
            let official = packages();
            for base in available(&p) {
                for dest in &official {
                    assert_eq!(
                        flash_session::destination(dest, Some(base)).unwrap(),
                        program_name(base)
                    );
                }
            }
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
    fn adb_checks_device_state_without_inspecting_the_installed_kernel() {
        let props = [
            ("ro.product.vendor.device", "TB371FC"),
            ("ro.product.board", "spinel"),
            ("ro.boot.slot_suffix", "_a"),
            ("ro.boot.flash.locked", "1"),
            ("sys.boot_completed", "1"),
            ("sys.powerctl", ""),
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
                let dest = select_program(&p, Some(r[0])).unwrap();
                let xml = fs::read_to_string(img.join(dest)).unwrap();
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
