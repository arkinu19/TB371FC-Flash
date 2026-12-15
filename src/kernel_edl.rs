//! KOTA3 revision 2 repackaged for TB371FC EDL. Only the reviewed ZIPs
//! and the four local XML names are eligible. Never infer a base from ROM labels.
use super::*;

const INDEX: &str = include_str!("../kernel-edl/kernel_manifest.kmi");
const MANIFEST: &str = include_str!("../kernel-edl/tb371fc-flash-v1.json");
pub const XMLS: &str = "rawprogram_kernel_r5.xml,rawprogram_kernel_r43.xml,rawprogram_kernel_r7.xml,rawprogram_kernel_r93.xml";

pub fn approved(p: &Value) -> bool {
    static PINS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let pins = PINS.get_or_init(|| serde_json::from_str(MANIFEST).expect("bundled EDL index"));
    pins["packages"]
        .as_array()
        .is_some_and(|rows| rows.contains(p))
}

fn rows() -> impl Iterator<Item = [&'static str; 9]> {
    // build.py verifies the RSA signature and exact revision before packaging.
    INDEX
        .lines()
        .skip(1)
        .filter_map(|line| line.split('|').collect::<Vec<_>>().try_into().ok())
}

fn select(p: &Value, digest: &str, version: &str) -> Result<&'static str> {
    if !approved(p) {
        return Err("Unknown kernel EDL package".into());
    }
    let from = rows()
        .find(|r| r[4] == digest && r[3] == version)
        .ok_or("Unrecognized One UI boot chain or kernel version")?;
    let to = rows()
        .find(|r| r[0] == from[0] && p["variant"] == r[1] && r[7] != "-" && r[8] != "0")
        .ok_or("No matching kernel for this base")?;
    if to[4] == from[4] {
        return Err("This kernel is already installed".into());
    }
    if from[1] == to[1] && from[2].parse::<u32>()? >= to[2].parse::<u32>()? {
        return Err("Kernel downgrade refused".into());
    }
    match from[0] {
        "r5" => Ok("rawprogram_kernel_r5.xml"),
        "r43" => Ok("rawprogram_kernel_r43.xml"),
        "r7" => Ok("rawprogram_kernel_r7.xml"),
        "r93" => Ok("rawprogram_kernel_r93.xml"),
        _ => Err("Unsupported installation base".into()),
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
            return Err(format!("Kernel EDL preflight failed ({key})").into());
        }
    }
    let digest = prop("ro.boot.vbmeta.digest")?.to_ascii_lowercase();
    if !releases::sha_text(&digest) {
        return Err("Invalid boot digest".into());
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
    fn packages() -> Vec<Value> {
        releases::parse(&serde_json::from_str(MANIFEST).unwrap()).unwrap()
    }

    #[test]
    fn signed_sources_use_only_their_own_base() {
        let candidates = packages();
        assert_eq!(candidates.len(), 4);
        let mut ok = 0;
        let mut installed = 0;
        for from in rows() {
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
    fn changed_kernel_metadata_is_rejected() {
        let entries = packages();
        for p in &entries {
            assert_eq!(
                p["title"].as_str().unwrap().starts_with("R9.3"),
                p["variant"] == "stock" || p["variant"] == "ksu"
            );
        }
        for key in ["variant", "title", "file", "size", "root", "parts"] {
            let mut row = entries[0].clone();
            row[key] = entries[1][key].clone();
            let doc = serde_json::json!({"schema":1, "device":"TB371FC", "packages":[row]});
            assert!(releases::parse(&doc).is_err(), "{key}");
        }
    }

    #[test]
    fn kernel_requires_a_verified_boot_on_slot_a() {
        let props = [
            ("ro.product.vendor.device", "TB371FC"),
            ("ro.product.board", "spinel"),
            ("ro.boot.slot_suffix", "_a"),
            ("ro.boot.verifiedbootstate", "green"),
            ("ro.boot.flash.locked", "1"),
            ("ro.boot.veritymode", "enforcing"),
            ("sys.boot_completed", "1"),
            ("sys.powerctl", ""),
            ("ro.boot.vbmeta.digest", rows().next().unwrap()[4]),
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
            for r in rows().filter(|r| r[1] == p["variant"] && r[7] != "-") {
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
        }
    }
}
