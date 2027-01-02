use super::*;
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock},
};

mod transport;
pub(crate) use transport::Kind as ListError;

const CONTENTS_URL: &str =
    "https://api.github.com/repos/arkinu19/TB371FC-OneUI9/contents/flasher/catalog-v1.json?ref=main";
const API: &str = "https://api.github.com/repos/arkinu19/TB371FC-OneUI9/releases";
const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/arkinu19/TB371FC-OneUI9/main/flasher/catalog-v1.json";
const RELEASES: &str = "https://github.com/arkinu19/TB371FC-OneUI9/releases/download";
const MANIFEST: &str = "tb371fc-flash-v1.json";
pub const PERIOD: Duration = Duration::from_secs(90);
// A second API call every 90 seconds would exhaust GitHub's anonymous quota.
pub const CONTENTS_PERIOD: Duration = Duration::from_secs(5 * 60);
pub const MAX: usize = 100;
const RELEASE_PAGE_SIZE: usize = 100;
const MAX_RELEASE_PAGES: usize = 10;
const MANIFEST_CACHE_ENTRIES: usize = RELEASE_PAGE_SIZE * MAX_RELEASE_PAGES;

pub type Releases = HashMap<String, String>;
#[derive(Debug, Default, PartialEq)]
pub struct Feed {
    pub partial: bool,
    pub items: Vec<Value>,
    pub tags: Releases,
}

pub(super) fn token(s: &str, max: usize) -> bool {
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
        || !valid_profile(p)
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
    parse_inner(data, false)
}

#[cfg(test)]
pub fn test_catalog(dir: &Path) -> Result<Vec<Value>> {
    let file = File::open(dir.join(MANIFEST))?;
    let mut bytes = Vec::new();
    file.take(512 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 512 * 1024 {
        return Err("Catalog too large".into());
    }
    parse_inner(&serde_json::from_slice(&bytes)?, true)
}

fn parse_inner(data: &Value, local: bool) -> Result<Vec<Value>> {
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
    if local
        && (items.is_empty()
            || items.len() > 16
            || items.iter().any(|p| {
                kind(p) != "kernel_edl"
                    || p["size"].as_u64().unwrap() > G
                    || !token(p["variant"].as_str().unwrap_or(""), 48)
                    || !p["kota_sha256"].as_str().is_some_and(sha_text)
                    || p["build"].as_u64().is_none()
            }))
    {
        return Err("Expected signed test kernel package".into());
    }
    let mut parsed = items.clone();
    for p in &mut parsed {
        p.as_object_mut().unwrap().remove("_sources");
        p.as_object_mut().unwrap().remove("_kota");
        p.as_object_mut().unwrap().remove("_whole_asset");
        if local {
            p["_local_test"] = true.into();
        } else {
            p.as_object_mut().unwrap().remove("_local_test");
        }
    }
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
    // The first two force updates keep the words of this app.
    let p = force_catalog::known(p).unwrap_or(p);
    keys.get(lang)
        .and_then(|k| p["titles"][k].as_str())
        .or_else(|| p["title"].as_str())
        .unwrap_or("Firmware")
}
pub(super) fn release_tag(r: &Value) -> Option<&str> {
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
            has_asset(
                assets,
                &expected,
                G.min(n - i as u64 * G),
                h.as_str().unwrap(),
            )
        })
}

fn has_asset(assets: &[Value], name: &str, size: u64, digest: &str) -> bool {
    let sum = format!("sha256:{digest}");
    let mut matching = assets.iter().filter(|a| a["name"] == name);
    matching
        .next()
        .is_some_and(|a| a["state"] == "uploaded" && a["size"] == size && a["digest"] == sum)
        && matching.next().is_none()
}

// The boolean is true only for an unsplit ZIP. The asset digest then equals
// the sole part digest and the downloader uses the same length/hash checks.
fn matching_asset(release: &Value, p: &Value) -> Option<bool> {
    if has_parts(release, p) {
        return Some(false);
    }
    let parts = p["parts"].as_array()?;
    if parts.len() != 1 {
        return None;
    }
    has_asset(
        release["assets"].as_array()?,
        p["file"].as_str()?,
        p["size"].as_u64()?,
        parts[0].as_str()?,
    )
    .then_some(true)
}

pub fn match_assets(data: &Value, items: &[Value]) -> Releases {
    let mut found = Releases::new();
    for r in data.as_array().into_iter().flatten() {
        if let Some(tag) = release_tag(r) {
            for p in items {
                if matching_asset(r, p).is_some() {
                    found
                        .entry(p["file"].as_str().unwrap().to_owned())
                        .or_insert_with(|| tag.to_owned());
                }
            }
        }
    }
    found
}

pub(super) fn blob(url: &str, cap: u64, redirects: bool, seconds: u32) -> Result<Option<Vec<u8>>> {
    transport::request(url, cap, redirects, seconds, false)
}

#[derive(Default, Debug)]
pub(crate) struct Diagnostics {
    pub(crate) used_contents: bool,
    pub(crate) lines: Vec<String>,
    pub(crate) error: Option<ListError>,
}

impl Diagnostics {
    // Arbitrary errors can contain response bodies or credentials. Only the
    // transport's allowlisted fields may leave the worker.
    fn record(&mut self, err: &(dyn std::error::Error + 'static), default: &'static str) {
        if let Some(failure) = err.downcast_ref::<transport::Failure>() {
            self.lines.push(failure.to_string());
            self.error = Some(failure.kind);
        } else {
            self.lines.push(default.to_owned());
            self.error = Some(ListError::Other);
        }
    }
}

fn catalog(
    stamp: u64,
    diagnostics: &mut Diagnostics,
    mut read: impl FnMut(&str, bool) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<Value>> {
    let primary = format!("{CATALOG_URL}?fresh={stamp}");
    let bytes = match read(&primary, false) {
        Ok(Some(bytes)) => bytes,
        // As before, an intentionally absent catalog permits manifest discovery.
        Ok(None) => return Ok(Vec::new()),
        Err(e) => {
            diagnostics.record(e.as_ref(), "raw.githubusercontent.com unavailable");
            diagnostics.used_contents = true;
            let bytes = read(CONTENTS_URL, true)?.ok_or("GitHub catalog unavailable")?;
            diagnostics.lines.push("api.github.com /contents".into());
            bytes
        }
    };
    // A response that fails validation must never be treated as a missing file.
    parse(&serde_json::from_slice(&bytes)?)
}

fn manifest(
    r: &Value,
    fetch: impl FnOnce(&str, u64, &str) -> Result<Vec<u8>>,
) -> Result<Vec<Value>> {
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
    let b = fetch(&format!("{RELEASES}/{tag}/{MANIFEST}"), n, check)?;
    if b.len() as u64 != n || format!("{:x}", Sha256::digest(&b)) != check {
        return Err("Wrong manifest digest".into());
    }
    parse(&serde_json::from_slice(&b)?)
}
fn merge(
    feed: &mut Feed,
    r: &Value,
    items: Vec<Value>,
    base_names: &HashSet<String>,
    conflicts: &mut HashSet<String>,
) {
    let Some(tag) = release_tag(r) else {
        return;
    };
    for p in items {
        let name = p["file"].as_str().unwrap();
        let key = name.to_ascii_lowercase();
        if conflicts.contains(&key) || matching_asset(r, &p).is_none() {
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
            } else if !base_names.contains(&key) {
                feed.tags.remove(old["file"].as_str().unwrap());
                conflicts.insert(key);
            }
            continue;
        }
        feed.tags.insert(name.to_owned(), tag.to_owned());
        feed.items.push(p);
    }
}
fn collect(
    base: Vec<Value>,
    releases: &Value,
    mut read: impl FnMut(&str, u64, &str) -> Result<Vec<u8>>,
) -> Feed {
    let base_names = base
        .iter()
        .map(|row| row["file"].as_str().unwrap().to_ascii_lowercase())
        .collect();
    let mut conflicts = HashSet::new();
    let mut feed = Feed {
        partial: false,
        tags: match_assets(releases, &base),
        items: base,
    };
    for r in releases.as_array().into_iter().flatten().filter(|r| {
        release_tag(r).is_some()
            && r["assets"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["name"] == MANIFEST))
    }) {
        if let Ok(m) = manifest(r, &mut read) {
            merge(&mut feed, r, m, &base_names, &mut conflicts);
        }
    }
    feed.items
        .retain(|p| !conflicts.contains(&p["file"].as_str().unwrap().to_ascii_lowercase()));
    let by_tag: HashMap<_, _> = releases
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|release| release_tag(release).map(|tag| (tag, release)))
        .collect();
    for p in &mut feed.items {
        let name = p["file"].as_str().unwrap();
        if feed
            .tags
            .get(name)
            .and_then(|tag| by_tag.get(tag.as_str()))
            .and_then(|release| matching_asset(release, p))
            == Some(true)
        {
            p["_whole_asset"] = true.into();
        }
    }
    feed
}
pub(super) fn release_inventory(
    mut read_page: impl FnMut(usize) -> Result<Vec<Value>>,
) -> Result<Value> {
    let mut inventory = Vec::new();
    for page in 1..=MAX_RELEASE_PAGES {
        let rows = read_page(page)?;
        let count = rows.len();
        if count > RELEASE_PAGE_SIZE {
            return Err("Invalid GitHub releases page".into());
        }
        inventory.extend(rows);
        if count < RELEASE_PAGE_SIZE {
            let mut tags = HashSet::new();
            if inventory
                .iter()
                .filter_map(release_tag)
                .any(|tag| !tags.insert(tag))
            {
                return Err("Duplicate tag in GitHub release inventory".into());
            }
            return Ok(Value::Array(inventory));
        }
    }
    Err("GitHub release inventory exceeds the supported page limit".into())
}

pub(super) fn cached_manifest(url: &str, n: u64, digest: &str, seconds: u32) -> Result<Vec<u8>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(bytes) = cache
        .lock()
        .unwrap()
        .get(digest)
        .filter(|b| b.len() as u64 == n)
    {
        return Ok(bytes.clone());
    }
    if seconds == 0 {
        return Err("Catalog time limit".into());
    }
    let bytes = blob(url, n, true, seconds)?.ok_or("Manifest unavailable")?;
    if bytes.len() as u64 == n && format!("{:x}", Sha256::digest(&bytes)) == digest {
        let mut cache = cache.lock().unwrap();
        if cache.len() >= MANIFEST_CACHE_ENTRIES {
            if let Some(key) = cache.keys().next().cloned() {
                cache.remove(&key);
            }
        }
        cache.insert(digest.to_owned(), bytes.clone());
    }
    Ok(bytes)
}

pub fn asset_url(tag: &str, asset: &str) -> Result<String> {
    if let Some(rest) = tag.strip_prefix("kota:") {
        let (id, name) = rest.split_once(':').ok_or("Invalid kernel download")?;
        if !token(id, 96) || !token(name, 120) || !name.ends_with(".kota") {
            return Err("Invalid kernel download".into());
        }
        return Ok(format!("{}{id}/{name}", kota_feed::DOWNLOAD));
    }
    let (base, id) = match tag.strip_prefix("ota:") {
        Some(id) => (ota_edl::DOWNLOAD.trim_end_matches('/'), id),
        None => (RELEASES, tag),
    };
    if !token(id, 96) || !token(asset, 144) {
        return Err("Invalid asset location".into());
    }
    Ok(format!("{base}/{id}/{asset}"))
}
// Main inventory still refreshes every 90s; avoid exhausting GitHub's public API
// allowance by reusing the supplementary repositories between manual refreshes.
type Supplements = (Value, Vec<(String, Value)>);
static SUPPLEMENTS: OnceLock<Mutex<Option<(std::time::Instant, Supplements)>>> = OnceLock::new();
pub fn clear_supplements() {
    if let Some(cache) = SUPPLEMENTS.get() {
        *cache.lock().unwrap() = None
    }
}
pub fn fetch() -> Result<Feed> {
    fetch_inner(&mut Diagnostics::default())
}

fn fetch_inner(diagnostics: &mut Diagnostics) -> Result<Feed> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let base = catalog(stamp, diagnostics, |url, contents| {
        transport::request(url, 512 * 1024, false, 10, contents)
    })?;
    diagnostics.error = None;
    let cache = SUPPLEMENTS.get_or_init(|| Mutex::new(None));
    let cached = cache
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(t, _)| t.elapsed() < Duration::from_secs(600))
        .map(|(_, v)| v.clone());
    let kernels = cached
        .is_none()
        .then(|| thread::spawn(|| kota_feed::fetch().ok()));
    let ota = cached
        .is_none()
        .then(|| thread::spawn(|| ota_edl::fetch().ok()));
    let remote = release_inventory(|page| {
        let url = format!("{API}?per_page={RELEASE_PAGE_SIZE}&page={page}");
        let bytes =
            blob(&url, 12 * 1024 * 1024, false, 12)?.ok_or("GitHub releases unavailable")?;
        Ok(serde_json::from_slice::<Vec<Value>>(&bytes)?)
    })?;
    let limit = std::time::Instant::now() + Duration::from_secs(60);
    let mut unavailable = false;
    let mut feed = collect(base, &remote, |url, n, digest| {
        let remaining = limit.saturating_duration_since(std::time::Instant::now());
        let result = cached_manifest(url, n, digest, remaining.as_secs().min(5) as u32);
        unavailable |= result.is_err();
        result
    });
    let (inventory, extra) = if let Some((a, b)) = cached {
        (Some(a), Some(b))
    } else {
        let a = ota.and_then(|t| t.join().ok().flatten());
        let (b, partial) = match kernels.and_then(|t| t.join().ok().flatten()) {
            Some((items, partial)) => (Some(items), partial),
            None => (None, true),
        };
        unavailable |= partial;
        if let (Some(i), Some(k)) = (&a, &b) {
            if !partial && !k.is_empty() {
                *cache.lock().unwrap() = Some((std::time::Instant::now(), (i.clone(), k.clone())));
            }
        }
        (a, b)
    };
    if let Some(i) = inventory {
        ota_edl::append(&mut feed, &i)
    } else {
        unavailable = true;
    }
    if let Some(k) = extra {
        kota_feed::append(&mut feed, k)
    } else {
        unavailable = true;
    }
    feed.partial = unavailable;
    if unavailable && feed.items.is_empty() {
        return Err("GitHub release manifest download incomplete".into());
    }
    Ok(feed)
}
pub(crate) struct Refresh {
    pub(crate) feed: Option<Feed>,
    pub(crate) diagnostics: Diagnostics,
}

pub(crate) fn refresh() -> Receiver<Refresh> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut diagnostics = Diagnostics::default();
        let feed = fetch_inner(&mut diagnostics)
            .map_err(|e| diagnostics.record(e.as_ref(), "GitHub catalog unavailable"))
            .ok();
        let _ = tx.send(Refresh { feed, diagnostics });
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
    fn catalog_prefers_raw_and_keeps_404_manifest_discovery() {
        for present in [true, false] {
            let row = entry("release.zip");
            let mut calls = 0;
            let mut log = Diagnostics::default();
            let rows = catalog(123, &mut log, |url, use_contents| {
                calls += 1;
                assert_eq!(url, format!("{CATALOG_URL}?fresh=123"));
                assert!(!use_contents);
                Ok(present.then(|| doc(vec![row.clone()]).to_string().into_bytes()))
            }).unwrap();
            assert_eq!(rows, if present { vec![row] } else { Vec::new() });
            assert_eq!(calls, 1);
            assert!(log.lines.is_empty());
            assert!(!log.used_contents);
        }
    }

    #[test]
    fn catalog_falls_back_once_to_the_same_validated_file() {
        let row = entry("release.zip");
        let valid = doc(vec![row.clone()]).to_string().into_bytes();
        for (answer, accepted) in [
            (Some(valid), true),
            (Some(b"{}".to_vec()), false),
            (Some(b"bad json".to_vec()), false),
            (None, false),
        ] {
            let mut calls = Vec::new();
            let mut log = Diagnostics::default();
            let fetched = catalog(123, &mut log, |url, use_contents| {
                calls.push((url.to_owned(), use_contents));
                if !use_contents {
                    return Err("do not log proxy credentials".into());
                }
                Ok(answer.clone())
            });
            assert_eq!(calls, [
                (format!("{CATALOG_URL}?fresh=123"), false),
                ("https://api.github.com/repos/arkinu19/TB371FC-OneUI9/contents/flasher/catalog-v1.json?ref=main".to_owned(), true),
            ]);
            assert!(log.used_contents);
            assert!(!format!("{log:?}").contains("credentials"));
            if accepted {
                assert_eq!(fetched.unwrap(), vec![row.clone()]);
            } else {
                assert!(fetched.is_err());
            }
        }
    }

    #[test]
    fn catalog_rejects_bad_primary_without_retry_and_two_failures_without_a_feed() {
        let mut calls = 0;
        let mut log = Diagnostics::default();
        let bad = catalog(0, &mut log, |_, _| {
            calls += 1;
            Ok(Some(br#"{"device":"other","schema":1,"packages":[]}"#.to_vec()))
        });
        assert!(bad.is_err());
        assert_eq!(calls, 1);
        let mut requests = Vec::new();
        let err = catalog(0, &mut log, |_, contents| {
            requests.push(contents);
            Err("private details".into())
        }).unwrap_err();
        log.record(err.as_ref(), "GitHub catalog unavailable");
        assert_eq!(requests, [false, true]);
        assert_eq!(log.lines.len(), 2);
        assert!(log.used_contents);
        assert_eq!(log.error, Some(ListError::Other));
        assert!(!format!("{log:?}").contains("private"));
    }

    #[test]
    fn force49_release_requires_every_verified_part() {
        // A package this app has never seen, listed with its image hashes.
        let mut list: Value = serde_json::from_str(include_str!("force49_catalog.json")).unwrap();
        list["packages"].as_array_mut().unwrap().truncate(1);
        list["packages"][0]["file"] = "TB371FC_R13_Force70.zip".into();
        list["packages"][0]["parts"][0] = "a".repeat(64).into();
        let bytes = &serde_json::to_vec(&list).unwrap();
        let row = &parse(&list).unwrap()[0];
        assert!(force_catalog::known(row).is_none());
        let mut r = release(row,bytes);
        let assets = r["assets"].as_array_mut().unwrap();
        assets.remove(0);
        for (i,h) in row["parts"].as_array().unwrap().iter().enumerate() {
            assets.push(json!({"name":format!("{}.{:03}",row["file"].as_str().unwrap(),i+1),
                "state":"uploaded","size":G.min(row["size"].as_u64().unwrap()-G*i as u64),
                "digest":format!("sha256:{}",h.as_str().unwrap())}));
        }
        let load = |release:&Value| collect(vec![],&json!([release]),|_,_,_|Ok(bytes.to_vec()));
        let feed = load(&r);
        assert_eq!(feed.items.len(),1);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(source(row,dir.path(),&Some(feed.tags),false),"GitHub");
        r["assets"][1]["digest"] = "sha256:bad".into();
        assert!(load(&r).items.is_empty());
        r["assets"].as_array_mut().unwrap().remove(1);
        assert!(load(&r).items.is_empty());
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
        let f = collect(Vec::new(), &json!([r.clone()]), |url, n, _| {
            assert_eq!(url, format!("{RELEASES}/new-firmware-2026/{MANIFEST}"));
            assert_eq!(n, bytes.len() as u64);
            Ok(bytes.clone())
        });
        assert_eq!(f.items, [p]);
        assert_eq!(f.tags.len(), 1);
        let mut invalid = bytes.clone();
        invalid[0] = b' ';
        assert!(collect(Vec::new(), &json!([r.clone()]), |_, _, _| Ok(
            invalid.clone()
        ))
        .items
        .is_empty());
        for i in 0..4 {
            let mut rr = r.clone();
            match i {
                0 => rr["assets"][0]["digest"] = Value::Null,
                1 => rr["draft"] = true.into(),
                2 => rr["prerelease"] = true.into(),
                _ => rr["assets"][0]["size"] = 3.into(),
            }
            assert!(
                collect(Vec::new(), &json!([rr]), |_, _, _| Ok(bytes.clone()))
                    .items
                    .is_empty()
            );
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
        let f = collect(vec![original.clone()], &json!([r]), |_, _, _| {
            Ok(bytes.clone())
        });
        assert_eq!(f.items, [original]);
    }

    #[test]
    fn single_zip_release_marks_only_verified_downloads() {
        let mut row = entry("whole.zip");
        row["_whole_asset"] = true.into();
        assert!(parse(&doc(vec![row.clone()])).unwrap()[0]["_whole_asset"].is_null());
        let bytes = serde_json::to_vec(&doc(vec![row.clone()])).unwrap();
        let mut r = release(&row, &bytes);
        r["assets"][0]["name"] = "whole.zip".into();
        let valid = collect(Vec::new(), &json!([r.clone()]), |_, _, _| Ok(bytes.clone()));
        assert_eq!(valid.items[0]["_whole_asset"], true);
        r["assets"][0]["size"] = 3.into();
        assert!(
            collect(Vec::new(), &json!([r]), |_, _, _| Ok(bytes.clone()))
                .items
                .is_empty()
        );
    }

    #[test]
    fn finds_manifests_past_ten_and_on_later_pages() {
        let row = entry("later.zip");
        let bytes = serde_json::to_vec(&doc(vec![row.clone()])).unwrap();
        let mut inventory = vec![Value::Null; RELEASE_PAGE_SIZE];
        for (index, item) in inventory.iter_mut().take(11).enumerate() {
            let mut r = release(&row, &bytes);
            r["tag_name"] = format!("release-{index}").into();
            r["assets"][0]["digest"] = Value::Null;
            *item = r;
        }
        let release = release(&row, &bytes);
        let remote = release_inventory(|page| match page {
            1 => Ok(inventory.clone()),
            2 => Ok(vec![release.clone()]),
            _ => unreachable!(),
        })
        .unwrap();
        let feed = collect(Vec::new(), &remote, |_, _, _| Ok(bytes.clone()));
        assert_eq!(feed.items, [row]);
    }

    #[test]
    fn conflicting_supplemental_packages_fail_closed() {
        let row = entry("same.zip");
        let mut other = entry("Same.zip");
        other["title"] = "Other package".into();
        let first = serde_json::to_vec(&doc(vec![row.clone()])).unwrap();
        let second = serde_json::to_vec(&doc(vec![other.clone()])).unwrap();
        let mut newer = release(&other, &second);
        newer["tag_name"] = "another-release".into();
        let feed = collect(
            Vec::new(),
            &json!([release(&row, &first), newer]),
            |url, _, _| {
                Ok(if url.contains("/another-release/") {
                    second.clone()
                } else {
                    first.clone()
                })
            },
        );
        assert!(feed.items.is_empty() && feed.tags.is_empty());
    }
}
