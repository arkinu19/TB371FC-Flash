//! Official OTA releases sometimes contain a standalone multi-base EDL ZIP.
//! Never interpret the Android OTA asset itself as a Firehose program.
use super::*;
const API: &str = "https://api.github.com/repos/arkinu19/TB371FC-OneUI9-OTA/releases";
pub const DOWNLOAD: &str = "https://github.com/arkinu19/TB371FC-OneUI9-OTA/releases/download/";
pub fn fetch() -> Result<Value> {
    releases::release_inventory(|page| {
        let bytes = releases::blob(
            &format!("{API}?per_page=100&page={page}"),
            12 * 1024 * 1024,
            false,
            12,
        )?
        .ok_or("OTA inventory unavailable")?;
        Ok(serde_json::from_slice(&bytes)?)
    })
}
fn delta(a: &Value) -> Option<Value> {
    let file = a["name"].as_str()?;
    let root = file.strip_suffix(".zip")?;
    let release = root
        .strip_prefix("TB371FC_OneUI")?
        .strip_suffix("_EDL_Delta_Updater")?;
    let (ui, rom) = release.split_once("_R")?;
    let version = |s: &str| {
        s.split('.')
            .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    };
    if !version(ui) || !version(rom) || a["state"] != "uploaded" {
        return None;
    }
    let hash = a["digest"].as_str()?.strip_prefix("sha256:")?;
    let doc = serde_json::json!({"schema":1,"device":"TB371FC","packages":[{
 "kind":"edl_delta","title":format!("One UI {ui} · R{rom} EDL Delta"),"model":"TB371FC",
 "file":file,"root":root,"size":a["size"],"parts":[hash]}]});
    let mut p = releases::parse(&doc).ok()?.pop()?;
    for (locale, label) in [
        ("ko", "EDL 델타"),
        ("en", "EDL Delta"),
        ("ja", "EDL 差分"),
        ("zh-CN", "EDL 增量"),
        ("zh-TW", "EDL 增量"),
        ("vi", "EDL vi sai"),
        ("ru", "Дельта EDL"),
    ] {
        p["titles"][locale] = format!("One UI {ui} · R{rom} {label}").into();
    }
    p["_whole_asset"] = true.into();
    Some(p)
}
pub fn append(feed: &mut releases::Feed, inventory: &Value) {
    let mut found = std::collections::BTreeMap::new();
    for release in inventory.as_array().into_iter().flatten() {
        let Some(tag) = releases::release_tag(release) else {
            continue;
        };
        for asset in release["assets"].as_array().into_iter().flatten() {
            let Some(p) = delta(asset) else { continue };
            let name = p["file"].as_str().unwrap();
            if feed.items.iter().any(|old| {
                old["file"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(name))
            }) {
                continue;
            }
            found
                .entry(name.to_owned())
                .and_modify(|v: &mut Option<(String, Value)>| *v = None)
                .or_insert(Some((format!("ota:{tag}"), p)));
        }
    }
    for (file, value) in found {
        if let Some((tag, p)) = value {
            feed.tags.insert(file, tag);
            feed.items.insert(0, p);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_official_delta_format() {
        let a = serde_json::json!({"state":"uploaded","name":"TB371FC_OneUI9.0_R11.3_EDL_Delta_Updater.zip","size":1234,"digest":format!("sha256:{}","a".repeat(64))});
        let p = delta(&a).unwrap();
        assert_eq!(p["root"], "TB371FC_OneUI9.0_R11.3_EDL_Delta_Updater");
        assert_eq!(package_category(&p), 1);
        for (k, v) in [
            ("name", "TB371FC_OneUI9.0_R11.3_OTA.zip"),
            ("name", "TB371FC_OneUI9_R../x_EDL_Delta_Updater.zip"),
            ("state", "new"),
            ("digest", "sha256:fake"),
        ] {
            let mut bad = a.clone();
            bad[k] = v.into();
            assert!(delta(&bad).is_none());
        }
        let r = serde_json::json!({"tag_name":"v31","draft":false,"prerelease":false,"assets":[a]});
        let mut f = releases::Feed::default();
        append(&mut f, &serde_json::json!([r, r]));
        assert!(f.items.is_empty());
        append(&mut f, &serde_json::json!([r]));
        assert_eq!(f.items.len(), 1);
        assert_eq!(f.tags.values().next().unwrap(), "ota:v31");
    }
}
