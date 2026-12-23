use super::*;

// Pin the reviewed archive identities only. Images are obtained by the regular downloader.
// Same order as force_transfer::RELEASES, newest first.
pub(super) fn entries() -> &'static [Value] {
    static ROWS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        let doc: Value = serde_json::from_str(include_str!("force49_catalog.json")).unwrap();
        doc["packages"].as_array().unwrap().clone()
    })
}
// Position of the one pinned release this package is. Every identity field must match.
pub(super) fn release(p: &Value) -> Option<usize> {
    entries().iter().position(|row| {
        ["model", "file", "size", "root", "parts"]
            .iter()
            .all(|&k| p[k] == row[k])
    })
}

pub(super) fn allowed(p: &Value) -> bool {
    let reserved = entries()
        .iter()
        .any(|row| ["file", "parts", "root"].iter().any(|&k| p[k] == row[k]))
        || p["programs"]
            .as_array()
            .is_some_and(|a| a.iter().any(|n| n == "rawprogram_force49.xml"));
    if kind(p) != "edl_force49" {
        return !reserved;
    }
    release(p).is_some()
        && p.get("programs").is_none()
        && p.get("boot_lun").is_none()
        && p.get("stock_routes").is_none()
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

impl App {
    pub(super) fn open_force_list(&mut self) {
        self.clear_consent();
        self.sn = Default::default();
        self.link = None;
        self.tab = 3;
        self.force_list = true;
        self.catalog_page = 0;
        self.filter = 0;
        add_local(&mut self.items, Path::new(&self.dir));
        self.pick = self
            .items
            .iter()
            .position(|p| kind(p) == "edl_force49")
            .unwrap_or(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn force_identity_and_source() {
        assert_eq!(entries().len(), 2);
        for (i, row) in entries().iter().enumerate() {
            assert_eq!(package_category(row), 4);
            assert_eq!(rom_programs(row), "rawprogram_force49.xml");
            assert!(valid_profile(row));
            assert_eq!(release(row), Some(i));
            for field in [
                "parts", "root", "size", "kind", "file", "programs", "boot_lun",
            ] {
                let mut bad = row.clone();
                bad[field] = "edl_update".into();
                assert!(!valid_profile(&bad));
            }
            // Never mix the archive of one release with the identity of the other.
            for field in ["parts", "size", "file"] {
                let mut mixed = row.clone();
                mixed[field] = entries()[1 - i][field].clone();
                assert!(!valid_profile(&mixed) && release(&mixed).is_none());
            }
        }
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
