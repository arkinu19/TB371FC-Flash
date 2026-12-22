//! Package format and device boundaries. Versioned release data is supplied by the feed.
use super::*;

pub(crate) fn package_category(p: &Value) -> usize {
    match kind(p) {
        "edl_force49" => 4,
        "stock_kernel" | "kernel_su" | "kernel_edl" => 2,
        k if k.ends_with("_full") => 0,
        _ => 1,
    }
}

pub(crate) fn valid_kind(k: &str) -> bool {
    matches!(
        k,
        "oneui_full"
            | "zui_full"
            | "edl_full"
            | "edl_update"
            | "edl_force49"
            | "edl_delta"
            | "kernel_su"
            | "stock_kernel"
            | "kernel_edl"
    ) || legacy_lun().iter().any(|i| i["kind"] == k)
        || (k
            .strip_suffix("_update")
            .or_else(|| k.strip_suffix("_delta"))
            .and_then(|s| s.strip_prefix('r'))
            .is_some_and(|s| {
                s.len() <= 32
                    && s.starts_with(|c: char| c.is_ascii_digit())
                    && s.bytes().all(|b| b.is_ascii_digit() || b == b'_')
            }))
}
pub(super) fn raw_name(s: &str) -> bool {
    s.len() <= 110
        && s.starts_with("rawprogram")
        && s.ends_with(".xml")
        && s[..s.len() - 4]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn update_name(s: &str) -> bool {
    if !raw_name(s) {
        return false;
    }
    let tail = s[10..s.len() - 4]
        .trim_start_matches(['_', '-'])
        .to_ascii_lowercase();
    !tail.bytes().all(|c| c.is_ascii_digit())
        && !["stock", "kernel", "ksu"]
            .iter()
            .any(|q| tail.starts_with(q))
}
pub(crate) fn valid_profile(p: &Value) -> bool {
    let k = kind(p);
    if !force_catalog::allowed(p) {
        return false;
    }
    if k == "oneui_full" && p.get("boot_lun").is_none() && legacy_lun().is_empty() {
        return false;
    }
    if k == "stock_kernel" && !stock_kernel::available(p) {
        return false;
    }
    if let Some(routes) = p.get("stock_routes") {
        if k != "stock_kernel" || !stock_kernel::valid_routes(routes) {
            return false;
        }
    }
    if let Some(lun) = p.get("boot_lun") {
        if !matches!(k, "oneui_full" | "edl_full") || lun.as_u64() != Some(1) {
            return false;
        }
    }
    if let Some(names) = p.get("programs") {
        if k != "edl_update" {
            return false;
        }
        let Some(names) = names.as_array() else {
            return false;
        };
        return matches!(names.len(), 1 | 2)
            && names[0].as_str().is_some_and(update_name)
            && (names.len() == 1 || names[1] == "patch4.xml");
    }
    k != "edl_update"
}

pub(crate) fn rom_programs(p: &Value) -> String {
    let k = kind(p);
    if !valid_kind(k) || !valid_profile(p) {
        return String::new();
    }
    match k {
        "edl_force49" => "rawprogram_force49.xml".into(),
        "kernel_su" => "rawprogram_ksu.xml".into(),
        "stock_kernel" => stock_kernel::programs(p),
        "kernel_edl" => String::new(),
        "edl_delta" => "bases_manifest.json".into(),
        "edl_update" => p["programs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(","),
        _ if package_category(p) == 0 => ["rawprogram", "patch"]
            .into_iter()
            .flat_map(|s| (0..6).map(move |n| format!("{s}{n}.xml")))
            .collect::<Vec<_>>()
            .join(","),
        _ => format!("rawprogram_{k}.xml,patch4.xml"),
    }
}

// Compatibility for packages published before boot_lun existed. Every specified
// field must match. Never infer a boot partition switch from a release title.
pub(super) fn compatibility(name: &str) -> Value {
    #[cfg(test)]
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("profiles");
    #[cfg(not(test))]
    let path = home().join("profiles");
    std::fs::read(path.join(name))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn legacy_lun() -> &'static [Value] {
    static ROWS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        let data = compatibility("legacy-boot-lun.json");
        data.as_array()
            .filter(|rows| {
                rows.iter().all(|r| {
                    r["kind"].as_str().is_some_and(|k| {
                        k.starts_with("oneui_")
                            && k.ends_with("_full")
                            && (k != "oneui_full"
                                || (r["file"].is_string()
                                    && r["parts"].as_array().is_some_and(|a| {
                                        !a.is_empty()
                                            && a.iter()
                                                .all(|v| v.as_str().is_some_and(releases::sha_text))
                                    })))
                    })
                })
            })
            .cloned()
            .unwrap_or_default()
    })
}
pub(crate) fn set_boot_lun_one(p: &Value) -> bool {
    p["model"] == "TB371FC"
        && valid_profile(p)
        && (p["boot_lun"] == 1
            || legacy_lun().iter().any(|i| {
                i.as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, value)| p[key] == *value)
            }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn future_packages() {
        let mut p = json!({"kind":"edl_full","model":"TB371FC","boot_lun":1});
        assert!(valid_profile(&p) && set_boot_lun_one(&p));
        assert_eq!(package_category(&p), 0);
        assert_eq!(rom_programs(&p).split(',').count(), 12);
        p["kind"] = "edl_delta".into();
        assert!(!valid_profile(&p) && !set_boot_lun_one(&p));
        let mut u = json!({"kind":"edl_update","programs":["rawprogram_future.xml","patch4.xml"]});
        assert_eq!(package_category(&u), 1);
        assert_eq!(rom_programs(&u), "rawprogram_future.xml,patch4.xml");
        for bad in [
            "rawprogram0.xml",
            "rawprogram_kernel_a.xml",
            "rawprogram_stock.xml",
            "rawprogram_ksu.xml",
            "../rawprogram.xml",
            "rawprogram.xml,--reset",
            "rawprogram:foo.xml",
            "rawprogram/abc.xml",
        ] {
            u["programs"][0] = bad.into();
            assert!(!valid_profile(&u));
        }
        assert_eq!(
            rom_programs(&json!({"kind":"r99_8_delta"})),
            "rawprogram_r99_8_delta.xml,patch4.xml"
        );
        assert_eq!(package_category(&json!({"kind":"kernel_edl"})), 2);
    }
}
