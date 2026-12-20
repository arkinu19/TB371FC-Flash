//! Only restore the unchanged TB371FC One UI boot chain. No fallback for unknown devices.
use super::*;

fn catalog() -> &'static Value {
    static CATALOG: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| profile::compatibility("legacy-stock-restore.json"))
}
pub(super) fn available(p: &Value) -> bool {
    valid_routes(config(p))
}

fn config(p: &Value) -> &Value {
    p.get("stock_routes").unwrap_or_else(|| catalog())
}

pub fn valid_routes(config: &Value) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    let mut accept = |v: &Value| {
        v.as_str()
            .is_some_and(|s| releases::sha_text(s) && seen.insert(s.to_owned()))
    };
    config["installed"]
        .as_array()
        .is_some_and(|v| !v.is_empty() && v.iter().all(&mut accept))
        && config["routes"].as_array().is_some_and(|routes| {
            (1..=128).contains(&routes.len())
                && routes.iter().all(|route| {
                    route["program"].as_str().is_some_and(|s| {
                        s.starts_with("rawprogram_stock")
                            && profile::raw_name(s)
                            && names.insert(s.to_ascii_lowercase())
                    }) && route["sources"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty() && v.iter().all(&mut accept))
                })
        })
}

pub fn programs(p: &Value) -> String {
    config(p)["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|route| route["program"].as_str())
        .collect::<Vec<_>>()
        .join(",")
}

fn select<'a>(p: &'a Value, model: bool, slot: &str, digest: &str) -> Result<&'a str> {
    if !available(p) {
        return Err("Missing or invalid stock restore profile".into());
    }
    if !model || slot != "_a" {
        return Err("Stock kernel restore requires TB371FC on active slot A".into());
    }
    if config(p)["installed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d == digest)
    {
        return Err("The original kernel is already installed".into());
    }
    config(p)["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|route| {
            route["sources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d == digest)
        })
        .and_then(|route| route["program"].as_str())
        .ok_or_else(|| "Unrecognized One UI boot chain. Nothing was written.".into())
}

pub fn preflight(p: &Value) -> Result<(String, String)> {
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
        p,
        model,
        &prop("ro.boot.slot_suffix")?,
        &prop("ro.boot.vbmeta.digest")?.to_ascii_lowercase(),
    )?;
    if flash_session::require_adb()? != id || !ports()?.is_empty() {
        return Err("USB device changed during verification".into());
    }
    Ok((id, xml.to_owned()))
}

#[test]
fn restore_never_crosses_avb_lineages_or_slots() {
    for (digest, expected) in [
        (
            "8cf3b2bb16b5a22acb646e683c640c13919a67d038243e3eebcc493cb229c2dd",
            "rawprogram_stock.xml",
        ),
        (
            "1b48b3f59fafa949925033239244f069c1a981f4e74c15d2a9e4a1541dcd93b1",
            "rawprogram_stock.xml",
        ),
        (
            "9d62f70ce2059023c8ffa0fa9f369172b065d4e75b8150ff95616d0997b6f9a7",
            "rawprogram_stock_r93.xml",
        ),
        (
            "b5919ccddacaf5761d7ac8d8edffa5e1dcf31a3b04fda1f3268be7696b97540b",
            "rawprogram_stock_r93.xml",
        ),
    ] {
        assert_eq!(select(&Value::Null, true, "_a", digest).unwrap(), expected);
        assert!(select(&Value::Null, false, "_a", digest).is_err());
        for other_slot in ["", "_b", "a"] {
            assert!(select(&Value::Null, true, other_slot, digest).is_err());
        }
    }
    for digest in [
        "",
        "unknown",
        "d20ee366d3dbddf6153fe0b2bb252be38f6f9893e7170da4327cd727f15a0bcd",
        "7cf8df0beeee35a750a39a6544603c8c9ea5c55a81ef401b5c78d4fb47fe17d6",
        "78d44d2f222a606dc6d3d665d4f9a4b8df35cee4a675691ec2a67eb95e592db6",
    ] {
        assert!(select(&Value::Null, true, "_a", digest).is_err());
    }
}

#[test]
fn exact_package_reaches_flasher_from_release_feed() {
    let catalog = super::catalog();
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

#[test]
fn future_restore_route() {
    let hash = "1".repeat(64);
    let mut p = serde_json::json!({"kind":"stock_kernel","stock_routes":{"installed":["2".repeat(64)],"routes":[{"program":"rawprogram_stock_next.xml","sources":[hash]}]}});
    assert!(valid_routes(config(&p)));
    assert_eq!(
        select(&p, true, "_a", &hash).unwrap(),
        "rawprogram_stock_next.xml"
    );
    p["stock_routes"]["installed"][0] = hash.into();
    assert!(!valid_routes(config(&p)));
}
