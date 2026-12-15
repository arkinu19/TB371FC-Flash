//! GitHub supplies the visible packages and the signed KOTA3 routing table.
//! The client owns the trust key, device checks and allowed partition layout.
use super::*;
use std::collections::HashSet;

pub const XMLS: &str = "rawprogram_kernel_r5.xml,rawprogram_kernel_r43.xml,rawprogram_kernel_r7.xml,rawprogram_kernel_r93.xml";
const BASES: [&str; 4] = ["r5", "r43", "r7", "r93"];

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
        if !BASES.contains(&r[0])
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
        let family = item["variant"].as_str().ok_or("Missing kernel variant")?;
        if !BASES.iter().all(|b| targets.contains(&(*b, family))) {
            return Err("Missing installation base".into());
        }
        item["kernel_index"] = index.into();
    }
    Ok(())
}

fn rows(p: &Value) -> impl Iterator<Item = [&str; 9]> {
    p["kernel_index"]
        .as_str()
        .unwrap_or("")
        .lines()
        .skip(1)
        .filter_map(|line| line.split('|').collect::<Vec<_>>().try_into().ok())
}

// The ZIP is checked against GitHub before extraction. Independently verify that
// the staged programs write only the signed images to the two expected ranges.
pub fn verify_images(p: &Value, image: &Path) -> Result<()> {
    let mut checked = HashSet::new();
    let mut names = std::collections::HashMap::new();
    for base in BASES {
        let target = rows(p)
            .find(|r| r[0] == base && p["variant"] == r[1] && r[7] != "-")
            .ok_or("호환되는 커널을 찾지 못했습니다.")?;
        let mut expected = include_str!("kernel_program.xml").replace("\r\n", "\n");
        for (label, n, digest) in [
            ("boot_a", 100663296, target[5]),
            ("vbmeta_a", 65536, target[6]),
        ] {
            let filename = names
                .entry((label, digest))
                .or_insert_with(|| format!("{label}_{base}.img"));
            expected = expected.replace(&format!("{{{label}}}"), filename);
            if checked.insert((label, digest)) {
                let mut f = File::open(image.join(filename))?;
                if f.metadata()?.len() != n || hash(&mut f, n)? != digest {
                    return Err("커널 이미지 검증 실패".into());
                }
            }
        }
        if fs::read(image.join(format!("rawprogram_kernel_{base}.xml")))? != expected.as_bytes() {
            return Err("커널 파티션 구성 불일치".into());
        }
    }
    Ok(())
}

fn select(p: &Value, digest: &str, version: &str) -> Result<&'static str> {
    let from = rows(p)
        .find(|r| r[4] == digest && r[3] == version)
        .ok_or("부팅 정보 또는 커널 버전 불일치")?;
    let to = rows(p)
        .find(|r| r[0] == from[0] && p["variant"] == r[1] && r[7] != "-" && r[8] != "0")
        .ok_or("호환되는 커널을 찾지 못했습니다.")?;
    if to[4] == from[4] {
        return Err("이미 설치된 커널입니다.".into());
    }
    if from[1] == to[1] && from[2].parse::<u32>()? >= to[2].parse::<u32>()? {
        return Err("커널 다운그레이드를 지원하지 않습니다.".into());
    }
    match from[0] {
        "r5" => Ok("rawprogram_kernel_r5.xml"),
        "r43" => Ok("rawprogram_kernel_r43.xml"),
        "r7" => Ok("rawprogram_kernel_r7.xml"),
        "r93" => Ok("rawprogram_kernel_r93.xml"),
        _ => Err("호환되는 커널을 찾지 못했습니다.".into()),
    }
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
        if prop(key)? != expected {
            return Err(format!("커널 설치 조건 불일치 ({key})").into());
        }
    }
    let digest = prop("ro.boot.vbmeta.digest")?.to_ascii_lowercase();
    if !releases::sha_text(&digest) {
        return Err("부팅 정보 또는 커널 버전 불일치".into());
    }
    Ok(digest)
}

pub fn preflight(id: &str, p: &Value) -> Result<&'static str> {
    let digest = check_boot(|key| flash_session::adb(&["-s", id, "shell", "getprop", key]))?;
    let version = flash_session::adb(&["-s", id, "shell", "uname", "-v"])?;
    select(p, &digest, &version)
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
        let mut ok = 0;
        let mut installed = 0;
        for from in rows(&candidates[0]) {
            for p in &candidates {
                let result = select(p, from[4], from[3]);
                if from[1] == p["variant"] && from[7] != "-" {
                    assert!(result.is_err());
                    installed += 1;
                } else {
                    let name = result.unwrap();
                    assert_eq!(name, format!("rawprogram_kernel_{}.xml", from[0]));
                    assert!(XMLS.split(',').any(|xml| xml == name));
                    ok += 1;
                }
                assert!(select(p, from[4], "wrong version").is_err());
                assert!(select(p, "unknown", from[3]).is_err());
            }
        }
        assert_eq!((ok, installed), (100, 16));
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
