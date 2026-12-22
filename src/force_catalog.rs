use super::*;

// Pin the reviewed archive identity only. Images are obtained by the regular downloader.
fn entry() -> &'static Value {
    static ROW: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    ROW.get_or_init(|| {
        let doc: Value = serde_json::from_str(include_str!("force49_catalog.json")).unwrap();
        doc["packages"][0].clone()
    })
}

pub(super) fn allowed(p: &Value) -> bool {
    let row = entry();
    let reserved = p["file"] == row["file"]
        || p["parts"] == row["parts"]
        || p["root"] == row["root"]
        || p["programs"]
            .as_array()
            .is_some_and(|a| a.iter().any(|n| n == "rawprogram_force49.xml"));
    if kind(p) != "edl_force49" {
        return !reserved;
    }
    ["model", "file", "size", "root", "parts"]
        .iter()
        .all(|&k| p[k] == row[k])
        && p.get("programs").is_none()
        && p.get("boot_lun").is_none()
        && p.get("stock_routes").is_none()
}

pub(super) fn add_local(items: &mut Vec<Value>, dir: &Path) {
    let p = entry();
    if !items.iter().any(|i| i["file"] == p["file"])
        && matches!(
            releases::source(p, dir, &None, false),
            "로컬 ZIP" | "분할 파일"
        )
    {
        items.push(p.clone());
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
        let row = entry();
        assert_eq!(package_category(row), 4);
        assert_eq!(rom_programs(row), "rawprogram_force49.xml");
        for field in [
            "parts", "root", "size", "kind", "file", "programs", "boot_lun",
        ] {
            let mut bad = row.clone();
            bad[field] = "edl_update".into();
            assert!(!valid_profile(&bad));
        }
        let dir = tempfile::tempdir().unwrap();
        let mut list = Vec::new();
        add_local(&mut list, dir.path());
        assert!(list.is_empty());
        File::create(dir.path().join(row["file"].as_str().unwrap())).unwrap();
        add_local(&mut list, dir.path());
        add_local(&mut list, dir.path());
        assert_eq!(list, vec![row.clone()]);
    }
}
