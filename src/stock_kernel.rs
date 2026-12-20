//! Legacy stock restore routes depend only on the selected package and installation base.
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

fn route_base(route: &Value) -> Option<&str> {
    let xml = route["program"].as_str()?;
    if !profile::raw_name(xml) {
        return None;
    }
    let tail = xml.strip_prefix("rawprogram_stock")?.strip_suffix(".xml")?;
    let key = if tail.is_empty() {
        match route.get("base") {
            Some(v) => v.as_str()?,
            None => "stock",
        }
    } else {
        let suffix = tail.strip_prefix('_')?;
        if route
            .get("base")
            .is_some_and(|v| v.as_str() != Some(suffix))
        {
            return None;
        }
        suffix
    };
    (key.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        && key.len() <= 96)
        .then_some(key)
}

pub fn valid_routes(config: &Value) -> bool {
    let mut bases = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    config["routes"].as_array().is_some_and(|routes| {
        (1..=128).contains(&routes.len())
            && routes.iter().all(|r| {
                route_base(r).is_some_and(|b| bases.insert(b.to_ascii_lowercase()))
                    && r["program"]
                        .as_str()
                        .is_some_and(|n| names.insert(n.to_ascii_lowercase()))
            })
    })
}

pub fn bases(p: &Value) -> Vec<&str> {
    if !available(p) {
        return vec![];
    }
    config(p)["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(route_base)
        .collect()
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

pub fn select_program(p: &Value, recovery: Option<&str>) -> Result<String> {
    let choices = bases(p);
    let base = match (choices.as_slice(), recovery) {
        ([], _) => return Err("Missing or invalid stock restore profile".into()),
        ([one], None) => *one,
        (_, Some(b)) if choices.contains(&b) => b,
        _ => return Err("설치 기반을 선택하세요. / Select an installation base.".into()),
    };
    config(p)["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| route_base(r) == Some(base))
        .and_then(|r| r["program"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "Invalid stock kernel XML".into())
}

fn check_device(model: bool, slot: &str) -> Result<()> {
    if !model || slot != "_a" {
        return Err("Stock kernel restore requires TB371FC on active slot A".into());
    }
    Ok(())
}

pub fn preflight(p: &Value, recovery: Option<&str>) -> Result<(String, String)> {
    let xml = select_program(p, recovery)?;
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
    check_device(model, &prop("ro.boot.slot_suffix")?)?;
    if flash_session::require_adb()? != id || !ports()?.is_empty() {
        return Err("USB device changed during verification".into());
    }
    Ok((id, xml))
}

#[test]
fn restore_checks_device_and_requires_unambiguous_target() {
    assert!(check_device(true, "_a").is_ok());
    assert!(check_device(false, "_a").is_err());
    for other in ["", "_b", "a"] {
        assert!(check_device(true, other).is_err());
    }
    let p = Value::Null;
    assert_eq!(bases(&p).len(), 2);
    assert!(select_program(&p, None).is_err());
    assert!(select_program(&p, Some("unknown")).is_err());
    assert_eq!(
        select_program(&p, Some("r93")).unwrap(),
        "rawprogram_stock_r93.xml"
    );
    assert_eq!(
        select_program(&p, Some(bases(&p)[0])).unwrap(),
        "rawprogram_stock.xml"
    );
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
    let mut p = serde_json::json!({"kind":"stock_kernel","stock_routes":{"routes":[{"program":"rawprogram_stock_next.xml"}]}});
    assert_eq!(
        select_program(&p, None).unwrap(),
        "rawprogram_stock_next.xml"
    );
    assert!(select_program(&p, Some("other")).is_err());
    for bad in [
        "../rawprogram_stock.xml",
        "rawprogram0.xml",
        "rawprogram_stock_.xml",
        "rawprogram_stock_next.xml,--reset",
    ] {
        p["stock_routes"]["routes"][0]["program"] = bad.into();
        assert!(!valid_routes(config(&p)));
    }
    let dupe = serde_json::json!({"routes":[{"program":"rawprogram_stock.xml","base":"next"},{"program":"rawprogram_stock_Next.xml"}]});
    assert!(!valid_routes(&dupe));
}
