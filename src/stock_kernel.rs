//! Only restore the unchanged TB371FC One UI boot chain. No fallback for unknown devices.
use super::*;

const R7: &str = "rawprogram_stock.xml";
const R93: &str = "rawprogram_stock_r93.xml";
pub const XMLS: &str = "rawprogram_stock.xml,rawprogram_stock_r93.xml";

fn select(model: bool, slot: &str, digest: &str) -> Result<&'static str> {
    if !model || slot != "_a" {
        return Err("Stock kernel restore requires TB371FC on active slot A".into());
    }
    match digest {
        "8cf3b2bb16b5a22acb646e683c640c13919a67d038243e3eebcc493cb229c2dd"
        | "1b48b3f59fafa949925033239244f069c1a981f4e74c15d2a9e4a1541dcd93b1" => Ok(R7),
        "9d62f70ce2059023c8ffa0fa9f369172b065d4e75b8150ff95616d0997b6f9a7"
        | "b5919ccddacaf5761d7ac8d8edffa5e1dcf31a3b04fda1f3268be7696b97540b" => Ok(R93),
        "d20ee366d3dbddf6153fe0b2bb252be38f6f9893e7170da4327cd727f15a0bcd"
        | "7cf8df0beeee35a750a39a6544603c8c9ea5c55a81ef401b5c78d4fb47fe17d6" => {
            Err("The original kernel is already installed".into())
        }
        _ => Err("Unrecognized One UI boot chain. Nothing was written.".into()),
    }
}

pub fn preflight() -> Result<(String, &'static str)> {
    if !ports()?.is_empty() {
        return Err("Start in Android with authorized USB debugging, not 9008/Fastboot".into());
    }
    let id = flash_session::require_adb()?;
    let prop = |key| flash_session::adb(&["-s", &id, "shell", "getprop", key]);
    let model = [
        "ro.product.vendor.device",
        "ro.product.vendor.model",
        "ro.product.device",
    ]
    .into_iter()
    .any(|key| prop(key).is_ok_and(|s| s.eq_ignore_ascii_case("TB371FC")));
    let xml = select(
        model,
        &prop("ro.boot.slot_suffix")?,
        &prop("ro.boot.vbmeta.digest")?.to_ascii_lowercase(),
    )?;
    if flash_session::require_adb()? != id || !ports()?.is_empty() {
        return Err("USB device changed during verification".into());
    }
    Ok((id, xml))
}

#[test]
fn restore_never_crosses_avb_lineages_or_slots() {
    for (digest, expected) in [
        (
            "8cf3b2bb16b5a22acb646e683c640c13919a67d038243e3eebcc493cb229c2dd",
            R7,
        ),
        (
            "1b48b3f59fafa949925033239244f069c1a981f4e74c15d2a9e4a1541dcd93b1",
            R7,
        ),
        (
            "9d62f70ce2059023c8ffa0fa9f369172b065d4e75b8150ff95616d0997b6f9a7",
            R93,
        ),
        (
            "b5919ccddacaf5761d7ac8d8edffa5e1dcf31a3b04fda1f3268be7696b97540b",
            R93,
        ),
    ] {
        assert_eq!(select(true, "_a", digest).unwrap(), expected);
        assert!(select(false, "_a", digest).is_err());
        for other_slot in ["", "_b", "a"] {
            assert!(select(true, other_slot, digest).is_err());
        }
    }
    for digest in [
        "",
        "unknown",
        "d20ee366d3dbddf6153fe0b2bb252be38f6f9893e7170da4327cd727f15a0bcd",
        "7cf8df0beeee35a750a39a6544603c8c9ea5c55a81ef401b5c78d4fb47fe17d6",
        "78d44d2f222a606dc6d3d665d4f9a4b8df35cee4a675691ec2a67eb95e592db6",
    ] {
        assert!(select(true, "_a", digest).is_err());
    }
}

#[test]
fn exact_package_reaches_flasher_from_release_feed() {
    let catalog = catalog();
    let p = catalog.iter().find(|p| kind(p) == "stock_kernel").unwrap();
    let file = p["file"].as_str().unwrap();
    let mut release = serde_json::json!([{
        "draft": false, "prerelease": false, "tag_name": "stock-kernel-restore-v1",
        "assets": [{"name": format!("{file}.001"), "state": "uploaded",
        "size": p["size"], "digest": format!("sha256:{}", p["parts"][0].as_str().unwrap())}]
    }]);
    assert_eq!(
        releases::match_assets(&release, &catalog)
            .get(file)
            .unwrap(),
        "stock-kernel-restore-v1"
    );
    release[0]["assets"][0]["size"] = 123.into();
    assert!(releases::match_assets(&release, &catalog).is_empty());
}
