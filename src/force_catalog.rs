use super::*;

/// The folder and the file every force update package has.
const ROOT: &str = "tb371fc-force49";
const PROGRAM: &str = "rawprogram_force49.xml";

/// The two packages that were published before the list carried image hashes. They
/// keep the words of this app and can be used from this PC without a connection.
pub(super) fn entries() -> &'static [Value] {
    static ROWS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        let doc: Value = serde_json::from_str(include_str!("force49_catalog.json")).unwrap();
        doc["packages"].as_array().unwrap().clone()
    })
}
/// The entry above this package is. Every identity field must match.
pub(super) fn known(p: &Value) -> Option<&'static Value> {
    entries().iter().find(|row| {
        ["model", "kind", "file", "size", "root", "parts"]
            .iter()
            .all(|&k| p[k] == row[k])
    })
}
/// Where the image hashes of a package are: in its own list, else in this app.
pub(super) fn details(p: &Value) -> Option<&Value> {
    if p.get("images").is_some() || p.get("vbmeta_digest").is_some() {
        return Some(p);
    }
    known(p)
}

pub(super) fn allowed(p: &Value) -> bool {
    if kind(p) != "edl_force49" {
        return p["root"] != ROOT
            && !p["programs"].as_array().is_some_and(|a| a.iter().any(|n| n == PROGRAM));
    }
    p["root"] == ROOT
        && ["programs", "boot_lun", "stock_routes"].iter().all(|k| p.get(k).is_none())
        && force_transfer::release(p).is_ok()
}

pub(super) fn add_local(items: &mut Vec<Value>, dir: &Path) {
    for p in entries() {
        if !items.iter().any(|i| i["file"] == p["file"])
            && matches!(
                releases::source(p, dir, &None, false),
                "로컬 ZIP" | "분할 파일"
            )
        {
            items.push(p.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn any_complete_entry_is_listed() {
        assert_eq!(entries().len(), 2);
        for (i, row) in entries().iter().enumerate() {
            assert_eq!(package_category(row), 4);
            assert_eq!(rom_programs(row), PROGRAM);
            assert!(valid_profile(row));
            assert_eq!(known(row), Some(row));
            // A later release brings its own files and hashes.
            let mut new = row.clone();
            new["file"] = "TB371FC_R13_Force70.zip".into();
            new["parts"][0] = "a".repeat(64).into();
            new["titles"]["ko"] = "R13 + #70".into();
            assert!(valid_profile(&new) && known(&new).is_none());
            assert_eq!(presentation::rom(&new), [13]);
            assert_eq!(releases::label(&new, 0), "R13 + #70");
            // Without hashes only the two published ones are accepted, and only whole.
            let mut old = row.clone();
            for k in ["images", "vbmeta_digest"] {
                old.as_object_mut().unwrap().remove(k);
            }
            assert!(valid_profile(&old) && details(&old) == Some(row));
            for field in ["parts", "size", "file"] {
                let mut mixed = old.clone();
                mixed[field] = entries()[1 - i][field].clone();
                assert!(!valid_profile(&mixed) && known(&mixed).is_none());
            }
            for field in ["root", "kind", "programs", "boot_lun", "stock_routes", "images", "vbmeta_digest"] {
                let mut bad = row.clone();
                bad[field] = "edl_update".into();
                assert!(!valid_profile(&bad), "{field}");
            }
        }
        let other = serde_json::json!({"kind": "edl_update", "programs": [PROGRAM]});
        assert!(!allowed(&other));
    }
    #[test]
    fn local_packages_are_listed_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = Vec::new();
        add_local(&mut list, dir.path());
        assert!(list.is_empty());
        for row in entries() {
            File::create(dir.path().join(row["file"].as_str().unwrap())).unwrap();
        }
        add_local(&mut list, dir.path());
        add_local(&mut list, dir.path());
        assert_eq!(list, entries());
    }
}
