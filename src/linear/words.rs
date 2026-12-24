//! Screen text added in 2.0. `flow.txt` has one row per text:
//! key|Korean|English|Japanese|Simplified Chinese|Traditional Chinese|Vietnamese|Russian
use std::{collections::HashMap, sync::OnceLock};

const DATA: &str = include_str!("flow.txt");

fn table() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static TABLE: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        DATA.lines()
            .map(|line| line.trim_end_matches('\r'))
            .filter(|line| line.starts_with('@'))
            .map(|line| {
                let mut cells = line.split('|');
                (cells.next().unwrap(), cells.collect())
            })
            .collect()
    })
}

/// Languages added through an external file fall back to English.
pub(crate) fn w(lang: usize, key: &'static str) -> &'static str {
    table()
        .get(key)
        .and_then(|row| row.get(if lang < 7 { lang } else { 1 }).copied())
        .unwrap_or(key)
}

/// Fill each `{}` in order.
pub(crate) fn f(lang: usize, key: &'static str, values: &[&str]) -> String {
    let mut rest = w(lang, key);
    let mut out = String::new();
    for value in values {
        let Some((before, after)) = rest.split_once("{}") else {
            break;
        };
        out.push_str(before);
        out.push_str(value);
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const SOURCES: [&str; 8] = [
        include_str!("../linear.rs"),
        include_str!("flow.rs"),
        include_str!("steps.rs"),
        include_str!("guide.rs"),
        include_str!("dialogs.rs"),
        include_str!("copy.rs"),
        include_str!("../backup.rs"),
        include_str!("../manual_port.rs"),
    ];

    #[test]
    fn every_screen_text_has_seven_languages() {
        let mut wanted = BTreeSet::new();
        for source in SOURCES {
            for part in source.split("\"@").skip(1) {
                wanted.insert(format!("@{}", part.split('"').next().unwrap()));
            }
        }
        let hangul = |c: char| ('\u{ac00}'..='\u{d7a3}').contains(&c);
        let missing: Vec<_> = wanted
            .iter()
            .filter(|key| !table().contains_key(key.as_str()))
            .cloned()
            .collect();
        assert!(missing.is_empty(), "missing {}: {}", missing.len(), missing.join(" "));
        for (key, row) in table() {
            assert_eq!(row.len(), 7, "{key}");
            for (i, cell) in row.iter().enumerate() {
                assert!(!cell.trim().is_empty(), "{key} {i}");
                assert_eq!(
                    cell.matches("{}").count(),
                    row[0].matches("{}").count(),
                    "{key} {i}"
                );
                assert!(i == 0 || !cell.chars().any(hangul), "{key} {i}");
            }
        }
        let rows = DATA.lines().filter(|l| l.starts_with('@')).count();
        assert_eq!(rows, table().len(), "a key is used twice");
        let unused: Vec<_> = table()
            .keys()
            .filter(|key| !wanted.contains(**key))
            .collect();
        assert!(unused.is_empty(), "unused {unused:?}");
    }

    #[test]
    fn missing_text_shows_its_key() {
        assert_eq!(f(0, "no {} such {}", &["1", "2"]), "no 1 such 2");
        assert_eq!(w(9, "none"), "none");
    }
}
