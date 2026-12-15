use super::*;
use std::collections::{HashMap, HashSet};

const API: &str = "https://api.github.com/repos/arkinu19/TB371FC-OneUI9/releases?per_page=100";
const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/arkinu19/TB371FC-OneUI9/main/flasher/catalog-v1.json";
const RELEASES: &str = "https://github.com/arkinu19/TB371FC-OneUI9/releases/download";
const MANIFEST: &str = "tb371fc-flash-v1.json";
pub const PERIOD: Duration = Duration::from_secs(90);
pub const MAX: usize = 100;

pub type Releases = HashMap<String, String>;
#[derive(Debug, Default, PartialEq)]
pub struct Feed {
    pub items: Vec<Value>,
    pub tags: Releases,
}

fn token(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && !s.contains("..")
        && !matches!(
            s.split('.').next().unwrap().to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

pub fn sha_text(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn title(s: &str) -> bool {
    s.trim() == s && !s.is_empty() && s.chars().count() <= 80
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}
fn item(p: &Value) -> Option<()> {
    if p["model"] != "TB371FC"
        || !token(p["root"].as_str()?, 80)
        || !token(p["file"].as_str()?, 140)
        || !p["file"].as_str()?.ends_with(".zip")
        || !title(p["title"].as_str()?)
        || !valid_kind(kind(p))
    {
        return None;
    }
    if let Some(labels) = p.get("titles") {
        let labels = labels.as_object()?;
        if labels.len() > 8
            || !labels
                .iter()
                .all(|(k, v)| token(k, 10) && v.as_str().is_some_and(title))
        {
            return None;
        }
    }
    let n = p["size"].as_u64()?;
    let parts = p["parts"].as_array()?;
    if !(1..=32 * G).contains(&n)
        || parts.len() as u64 != n.div_ceil(G)
        || !parts.iter().all(|h| h.as_str().is_some_and(sha_text))
    {
        return None;
    }
    Some(())
}
pub fn parse(data: &Value) -> Result<Vec<Value>> {
    if data["schema"] != 1 || data["device"] != "TB371FC" {
        return Err("Unrecognized TB371FC catalog".into());
    }
    let items = data["packages"].as_array().ok_or("Missing packages")?;
    if items.len() > MAX {
        return Err("Catalog size limit".into());
    }
    let mut seen = HashSet::new();
    for row in items {
        if item(row).is_none() || !seen.insert(row["file"].as_str().unwrap().to_ascii_lowercase()) {
            return Err("Invalid or duplicate TB371FC package".into());
        }
    }
    let mut parsed = items.clone();
    if parsed.iter().any(|p| kind(p) == "kernel_edl") {
        kernel_edl::attach_index(
            &mut parsed,
            data["kernel_index"]
                .as_str()
                .ok_or("Missing signed kernel index")?,
        )?;
    }
    Ok(parsed)
}

pub fn label(p: &Value, lang: usize) -> &str {
    let keys = ["ko", "en", "ja", "zh-CN", "zh-TW", "vi", "ru"];
    keys.get(lang)
        .and_then(|k| p["titles"][k].as_str())
        .or_else(|| p["title"].as_str())
        .unwrap_or("Firmware")
}
fn release_tag(r: &Value) -> Option<&str> {
    let t = r["tag_name"].as_str()?;
    (r["draft"] == false && r["prerelease"] == false && token(t, 96)).then_some(t)
}
fn has_parts(release: &Value, p: &Value) -> bool {
    let Some(assets) = release["assets"].as_array() else {
        return false;
    };
    let Some(name) = p["file"].as_str() else {
        return false;
    };
    let n = p["size"].as_u64().unwrap();
    p["parts"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .all(|(i, h)| {
            let expected = format!("{name}.{:03}", i + 1);
            let sum = format!("sha256:{}", h.as_str().unwrap());
            let mut matching = assets.iter().filter(|a| a["name"] == expected);
            matching.next().is_some_and(|a| {
                a["state"] == "uploaded"
                    && a["size"] == G.min(n - i as u64 * G)
                    && a["digest"] == sum
            }) && matching.next().is_none()
        })
}
pub fn match_assets(data: &Value, items: &[Value]) -> Releases {
    let mut found = Releases::new();
    for r in data.as_array().into_iter().flatten() {
        if let Some(tag) = release_tag(r) {
            for p in items {
                if has_parts(r, p) {
                    found
                        .entry(p["file"].as_str().unwrap().to_owned())
                        .or_insert_with(|| tag.to_owned());
                }
            }
        }
    }
    found
}

fn blob(url: &str, cap: u64, redirects: bool, seconds: u32) -> Result<Vec<u8>> {
    let mut c = cmd(r"C:\Windows\System32\curl.exe");
    c.args([
        "-q",
        "-fsS",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-time",
        &seconds.to_string(),
        "--max-filesize",
        &cap.to_string(),
        "--header",
        "Cache-Control: no-cache",
        "-A",
        "TB371FC-Flash",
        "--url",
        url,
    ]);
    if redirects {
        c.args(["--location", "--max-redirs", "4"]);
    }
    let o = c.output()?;
    if !o.status.success() || o.stdout.len() as u64 > cap {
        return Err("GitHub data not available".into());
    }
    Ok(o.stdout)
}
fn manifest(r: &Value, fetch: impl FnOnce(&str, u64) -> Result<Vec<u8>>) -> Result<Vec<Value>> {
    let tag = release_tag(r).ok_or("Unsupported release")?;
    let mut manifests = r["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["name"] == MANIFEST);
    let a = manifests.next().ok_or("No firmware manifest")?;
    if manifests.next().is_some() || a["state"] != "uploaded" {
        return Err("Invalid manifest asset".into());
    }
    let n = a["size"]
        .as_u64()
        .filter(|&n| (1..=131072).contains(&n))
        .ok_or("Invalid manifest size")?;
    let check = a["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| sha_text(s))
        .ok_or("Invalid manifest digest")?;
    let b = fetch(&format!("{RELEASES}/{tag}/{MANIFEST}"), n)?;
    if b.len() as u64 != n || format!("{:x}", Sha256::digest(&b)) != check {
        return Err("Wrong manifest digest".into());
    }
    parse(&serde_json::from_slice(&b)?)
}
fn merge(feed: &mut Feed, r: &Value, items: Vec<Value>) {
    let Some(tag) = release_tag(r) else {
        return;
    };
    for p in items {
        let name = p["file"].as_str().unwrap();
        if !has_parts(r, &p) {
            continue;
        }
        if let Some(old) = feed
            .items
            .iter()
            .find(|old| old["file"].as_str().unwrap().eq_ignore_ascii_case(name))
        {
            if old == &p {
                feed.tags
                    .entry(name.to_owned())
                    .or_insert_with(|| tag.to_owned());
            }
            continue;
        }
        if feed.items.len() < MAX {
            feed.tags.insert(name.to_owned(), tag.to_owned());
            feed.items.push(p);
        }
    }
}
fn collect(
    base: Vec<Value>,
    releases: &Value,
    mut read: impl FnMut(&str, u64) -> Result<Vec<u8>>,
) -> Feed {
    let mut feed = Feed {
        tags: match_assets(releases, &base),
        items: base,
    };
    for r in releases
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            release_tag(r).is_some()
                && r["assets"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|a| a["name"] == MANIFEST))
        })
        .take(10)
    {
        if let Ok(m) = manifest(r, &mut read) {
            merge(&mut feed, r, m);
        }
    }
    feed
}
pub fn fetch() -> Result<Feed> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let initial = blob(&format!("{CATALOG_URL}?fresh={stamp}"), 262144, false, 10)
        .and_then(|b| parse(&serde_json::from_slice(&b)?));
    let remote = blob(API, 12 * 1024 * 1024, false, 12)
        .and_then(|b| Ok(serde_json::from_slice::<Value>(&b)?))
        .and_then(|v| {
            if v.is_array() {
                Ok(v)
            } else {
                Err("Invalid GitHub releases response".into())
            }
        });
    if initial.is_err() && remote.is_err() {
        return Err("GitHub catalog unavailable".into());
    }
    // Do not quietly downgrade an existing good feed when one of its two sources is missing.
    let base = initial?;
    let remote = remote?;
    let limit = std::time::Instant::now() + Duration::from_secs(18);
    Ok(collect(base, &remote, |url, n| {
        if std::time::Instant::now() >= limit {
            return Err("Catalog time limit".into());
        }
        blob(url, n, true, 5)
    }))
}
pub fn refresh() -> Receiver<Option<Feed>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(fetch().ok());
    });
    rx
}
pub fn local(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = dir.join(name);
    path.is_file().then_some(path)
}
pub fn source(p: &Value, dir: &Path, remote: &Option<Releases>, loading: bool) -> &'static str {
    let name = p["file"].as_str().unwrap();
    if local(dir, name).is_some() {
        return "로컬 ZIP";
    }
    if (1..=p["parts"].as_array().unwrap().len())
        .all(|i| dir.join(format!("{name}.{i:03}")).is_file())
    {
        return "분할 파일";
    }
    if remote.as_ref().is_some_and(|m| m.contains_key(name)) {
        return "GitHub";
    }
    if loading {
        "조회 중"
    } else if remote.is_none() {
        "조회 실패"
    } else {
        "미게시"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    pub fn doc(items: Vec<Value>) -> Value {
        json!({"schema":1,"device":"TB371FC","packages":items})
    }
    pub fn entry(name: &str) -> Value {
        json!({"title":"QA package","kind":"oneui_full","root":"test-root","file":name,"model":"TB371FC","size":2,"parts":["a".repeat(64)]})
    }
    pub fn release(row: &Value, bytes: &[u8]) -> Value {
        json!({"tag_name":"new-firmware-2026","draft":false,"prerelease":false,"assets":[
            {"name":format!("{}.001",row["file"].as_str().unwrap()),"state":"uploaded","size":2,"digest":format!("sha256:{}", "a".repeat(64))},
            {"name":MANIFEST,"state":"uploaded","size":bytes.len(),"digest":format!("sha256:{:x}",Sha256::digest(bytes))}
        ]})
    }
    #[test]
    fn title_comes_from_feed_in_selected_language() {
        let mut row = entry("live.zip");
        row["titles"] = json!({"ko":"새 이름"});
        assert_eq!(label(&row, 0), "새 이름");
        assert_eq!(label(&row, 1), "QA package");
        row["titles"]["ko"] = "변경됨".into();
        assert_eq!(label(&row, 0), "변경됨");
    }
    #[test]
    fn runtime_new_release_appears_without_catalog_edit() {
        let p = entry("brand-new-after-the-app-build.zip");
        let bytes = serde_json::to_vec(&doc(vec![p.clone()])).unwrap();
        let mut r = release(&p, &bytes);
        r["assets"][1]["browser_download_url"] = "https://untrusted.invalid/".into();
        let f = collect(Vec::new(), &json!([r.clone()]), |url, n| {
            assert_eq!(url, format!("{RELEASES}/new-firmware-2026/{MANIFEST}"));
            assert_eq!(n, bytes.len() as u64);
            Ok(bytes.clone())
        });
        assert_eq!(f.items, [p]);
        assert_eq!(f.tags.len(), 1);
        let mut invalid = bytes.clone();
        invalid[0] = b' ';
        assert!(
            collect(Vec::new(), &json!([r.clone()]), |_, _| Ok(invalid.clone()))
                .items
                .is_empty()
        );
        for i in 0..4 {
            let mut rr = r.clone();
            match i {
                0 => rr["assets"][0]["digest"] = Value::Null,
                1 => rr["draft"] = true.into(),
                2 => rr["prerelease"] = true.into(),
                _ => rr["assets"][0]["size"] = 3.into(),
            }
            assert!(collect(Vec::new(), &json!([rr]), |_, _| Ok(bytes.clone()))
                .items
                .is_empty());
        }
    }
    #[test]
    fn catalog_rejects_path_wrong_device_kind_and_identity_collision() {
        for name in [
            "../x.zip",
            "x/zip.zip",
            "NUL.zip",
            "COM1.zip",
            "a.zip  ",
            "x:ads.zip",
            "x.exe",
        ] {
            assert!(parse(&doc(vec![entry(name)])).is_err());
        }
        for (field, bad) in [
            ("root", "C:/src"),
            ("model", "Other"),
            ("kind", "run_command"),
            ("title", "A\u{202e}B"),
        ] {
            let mut p = entry("safe.zip");
            p[field] = bad.into();
            assert!(parse(&doc(vec![p])).is_err());
        }
        assert!(parse(&doc(vec![entry("Same.zip"), entry("same.zip")])).is_err());
        let mut p = entry("safe.zip");
        p["size"] = (G + 3).into();
        assert!(parse(&doc(vec![p])).is_err());
    }
    #[test]
    fn duplicate_different_release_cannot_replace_approved_local_row() {
        let original = entry("same.zip");
        let mut replacement = original.clone();
        replacement["title"] = "Danger of consent switch".into();
        let bytes = serde_json::to_vec(&doc(vec![replacement.clone()])).unwrap();
        let r = release(&replacement, &bytes);
        let f = collect(
            vec![original.clone()],
            &json!([r]),
            |_, _| Ok(bytes.clone()),
        );
        assert_eq!(f.items, [original]);
    }
}
