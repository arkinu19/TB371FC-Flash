//! Import the public, signed kernel OTA archives. No scripts from an archive are run.
use super::*;
pub const DOWNLOAD: &str =
    "https://github.com/arkinu19/TB371FC-OneUI9-Kernel-OTA/releases/download/";
const API: &str = "https://api.github.com/repos/arkinu19/TB371FC-OneUI9-Kernel-OTA/releases";
fn info(asset: &Value) -> Option<(&str, u64)> {
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let n = asset["size"].as_u64()?;
    (asset["state"] == "uploaded" && releases::sha_text(digest) && (1..=G).contains(&n))
        .then_some((digest, n))
}
fn packages(r: &Value, tag: &str, index: &str) -> Result<Vec<(String, Value)>> {
    kernel_edl::attach_index(&mut [], index)?;
    let mut items = Vec::new();
    let assets = r["assets"].as_array().ok_or("missing assets")?;
    for a in assets {
        let Some(name) = a["name"]
            .as_str()
            .filter(|n| n.ends_with(".kota") && releases::token(n, 120))
        else {
            continue;
        };
        let Some((digest, n)) = info(a) else { continue };
        if assets.iter().filter(|x| x["name"] == name).count() != 1 {
            continue;
        }
        let mut rows = kernel_edl::index_rows(index).filter(|v| v[7] == digest);
        let Some(row) = rows.next() else { continue };
        let family = row[1];
        if !matches!(family, "nonroot" | "ksunext" | "ksu" | "stock")
            || row[8].parse::<u64>()? != n
            || rows.any(|x| x[1] != family || x[2] != row[2] || x[8] != row[8])
        {
            continue;
        }
        let build = row[2].parse::<u32>()?;
        let root = format!("TB371FC-{family}-{}", &digest[..16]);
        let mut p = serde_json::json!({"kind":"kernel_edl","model":"TB371FC","root":root,"file":format!("{root}.zip"),"title":format!("Kernel · {family} · {tag}"),"variant":family,"size":n,"parts":[digest],"build":build,"kota_sha256":digest,"_kota":true,"_whole_asset":true});
        kernel_edl::attach_index(std::slice::from_mut(&mut p), index)?;
        if matches!(family, "nonroot" | "ksunext") {
            if let Some(v) = r["name"].as_str().and_then(presentation::release_major) {
                p["display_version"] = v.into();
            }
        }
        items.push((format!("kota:{tag}:{name}"), p));
    }
    Ok(items)
}
type Items = Vec<(String, Value)>;

pub fn fetch() -> Result<(Items, bool)> {
    let inventory = releases::release_inventory(|page| {
        let b = releases::blob(
            &format!("{API}?per_page=100&page={page}"),
            12 * 1024 * 1024,
            false,
            12,
        )?
        .ok_or("Kernel inventory unavailable")?;
        Ok(serde_json::from_slice(&b)?)
    })?;
    Ok(collect(&inventory, |url, n, hash| {
        releases::cached_manifest(url, n, hash, 8)
    }))
}

fn collect(
    inventory: &Value,
    load: impl Fn(&str, u64, &str) -> Result<Vec<u8>> + Sync,
) -> (Items, bool) {
    let mut result = Vec::new();
    let mut partial = false;
    let candidates = inventory
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let tag = releases::release_tag(r)?;
            let assets = r["assets"].as_array()?;
            if !assets
                .iter()
                .any(|a| a["name"].as_str().is_some_and(|s| s.ends_with(".kota")))
            {
                return None;
            }
            let mut indices = assets.iter().filter(|a| a["name"] == "kernel_manifest.kmi");
            let (hash, n) = info(indices.next()?)?;
            (n <= kernel_signature::MAX_INDEX_BYTES as u64 && indices.next().is_none()).then_some((r, tag, hash, n))
        })
        .collect::<Vec<_>>();
    // Keep inventory order and bound simultaneous downloads. Slow releases must
    // not silently exclude the rest of the inventory from the supplement cache.
    for batch in candidates.chunks(4) {
        thread::scope(|scope| {
            let load = &load;
            let tasks = batch
                .iter()
                .map(|&(r, tag, hash, n)| {
                    scope.spawn(move || {
                        let data =
                            load(&format!("{DOWNLOAD}{tag}/kernel_manifest.kmi"), n, hash).ok()?;
                        if data.len() as u64 != n || format!("{:x}", Sha256::digest(&data)) != hash
                        {
                            return None;
                        }
                        // Only signed, supported indices can supply installable packages.
                        // Unsupported legacy formats are not transient transport errors.
                        let items = std::str::from_utf8(&data)
                            .ok()
                            .and_then(|index| packages(r, tag, index).ok())
                            .unwrap_or_default();
                        Some(items)
                    })
                })
                .collect::<Vec<_>>();
            for task in tasks {
                match task.join() {
                    Ok(Some(mut items)) => result.append(&mut items),
                    _ => partial = true,
                }
            }
        });
    }
    if partial {
        return (result, true);
    }
    // Initial Optimized release had no version in its title. Only infer
    // the first edition if the next published release explicitly says V2.
    for family in ["nonroot", "ksunext"] {
        let mut by_date = result
            .iter_mut()
            .filter(|(_, p)| p["variant"] == family)
            .collect::<Vec<_>>();
        by_date.sort_by_key(|(tag, _)| {
            inventory
                .as_array()
                .unwrap()
                .iter()
                .find(|r| releases::release_tag(r) == tag.split(':').nth(1))
                .and_then(|r| r["published_at"].as_str())
                .unwrap_or("")
        });
        if by_date.len() >= 2
            && presentation::version(&by_date[0].1).is_none()
            && presentation::version(&by_date[1].1) == Some(2)
        {
            by_date[0].1["display_version"] = 1.into();
        }
    }
    (result, false)
}
pub fn append(feed: &mut releases::Feed, extra: Vec<(String, Value)>) {
    for (tag, p) in extra {
        let name = p["file"].as_str().unwrap();
        if feed.items.iter().any(|old| {
            old["file"]
                .as_str()
                .is_some_and(|f| f.eq_ignore_ascii_case(name))
        }) {
            continue;
        }
        if let Some(old) = feed
            .items
            .iter_mut()
            .find(|old| kind(old) == "kernel_edl" && kernel_edl::same_payload(&p, old))
        {
            presentation::inherit(old, std::slice::from_ref(&p));
            continue;
        }
        feed.tags.insert(name.into(), tag);
        feed.items.push(p);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local kernel-v4 release records outside the standalone Flash repository"]
    fn v4_published() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel-v4/release-v4-48-49");
        let release: Value =
            serde_json::from_slice(&fs::read(dir.join("public-final.json")).unwrap()).unwrap();
        let data = fs::read(dir.join("published/kernel_manifest.kmi")).unwrap();
        let (items, partial) = collect(&serde_json::json!([release]), |_, _, _| Ok(data.clone()));
        assert!(!partial);
        assert_eq!(items.len(), 2);
        let mut feed = releases::Feed::default();
        append(&mut feed, items);
        assert_eq!(feed.items.len(), 2);
        for (family, build) in [("ksunext", 48), ("nonroot", 49)] {
            let p = feed.items.iter().find(|p| p["variant"] == family).unwrap();
            assert_eq!(kernel_edl::display_build(p), Some(build));
            assert_eq!(presentation::version(p), Some(4));
            assert_eq!(kernel_edl::available(p).count(), 5);
            assert_eq!(
                feed.tags[p["file"].as_str().unwrap()],
                format!("kota:kernel-ota-8:TB371FC-{family}.kota")
            );
            for lang in 0..7 {
                assert!(presentation::title(p, lang).contains("V4"));
            }
        }
    }

    #[test]
    fn unavailable_manifest_preserves_other_builds_and_marks_partial() {
        let idx = include_str!("../profiles/kernel-ota-4.kmi");
        let row = kernel_edl::index_rows(idx).find(|r| r[7] != "-").unwrap();
        let release = |tag: &str| {
            serde_json::json!({
                "tag_name": tag, "draft": false, "prerelease": false, "name":"Future release",
                "assets":[
                    {"name":"kernel_manifest.kmi","state":"uploaded","size":idx.len(),
                     "digest":format!("sha256:{:x}", Sha256::digest(idx.as_bytes()))},
                    {"name":"TB371FC-test.kota","state":"uploaded","size":row[8].parse::<u64>().unwrap(),
                     "digest":format!("sha256:{}",row[7])}
                ]
            })
        };
        let inventory = serde_json::json!([release("missing"), release("available")]);
        let (items, partial) = collect(&inventory, |url, _, _| {
            if url.contains("/missing/") {
                Err("timeout".into())
            } else {
                Ok(idx.as_bytes().to_vec())
            }
        });
        assert!(partial);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "kota:available:TB371FC-test.kota");
        assert!(presentation::title(&items[0].1, 1).contains(&format!("#{}", row[2])));
        let (invalid, partial) = collect(&inventory, |_, _, _| Ok(vec![0; idx.len()]));
        assert!(partial && invalid.is_empty());
    }

    #[test]
    fn only_signed_assets() {
        let idx = include_str!("../profiles/kernel-ota-4.kmi");
        let row = idx
            .lines()
            .map(|l| l.split('|').collect::<Vec<_>>())
            .find(|r| r.len() == 9 && r[7] != "-")
            .unwrap();
        let mut r = serde_json::json!({"assets":[{"name":"TB371FC-test.kota","size":row[8].parse::<u64>().unwrap(),"digest":format!("sha256:{}",row[7]),"state":"uploaded"}]});
        assert_eq!(packages(&r, "test", idx).unwrap().len(), 1);
        assert!(packages(&r, "test", "bad signature").is_err());
        r["assets"][0]["digest"] = format!("sha256:{}", "0".repeat(64)).into();
        assert!(packages(&r, "test", idx).unwrap().is_empty());
    }
}

#[cfg(test)]
#[test]
#[ignore = "Downloads live public delta and signed KOTA packages; no USB or flashing"]
fn live_update_packages() {
    let f = releases::fetch().unwrap();
    let (tx, _rx) = mpsc::channel();
    let mut total = 0;
    for p in &f.items {
        let Some(tag) = f.tags.get(p["file"].as_str().unwrap()) else {
            continue;
        };
        if !tag.starts_with("ota:") && !tag.starts_with("kota:") {
            continue;
        }
        println!("{} {}", presentation::title(p, 0), tag);
        let dir = tempfile::tempdir().unwrap();
        let (_stage, root) =
            prepare(p, dir.path(), &tx, &download::Job::new(Some(tag.clone()))).unwrap();
        if p["_kota"] == true {
            kernel_edl::verify_images(p, &root.join("image")).unwrap();
            loader_workspace(p, &root, &tx, &Default::default()).unwrap();
        } else {
            delta::validate(&root.join("image")).unwrap();
        }
        total += 1;
    }
    assert!(total >= 5);
}

#[cfg(test)]
#[test]
#[ignore = "Reads the live public kernel list; no download, USB or flashing"]
fn live_kernel_list() {
    let f = releases::fetch().unwrap();
    for p in f.items.iter().filter(|p| package_category(p) == 2) {
        println!(
            "{} | {} | {} | #{:?} | {} | {:?}",
            presentation::title(p, 0),
            kind(p),
            p["variant"],
            kernel_edl::display_build(p),
            releases::label(p, 1),
            kernel_edl::available(p).collect::<Vec<_>>()
        );
    }
}

/// Every force update comes from a release, none from the list in this app.
#[cfg(test)]
#[test]
#[ignore = "Reads the live public release list; no download, USB or flashing"]
fn live_force_list() {
    let f = releases::fetch().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let rows: Vec<_> = f.items.iter().filter(|p| package_category(p) == 4).collect();
    for p in &rows {
        assert!(force_transfer::release(p).is_ok());
        let from = releases::source(p, empty.path(), &Some(f.tags.clone()), false);
        assert_eq!(from, "GitHub");
        println!("{} | {} | {:?}", presentation::title(p, 0), f.tags[p["file"].as_str().unwrap()], presentation::rom(p));
    }
    for known in force_catalog::entries() {
        assert!(rows.iter().any(|p| p["file"] == known["file"]));
    }
}

/// The kernel install that stopped on a real PC, up to the point before 9008.
#[cfg(test)]
#[test]
#[ignore = "Downloads the newest public kernels; no USB or flashing"]
fn live_kernels_pass_the_check_in_a_deep_folder() {
    let f = releases::fetch().unwrap();
    let kernels = || f.items.iter().filter(|p| p["_kota"] == true);
    let newest = kernels().filter_map(presentation::version).max();
    let dir = tempfile::tempdir().unwrap();
    let deep = dir.path().join("d".repeat(120));
    std::fs::create_dir(&deep).unwrap();
    let (tx, _rx) = mpsc::channel();
    let mut done = 0;
    for p in kernels().filter(|p| presentation::version(p) == newest) {
        let tag = f.tags.get(p["file"].as_str().unwrap()).cloned();
        let (_stage, root) = prepare(p, &deep, &tx, &download::Job::new(tag)).unwrap();
        assert!(root.to_str().unwrap().len() > 228);
        loader_workspace(p, &root, &tx, &Default::default()).unwrap();
        assert!(prepared::valid(p, &root));
        done += 1;
    }
    assert_eq!(done, 2);
}
