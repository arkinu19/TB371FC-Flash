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

// Historical family bindings match KernelBundle.legacy.
fn legacy(base: &str) -> Option<&'static str> {
    match base {
        "r5" => Some("a1447bae6ef0c4d32f5c9188183c8aab346d2c358d5d425e231a6fcd22c5f9be"),
        "r43" | "r7" => Some("a82e39dcd7f865e8ba1aba762cc794cdf46c0f10b3ed17b935941654523af219"),
        "r10" | "r93" => Some("9dea1abbf5b243fefe5bacc2dbb2f6f27037a6c5156cccd4eeda0e06b368538e"),
        _ => None,
    }
}
fn positive(s: &str, max: u32) -> bool {
    !s.starts_with('0')
        && s.bytes().all(|c| c.is_ascii_digit())
        && s.parse::<u32>().is_ok_and(|n| n <= max)
}
fn installable(r: &[&str]) -> bool {
    // A plain KOTA feed has no recovery declaration or approved child chains.
    matches!(r.len(), 9 | 12 | 13)
        && r[7] != "-"
        && (r.len() == 9 || (matches!(r[9], "recommended" | "normal") && r[10] == "0"))
}

/// Only an explicit EDL release can opt in to recovery on an OTA overlay.
/// Boot metadata identifies the underlying ROM, not the overlay in userdata.
pub fn recovery_rom(p: &Value) -> Option<&str> {
    (kind(p) == "kernel_edl").then(|| p["edl_recovery"]["rom"].as_str()).flatten()
}

pub(super) fn permitted(p: &Value, r: &[&str]) -> bool {
    let Some(rec) = p.get("edl_recovery") else { return installable(r) };
    r.len() == 13 && r[7] != "-" && matches!(r[9], "recommended" | "normal")
        && positive(r[10], 999999999)
        && rec["min_rom"].as_u64() == r[10].parse::<u64>().ok()
        && rec["chains"].get(r[0]).is_some()
        && p["variant"] == r[1] && p["build"].as_u64() == r[2].parse::<u64>().ok()
        && p["kota_sha256"] == r[7]
}

fn validate_recovery(p: &Value, index: &str) -> Result<()> {
    let Some(rec) = p.get("edl_recovery") else { return Ok(()) };
    let rom = recovery_rom(p).ok_or("Missing recovery ROM")?;
    let chains = rec["chains"].as_object().ok_or("Missing recovery chains")?;
    if p["_kota"] == true || p["_local_test"] == true || chains.is_empty() || chains.len() > 32
        || rom.len() > 20 || !rom.strip_prefix('R').is_some_and(|s| {
            s.split('.').all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        })
    {
        return Err("Invalid recovery scope".into());
    }
    let rows: Vec<Vec<_>> = index.lines().rev().skip(1)
        .map(|line| line.split('|').collect()).collect();
    for (base, digest) in chains {
        let mut candidates = rows.iter().filter(|r| permitted(p, r) && r[0] == base);
        let target = candidates.next().ok_or("Unsigned recovery destination")?;
        // The alias binds the exact same signed image pair to another system
        // image. An arbitrary hash supplied by a release is never sufficient.
        if candidates.next().is_some() || !rows.iter().any(|r| {
            r.len() == 13 && r[7] == "-" && digest == r[4]
                && r[..4] == target[..4] && r[5..7] == target[5..7] && r[9..] == target[9..]
        }) {
            return Err("Missing signed recovery chain".into());
        }
    }
    Ok(())
}
fn validate_index(index: &str) -> Result<()> {
    use std::collections::HashMap;
    if !kernel_signature::verify(index) {
        return Err("Invalid kernel signature".into());
    }
    let mut lines = index.lines();
    let revision = lines
        .next()
        .and_then(|h| h.strip_prefix("KOTA3|TB371FC|spinel|"))
        .ok_or("Invalid kernel index")?;
    if !positive(revision, 999999999) || revision == "1" || lines.next_back().is_none() {
        return Err("Unsupported kernel index".into());
    }
    let mut width = None;
    let mut families = HashMap::new();
    let mut policies = HashMap::new();
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    let mut archives = HashMap::new();
    let mut legacy_files = HashMap::new();
    for line in lines {
        let r: Vec<_> = line.split('|').collect();
        if !matches!(r.len(), 9 | 12 | 13) || *width.get_or_insert(r.len()) != r.len() {
            return Err("Kernel catalog column mismatch".into());
        }
        let pinned = legacy(r[0]);
        let family = r
            .get(12)
            .copied()
            .or(pinned)
            .ok_or("Missing kernel family")?;
        let policy = if r.len() == 9 {
            ("normal", "0", "auto")
        } else {
            (r[9], r[10], r[11])
        };
        if !r[0]
            .strip_prefix('r')
            .is_some_and(|v| positive(v, 99999999))
            || !matches!(r[1], "nonroot" | "ksunext" | "ksu" | "stock")
            || !positive(r[2], 999999)
            || !(20..=120).contains(&r[3].len())
            || !r[3].starts_with(&format!("#{} SMP PREEMPT ", r[2]))
            || !r[3]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"# +:.-".contains(&c))
            || !r[4..=6].iter().all(|s| releases::sha_text(s))
            || !sources.insert(r[4])
            || !releases::sha_text(family)
            || family.bytes().all(|c| c == b'0')
            || pinned.is_some_and(|p| p != family)
            || families
                .insert(r[0], family)
                .is_some_and(|prev| prev != family)
            || !matches!(policy.0, "recommended" | "normal" | "test" | "revoked")
            || (policy.1 != "0" && !positive(policy.1, 999999999))
            || !matches!(policy.2, "auto" | "yes" | "no")
            || policies
                .insert((r[5], r[6]), (family, policy))
                .is_some_and(|old| old != (family, policy))
        {
            return Err("Invalid kernel policy or image identity".into());
        }
        if r[7] == "-" {
            if r[8] != "0" {
                return Err("Invalid kernel source".into());
            }
            continue;
        }
        let build = if r.len() == 13 { r[2] } else { "" };
        let id = (r[1], r[2], r[8]);
        if !releases::sha_text(r[7])
            || !positive(r[8], 450000000)
            || !targets.insert((r[0], r[1], build))
            || archives.insert(r[7], id).is_some_and(|old| old != id)
            || (r.len() != 13
                && legacy_files
                    .insert((r[0] == "r10", r[1]), (r[7], id))
                    .is_some_and(|old| old != (r[7], id)))
        {
            return Err("Invalid kernel archive binding".into());
        }
    }
    if targets.is_empty() {
        return Err("No signed kernel archives".into());
    }
    Ok(())
}

pub fn attach_index(items: &mut [Value], index: &str) -> Result<()> {
    validate_index(index)?;
    for item in items.iter_mut().filter(|p| kind(p) == "kernel_edl") {
        item["kernel_index"] = index.into();
        validate_recovery(item, index)?;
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

// The UI uses attached rows. Before I/O, verify_images authenticates again.
pub(super) fn index_rows(index: &str) -> impl Iterator<Item = [&str; 9]> {
    let valid = validate_index(index).is_ok();
    allowed_rows(index).filter(move |_| valid)
}
fn allowed_rows(index: &str) -> impl Iterator<Item = [&str; 9]> {
    index.lines().skip(1).filter_map(|line| {
        let row: Vec<_> = line.split('|').collect();
        if !installable(&row) {
            return None;
        }
        row[..9].try_into().ok()
    })
}
fn rows(p: &Value) -> impl Iterator<Item = [&str; 9]> {
    let index = p["kernel_index"].as_str().unwrap_or("");
    let pinned = p.get("build").is_some() && p.get("kota_sha256").is_some();
    // Historic unpinned ZIPs cannot distinguish multiple builds in a family catalog.
    let scoped = pinned
        || !index
            .lines()
            .nth(1)
            .is_some_and(|l| l.split('|').count() == 13);
    index.lines().skip(1).filter_map(move |line| {
        let row: Vec<_> = line.split('|').collect();
        (scoped && permitted(p, &row)).then(|| row[..9].try_into().unwrap())
    })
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

pub fn same_payload(p: &Value, other: &Value) -> bool {
    if p["variant"] != other["variant"] || display_build(p) != display_build(other) {
        return false;
    }
    let mut targets = rows(p).filter(|r| matches_target(p, r)).peekable();
    targets.peek().is_some()
        && targets.all(|r| {
            rows(other).any(|o| matches_target(other, &o) && o[0] == r[0] && o[5..=6] == r[5..=6])
        })
}

pub fn display_build(p: &Value) -> Option<u64> {
    if let Some(n) = p["build"].as_u64() {
        return Some(n);
    }
    let mut targets = rows(p).filter(|r| matches_target(p, r));
    let build = targets.next()?[2];
    targets
        .all(|r| r[2] == build)
        .then(|| build.parse().ok())
        .flatten()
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

// The caller has verified the complete .kota file against parts[0]. Bind that
// digest and length to the signed catalog before using any archive entry.
pub fn extract_kota(p: &Value, z: &mut zip::ZipArchive<File>, image: &Path) -> Result<()> {
    use std::{collections::BTreeMap, io::Write};
    let index = p["kernel_index"].as_str().ok_or("Missing KOTA catalog")?;
    attach_index(&mut [], index)?;
    let digest = p["kota_sha256"].as_str().ok_or("Missing KOTA digest")?;
    let size = p["size"].as_u64().ok_or("Missing KOTA size")?;
    if kind(p) != "kernel_edl"
        || !releases::sha_text(digest)
        || !p["parts"]
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0] == digest)
    {
        return Err("Invalid KOTA archive metadata".into());
    }
    let mut assets = BTreeMap::new();
    let mut programs = Vec::new();
    let template = include_str!("kernel_program.xml").replace("\r\n", "\n");
    for row in rows(p).filter(|r| matches_target(p, r)) {
        if row[8].parse::<u64>()? != size {
            return Err("KOTA signed size mismatch".into());
        }
        let mut xml = template.clone();
        for (label, bytes, sha) in [
            ("boot_a", 100663296_u64, row[5]),
            ("vbmeta_a", 65536, row[6]),
        ] {
            let (name, expected) = assets
                .entry(sha)
                .or_insert_with(|| (format!("{label}_{}.img", row[0]), bytes));
            if *expected != bytes {
                return Err("Conflicting KOTA image sizes".into());
            }
            xml = xml.replace(&format!("{{{label}}}"), name);
        }
        programs.push((program_name(row[0]), xml));
    }
    if programs.is_empty() || assets.len() != z.len() {
        return Err("Unexpected KOTA image set".into());
    }
    fs::create_dir_all(image)?;
    for i in 0..z.len() {
        let mut src = z.by_index(i)?;
        let key = src
            .name()
            .strip_prefix("assets/")
            .and_then(|s| s.strip_suffix(".img"))
            .ok_or("Invalid KOTA path")?;
        let (sha, (name, bytes)) = assets
            .remove_entry(key)
            .ok_or("Unexpected or duplicate KOTA asset")?;
        if src.size() != bytes || src.is_symlink() || src.name_raw() != src.name().as_bytes() {
            return Err("Invalid KOTA image entry".into());
        }
        let path = image.join(name);
        let mut dest = File::create_new(&path)?;
        if io::copy(&mut (&mut src).take(bytes + 1), &mut dest)? != bytes {
            return Err("Invalid KOTA image length".into());
        }
        drop(dest);
        if hash(&mut File::open(path)?, bytes)? != sha {
            return Err("KOTA image hash mismatch".into());
        }
    }
    for (name, xml) in programs {
        File::create_new(image.join(name))?.write_all(xml.as_bytes())?;
    }
    Ok(())
}

// Compare to the fixed TB371FC write layout while allowing the archive to reuse
// a verified image across installation bases.
pub fn verify_images(p: &Value, image: &Path) -> Result<()> {
    validate_index(p["kernel_index"].as_str().ok_or("Missing KOTA catalog")?)?;
    validate_recovery(p, p["kernel_index"].as_str().unwrap())?;
    if available(p).next().is_none() {
        return Err("No eligible signed kernel target".into());
    }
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
    if recovery_rom(p).is_some() {
        if choice.is_some() { return Err("Recovery requires automatic base detection".into()); }
        // No XML is eligible for transfer until both live AVB reads succeed.
        return Ok(String::new());
    }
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

pub const UNMET: &str = "커널 설치 조건 불일치";
const OTHER_MODEL: &str = "연결한 태블릿이 TB371FC가 아니에요.";
const OTHER_SLOT: &str = "태블릿이 A 슬롯으로 켜져 있어야 해요.";
const NOT_READY: &str = "태블릿이 켜지거나 꺼지는 중이에요. 다 켜진 뒤에 다시 해 주세요.";
pub const AVB_OFF: &str = "부트로더 잠금이 풀려 있고 시스템 검증(AVB)도 꺼져 있어요. 커널을 설치하면 검증이 다시 작동해 태블릿이 부팅되지 않을 수 있어서 멈췄어요.";
const LOCK_UNCLEAR: &str = "부트로더 잠금 상태를 확인할 수 없어서 멈췄어요. 잠금 정보를 바꾸는 루트 모듈이 있다면 끄고 다시 해 주세요.";

fn unmet(why: &str) -> Result<()> {
    Err(format!("{UNMET} · {why}").into())
}

/// Only these words may reach the log.
fn boot_word(value: &str) -> &str {
    match value {
        "" => "empty",
        "0" | "1" | "green" | "yellow" | "orange" | "red" | "enforcing" | "eio" | "logging"
        | "disabled" | "locked" | "unlocked" => value,
        _ => "other",
    }
}

fn check_boot(mut prop: impl FnMut(&str) -> Result<String>) -> Result<()> {
    let mut read = |key: &str| {
        diagnostics::event(&format!("kernel_check={key}"));
        prop(key)
    };
    for (key, expected, why) in [
        ("ro.product.vendor.device", "TB371FC", OTHER_MODEL),
        ("ro.product.board", "spinel", OTHER_MODEL),
        ("ro.boot.slot_suffix", "_a", OTHER_SLOT),
        ("sys.boot_completed", "1", NOT_READY),
        ("sys.powerctl", "", NOT_READY),
    ] {
        if read(key)? != expected {
            return unmet(why);
        }
    }
    let locked = read("ro.boot.flash.locked")?;
    if locked == "1" {
        return Ok(());
    }
    // An unlocked tablet must meet the same conditions as in the updater of the
    // ROM (BootPolicy.java). The new vbmeta_a switches verification on again,
    // so a system changed with verification off could no longer start.
    let color = read("ro.boot.verifiedbootstate")?;
    let device = read("ro.boot.vbmeta.device_state")?;
    let verity = read("ro.boot.veritymode")?;
    diagnostics::event(&format!(
        "boot_state locked={} color={} device={} verity={}",
        boot_word(&locked),
        boot_word(&color),
        boot_word(&device),
        boot_word(&verity)
    ));
    match (locked.as_str(), color.as_str(), device.as_str(), verity.as_str()) {
        ("0", "orange", "unlocked", "enforcing") => Ok(()),
        // Without verification the bootloader reports no device state at all.
        ("0", "orange", "unlocked" | "", _) => unmet(AVB_OFF),
        _ => unmet(LOCK_UNCLEAR),
    }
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
    fn kota_rejects_wrong_digest_size_and_missing_assets() {
        let mut p = packages().remove(0);
        let row = rows(&p).find(|r| matches_target(&p, r)).unwrap();
        let build = row[2].parse::<u64>().unwrap();
        let size = row[8].parse::<u64>().unwrap();
        let digest = row[7].to_owned();
        p["build"] = build.into();
        p["size"] = size.into();
        p["kota_sha256"] = digest.clone().into();
        let tmp = tempfile::tempdir().unwrap();
        let writer = zip::ZipWriter::new(File::create(tmp.path().join("test.kota")).unwrap());
        writer.finish().unwrap();
        let mut archive =
            zip::ZipArchive::new(File::open(tmp.path().join("test.kota")).unwrap()).unwrap();
        let image = tmp.path().join("image");
        assert!(extract_kota(&p, &mut archive, &image).is_err());
        p["parts"] = serde_json::json!([digest]);
        p["size"] = (size + 1).into();
        assert!(extract_kota(&p, &mut archive, &image).is_err());
        p["size"] = size.into();
        assert!(extract_kota(&p, &mut archive, &image).is_err());
        assert!(!image.exists());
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
                loader_workspace(&p, &root, &tx, &Default::default()).unwrap();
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

    const DEVICE: [(&str, &str, &str); 5] = [
        ("ro.product.vendor.device", "TB371FC", OTHER_MODEL),
        ("ro.product.board", "spinel", OTHER_MODEL),
        ("ro.boot.slot_suffix", "_a", OTHER_SLOT),
        ("sys.boot_completed", "1", NOT_READY),
        ("sys.powerctl", "", NOT_READY),
    ];
    /// `lock` holds flash.locked, verifiedbootstate, vbmeta.device_state and veritymode.
    /// The property `bad` answers with another value.
    fn boot(lock: [&str; 4], bad: &str) -> std::result::Result<(), String> {
        check_boot(|key| {
            let value = match key {
                _ if key == bad => "invalid",
                "ro.boot.flash.locked" => lock[0],
                "ro.boot.verifiedbootstate" => lock[1],
                "ro.boot.vbmeta.device_state" => lock[2],
                "ro.boot.veritymode" => lock[3],
                _ => DEVICE.iter().find(|r| r.0 == key).unwrap().1,
            };
            Ok(value.to_owned())
        })
        .map_err(|e| e.to_string())
    }
    const LOCKED: [&str; 4] = ["1", "green", "locked", "enforcing"];
    const UNLOCKED: [&str; 4] = ["0", "orange", "unlocked", "enforcing"];

    #[test]
    fn adb_checks_device_state_without_inspecting_the_installed_kernel() {
        for lock in [LOCKED, UNLOCKED] {
            assert_eq!(boot(lock, ""), Ok(()));
            for (key, _, why) in DEVICE {
                assert_eq!(boot(lock, key), Err(format!("{UNMET} · {why}")), "{key}");
            }
            assert!(boot(lock, "ro.boot.flash.locked").is_err());
        }
    }

    #[test]
    fn an_unlocked_tablet_needs_verification_and_matching_details() {
        let words = [
            ["1", "0", "", "2"],
            ["green", "orange", "", "yellow"],
            ["locked", "unlocked", "", "other"],
            ["enforcing", "disabled", "", "eio"],
        ];
        for n in 0..256 {
            let lock: [&str; 4] = std::array::from_fn(|i| words[i][n >> (2 * i) & 3]);
            let wanted = if lock[0] == "1" || lock == UNLOCKED {
                Ok(())
            } else if lock[..2] == UNLOCKED[..2] && matches!(lock[2], "unlocked" | "") {
                Err(format!("{UNMET} · {AVB_OFF}"))
            } else {
                Err(format!("{UNMET} · {LOCK_UNCLEAR}"))
            };
            assert_eq!(boot(lock, ""), wanted, "{lock:?}");
        }
        // A tablet that does not answer is not taken for an unlocked one.
        assert!(check_boot(|_| Err("ADB".into())).is_err());
    }

    #[test]
    fn every_refusal_is_explained_in_every_language() {
        let table = Languages::parse(include_str!("languages.txt")).unwrap();
        for why in [OTHER_MODEL, OTHER_SLOT, NOT_READY, AVB_OFF, LOCK_UNCLEAR] {
            let text = unmet(why).unwrap_err().to_string();
            for lang in 1..7 {
                let shown = table.translate(lang, &text);
                assert!(!shown.chars().any(|c| ('가'..='힣').contains(&c)), "{shown}");
            }
        }
        assert_eq!(["0", "", "secret"].map(boot_word), ["0", "empty", "other"]);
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

#[cfg(test)]
mod family_tests {
    use super::*;
    #[test]
    fn signed_legacy_routes_and_policy_filters() {
        let signed = include_str!("../profiles/kernel-ota-4.kmi");
        assert_eq!(index_rows(signed).count(), 20);
        assert_eq!(
            index_rows(&signed.replacen("spinel", "spineL", 1)).count(),
            0
        );
        let mut row = vec![
            "r93", "nonroot", "49", "version", "d", "b", "v", "archive", "100", "normal", "0",
            "auto", "family",
        ];
        assert!(installable(&row));
        for state in ["revoked", "test", "unrecognized"] {
            row[9] = state;
            assert!(!installable(&row));
        }
        row[9] = "recommended";
        assert!(installable(&row));
        row[10] = "32";
        assert!(!installable(&row));
        row[10] = "0";
        row[7] = "-";
        assert!(!installable(&row));
    }

    #[test]
    #[ignore = "offline release archives and KMI fixtures from the R12 workspace"]
    fn offline_v4_48_49() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let archives = work.join("kernel-v4/release-v4-48-49/published");
        for folder in [archives.clone(), work.join("r12-edl078/catalog")] {
            let kmi = if folder == archives {
                "kernel_manifest_r10_v2.kmi"
            } else {
                "kernel_families_r10_v1.kmi"
            };
            let index = fs::read_to_string(folder.join(kmi)).unwrap();
            validate_index(&index).unwrap();
            assert_eq!(index_rows(&index).count(), 30);
            assert_eq!(
                index_rows(&index.replacen("|normal|", "|revoked|", 1)).count(),
                0
            );
            for (variant, build) in [("ksunext", 48_u64), ("nonroot", 49)] {
                let path = archives.join(format!("TB371FC-{variant}.kota"));
                let size = path.metadata().unwrap().len();
                let sha = hash(&mut File::open(&path).unwrap(), size).unwrap();
                let mut p = serde_json::json!({"kind":"kernel_edl","_kota":true,"variant":variant,"build":build,"size":size,"parts":[sha],"kota_sha256":sha});
                attach_index(std::slice::from_mut(&mut p), &index).unwrap();
                assert_eq!(available(&p).count(), 5);
                assert!(select_program(&p, None).is_err());
                assert!(select_program(&p, Some("r10")).is_err());
                let mut wrong = p.clone();
                wrong["build"] = if build == 48 { 26.into() } else { 27.into() };
                assert!(available(&wrong).next().is_none());
                let tmp = tempfile::tempdir().unwrap();
                let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
                extract_kota(&p, &mut zip, tmp.path()).unwrap();
                verify_images(&p, tmp.path()).unwrap();
                for base in ["r5", "r43", "r7", "r93", "r113"] {
                    let xml = select_program(&p, Some(base)).unwrap();
                    assert_eq!(xml, program_name(base));
                    assert!(tmp.path().join(xml).is_file());
                }
                fs::write(tmp.path().join(program_name("r93")), b"<data/>").unwrap();
                assert!(verify_images(&p, tmp.path()).is_err());
            }
        }
    }
}
