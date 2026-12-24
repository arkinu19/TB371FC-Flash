//! Display metadata has no authority over destination selection.
use super::*;
pub fn is_ksu(p: &Value) -> bool {
    kind(p) == "kernel_su"
        || p["variant"]
            .as_str()
            .is_some_and(|s| s.to_ascii_lowercase().starts_with("ksu"))
}
pub fn release_major(name: &str) -> Option<u64> {
    let lower = name.to_ascii_lowercase();
    let value = lower
        .split_once("optimized kernel v")
        .or_else(|| lower.split_once("optimized v"))?
        .1;
    let digits = value.split(|c: char| !c.is_ascii_digit()).next()?;
    let tail = &value[digits.len()..];
    if tail.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    digits.parse().ok().filter(|v| (1..=9999).contains(v))
}
pub fn version(p: &Value) -> Option<u64> {
    p["display_version"]
        .as_u64()
        .filter(|n| (1..=9999).contains(n))
        .or_else(|| release_major(releases::label(p, 1)))
}
/// The ROM a package leads to, as R12.2 = [12, 2]. The file names are fixed, the
/// titles are not. Of "R5 to R7" the later one counts.
pub fn rom(p: &Value) -> Vec<u64> {
    let read = |s: &str| {
        s.split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
            .filter_map(|word| {
                let number = word.trim_end_matches('.').strip_prefix('R')?;
                number.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>()
            })
            .max()
    };
    let name = p["file"].as_str().unwrap_or("");
    read(name.strip_suffix(".zip").unwrap_or(name))
        .or_else(|| read(releases::label(p, 1)))
        .unwrap_or_default()
}
pub fn inherit(p: &mut Value, official: &[Value]) {
    if version(p).is_some() || kind(p) != "kernel_edl" {
        return;
    }
    let mut versions = official
        .iter()
        .filter(|other| version(other).is_some() && kernel_edl::same_payload(p, other))
        .filter_map(version);
    let v = versions.next();
    if let Some(n) = v.filter(|n| versions.all(|v| v == *n)) {
        p["display_version"] = n.into();
    }
}
/// The two kinds of kernel a person chooses between.
pub const FAMILIES: [&str; 2] = ["NonRoot", "KernelSU-Next"];
pub fn title(p: &Value, lang: usize) -> String {
    named(p, lang, true)
}
/// The title below a heading that already names the kind.
pub fn version_title(p: &Value, lang: usize) -> String {
    named(p, lang, false)
}
fn named(p: &Value, lang: usize, family: bool) -> String {
    let old = releases::label(p, lang);
    if kind(p) != "kernel_edl" {
        return old.into();
    }
    let test = if p["_local_test"] == true {
        "[TEST] "
    } else {
        ""
    };
    let line = if family {
        format!("{} · ", FAMILIES[is_ksu(p) as usize])
    } else {
        String::new()
    };
    let stock = ["순정", "Stock", "純正", "原厂", "原廠", "Gốc", "Сток"];
    let optimized = [
        "최적화",
        "Optimized",
        "最適化",
        "优化",
        "最佳化",
        "Tối ưu",
        "Оптимизация",
    ];
    let l = lang.min(6);
    let suffix = if let Some(v) = version(p) {
        format!("V{v} · {}", optimized[l])
    } else if matches!(p["variant"].as_str(), Some("stock" | "ksu")) {
        stock[l].to_owned()
    } else if let Some(build) = kernel_edl::display_build(p) {
        format!("#{build}")
    } else {
        if old.contains('#') {
            return format!(
                "{test}{line}{}",
                p["kota_sha256"]
                    .as_str()
                    .and_then(|h| h.get(..10))
                    .unwrap_or("Kernel")
            );
        }
        return old.into();
    };
    let root = old
        .split_whitespace()
        .next()
        .filter(|s| {
            s.strip_prefix('R').is_some_and(|n| {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            })
        })
        .map(|s| format!(" · {s}"))
        .unwrap_or_default();
    format!("{test}{line}{suffix}{root}")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marketing_versions_and_families() {
        assert_eq!(
            release_major("Kernel OTA 72 · Optimized v15.2 (#105)"),
            Some(15)
        );
        assert_eq!(release_major("Kernel OTA 72"), None);
        assert_eq!(release_major("TB371FC OneUI9-Optimized Kernel v4"), Some(4));
        assert_eq!(release_major("Optimized Kernel V123.4"), Some(123));
        assert_eq!(release_major("Optimized Kernel v4beta"), None);
        for variant in ["nonroot", "ksunext"] {
            let mut p = serde_json::json!({"kind":"kernel_edl","variant":variant,"build":33,"title":"kernel #33","_local_test":true});
            assert_eq!(is_ksu(&p), variant == "ksunext");
            assert_eq!(version(&p), None);
            assert!(title(&p, 0).ends_with("#33"));
            for n in [1, 2, 3, 4, 9, 51] {
                p["display_version"] = n.into();
                for lang in 0..7 {
                    let caption = title(&p, lang);
                    let short = version_title(&p, lang);
                    assert!(short.starts_with(&format!("[TEST] V{n} ")), "{short}");
                    let family = FAMILIES[is_ksu(&p) as usize];
                    assert_eq!(caption, short.replace("] ", &format!("] {family} · ")));
                    assert!(
                        caption.starts_with("[TEST]")
                            && caption.contains(&format!("V{n}"))
                            && !caption.contains("#33")
                    );
                }
            }
        }
    }
}
