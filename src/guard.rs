//! Stops a package before it can write what makes this one tablet itself.
//! These areas hold factory keys, the serial, radio calibration and lock state.
//! They exist only once, so no package may replace them.
use super::*;

/// Unit, first sector and sectors on every TB371FC. `rawdump` is called
/// `proinfo` in some partition tables.
const OWN: [(&str, u64, u64, u64); 15] = [
    ("ssd", 0, 6, 2),
    ("persist", 0, 8, 8192),
    ("keystore", 0, 8456, 128),
    ("proinfo", 0, 3275304, 32768),
    ("rawdump", 0, 3275304, 32768),
    ("devinfo", 4, 341742, 1),
    ("dip", 4, 341743, 256),
    ("storsec", 4, 360561, 32),
    ("uefivarstore", 4, 360593, 128),
    ("secdata", 4, 360721, 7),
    ("vm-keystore", 4, 360728, 32),
    ("modemst1", 5, 32, 512),
    ("modemst2", 5, 544, 512),
    ("fsg", 5, 1056, 512),
    ("fsc", 5, 1568, 32),
];
pub const OWN_AREA: &str = "이 패키지는 태블릿의 보안 키나 고유 정보가 있는 영역에 쓰려고 해서 멈췄습니다. 아무것도 쓰지 않았습니다.";
pub const UNCLEAR: &str =
    "패키지의 쓰기 목록을 확인할 수 없어 멈췄습니다. 아무것도 쓰지 않았습니다.";

type Tag<'a> = (String, Vec<(String, &'a str)>);

/// Every tag, also those inside comments: the loader may read them differently.
/// Anything this cannot read clearly is None.
fn tags(text: &str) -> Option<Vec<Tag<'_>>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(inside) = rest.strip_prefix("!--") {
            rest = inside;
            continue;
        }
        if rest.starts_with(['?', '/']) {
            rest = &rest[rest.find('>')? + 1..];
            continue;
        }
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
        let name = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        let mut values: Vec<(String, &str)> = Vec::new();
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix("/>").or_else(|| rest.strip_prefix('>')) {
                rest = after;
                break;
            }
            let (key, after) = rest.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if key.is_empty() || !key.chars().all(word) || values.iter().any(|v| v.0 == key) {
                return None;
            }
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, after) = after[1..].split_once(quote)?;
            if value.contains(['&', '<', '>']) {
                return None;
            }
            values.push((key, value));
            rest = after;
        }
        out.push((name, values));
    }
    Some(out)
}

/// One value of a single tag.
pub fn value<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let (_, values) = tags(tag)?.pop()?;
    values.into_iter().find(|v| v.0 == key).map(|v| v.1)
}

/// The protected area a list would write, or None when it leaves them alone.
/// `size` gives the length of an image that the list does not state.
fn touched(
    text: &str,
    size: &dyn Fn(&str) -> Option<u64>,
) -> std::result::Result<Option<&'static str>, ()> {
    for (name, values) in tags(text).ok_or(())? {
        let get = |key: &str| values.iter().find(|v| v.0 == key).map(|v| v.1);
        let number = |key: &str| get(key).and_then(|v| v.trim().parse::<u64>().ok()).ok_or(());
        let file = get("filename").unwrap_or("");
        let count = match name.as_str() {
            "data" | "patches" | "read" => continue,
            // An entry without a file only names the partition.
            "program" if file.is_empty() => continue,
            "program" => match number("num_partition_sectors")? {
                0 if get("sparse") == Some("false") => size(file).ok_or(())?.div_ceil(4096),
                0 => return Err(()),
                n => n,
            },
            // Patches of an image file stay on the PC.
            "patch" if !file.is_empty() && !file.trim().eq_ignore_ascii_case("DISK") => continue,
            "patch" => {
                let bytes = number("byte_offset")?.checked_add(number("size_in_bytes")?);
                bytes.ok_or(())?.div_ceil(4096)
            }
            // Erasing or changing the drive has no place in a package.
            _ => return Err(()),
        };
        let label = get("label").unwrap_or("").trim().to_ascii_lowercase();
        let base = label
            .strip_suffix("_a")
            .or_else(|| label.strip_suffix("_b"))
            .unwrap_or(&label);
        if let Some(own) = OWN.iter().find(|o| o.0 == base) {
            return Ok(Some(own.0));
        }
        let unit = number("physical_partition_number")?;
        let start = get("start_sector").ok_or(())?.trim();
        // The spare partition table is counted from the end of the unit.
        if let Some(back) = start.strip_prefix("NUM_DISK_SECTORS-") {
            let back: u64 = back.trim_end_matches('.').parse().map_err(|_| ())?;
            if back == 0 || back > 5 || count > back {
                return Err(());
            }
            continue;
        }
        let start: u64 = start.parse().map_err(|_| ())?;
        let end = start.checked_add(count).ok_or(())?;
        let hit = |o: &&(&str, u64, u64, u64)| o.1 == unit && start < o.2 + o.3 && o.2 < end;
        if let Some(own) = OWN.iter().find(hit) {
            return Ok(Some(own.0));
        }
    }
    Ok(None)
}

/// Check a list that is about to be sent.
pub fn list(text: &str, size: &dyn Fn(&str) -> Option<u64>) -> Result<()> {
    match touched(text, size) {
        Ok(None) => Ok(()),
        Ok(Some(own)) => {
            diagnostics::event(&format!("guard_refused={own}"));
            Err(format!("{OWN_AREA} · {own}").into())
        }
        Err(()) => {
            diagnostics::event("guard_unclear=true");
            Err(UNCLEAR.into())
        }
    }
}
fn file(image: &Path, name: &str) -> Result<()> {
    let bytes = fs::read(image.join(name))?;
    let text = String::from_utf8(bytes).map_err(|_| UNCLEAR)?;
    let size = |f: &str| fs::metadata(image.join(f)).ok().map(|m| m.len());
    list(&text, &size).map_err(|e| format!("{e} · {name}").into())
}
/// Check the lists of one transfer, right before it starts.
pub fn programs(image: &Path, names: &str) -> Result<()> {
    names.split(',').try_for_each(|name| file(image, name))
}
/// Check every list of a prepared package while the tablet is still untouched.
pub fn package(image: &Path) -> Result<()> {
    for entry in fs::read_dir(image)? {
        let name = entry?.file_name().into_string().map_err(|_| UNCLEAR)?;
        if name.to_ascii_lowercase().ends_with(".xml") {
            file(image, &name)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, file: &str, unit: u64, start: &str, n: u64) -> String {
        format!(
            r#"<?xml version="1.0" ?><data><program filename="{file}" label="{label}" num_partition_sectors="{n}" physical_partition_number="{unit}" sparse="false" start_sector="{start}"/></data>"#
        )
    }
    fn look(text: &str) -> std::result::Result<Option<&'static str>, ()> {
        touched(text, &|f| (f == "large.img").then_some(40 << 20))
    }

    #[test]
    fn protected_areas_are_refused_by_name_and_by_place() {
        for (name, unit, start, n) in OWN {
            assert_eq!(look(&row(name, "a.img", unit, &start.to_string(), n)), Ok(Some(name)));
            // Another name does not hide the place, and another place not the name.
            assert!(look(&row("super", "a.img", unit, &start.to_string(), 1)).unwrap().is_some());
            let last = (start + n - 1).to_string();
            assert!(look(&row("super", "a.img", unit, &last, 1)).unwrap().is_some());
            assert_eq!(look(&row(name, "a.img", 2, "900000", 1)), Ok(Some(name)));
            // Only naming the partition writes nothing.
            assert_eq!(look(&row(name, "", unit, &start.to_string(), n)), Ok(None));
        }
        assert_eq!(look(&row("PERSIST", "a.img", 0, "8", 8192)), Ok(Some("persist")));
        assert_eq!(look(&row("PrimaryGPT", "a.img", 0, "0", 9)), Ok(Some("ssd")));
        // No stated length: the image decides.
        assert_eq!(look(&row("PrimaryGPT", "large.img", 0, "0", 0)), Ok(Some("ssd")));
        let hidden = row("persist", "a.img", 0, "8", 8192).replace("<program", "<!-- <program");
        assert_eq!(look(&hidden), Ok(Some("persist")));
        let patch = r#"<patches><patch byte_offset="0" filename="DISK" physical_partition_number="4" size_in_bytes="4" start_sector="341742" value="0"/></patches>"#;
        assert_eq!(look(patch), Ok(Some("devinfo")));
        let far = patch.replace("341742", "341740").replace("byte_offset=\"0\"", "byte_offset=\"8192\"");
        assert_eq!(look(&far), Ok(Some("devinfo")));
        assert_eq!(look(&patch.replace("DISK", "gpt_main4.bin")), Ok(None));
    }
    #[test]
    fn neighbours_and_partition_tables_are_allowed() {
        for (name, unit, start, n) in [
            ("PrimaryGPT", 0, "0", 6),
            ("BackupGPT", 0, "NUM_DISK_SECTORS-5.", 5),
            ("misc", 0, "8200", 256),
            ("frp", 0, "8584", 128),
            ("super", 0, "8712", 3145728),
            ("userdata", 0, "3308072", 27385299),
            ("logfs", 4, "342129", 2048),
        ] {
            assert_eq!(look(&row(name, "a.img", unit, start, n)), Ok(None), "{name}");
        }
    }
    #[test]
    fn unclear_lists_are_refused() {
        let good = row("super", "a.img", 0, "8712", 8);
        assert_eq!(look(&good), Ok(None));
        for bad in [
            good.replace("<program", "<erase"),
            good.replace("8712", "0x8"),
            good.replace("8712", "NUM_DISK_SECTORS-9000."),
            good.replace("8712", "18446744073709551615"),
            good.replace("label=", "start_sector=\"9000\" label="),
            good.replace("label=\"super\"", "label=\"&#112;ersist\""),
            good.replace("label=\"super\"", "label=super"),
            good.replace("start_sector=\"8712\"", ""),
            good.replace("physical_partition_number=\"0\"", ""),
            good.replace("=\"8\"", "=\"0\""),
            good.replace("/></data>", ""),
        ] {
            assert_eq!(look(&bad), Err(()), "{bad}");
        }
    }
    #[test]
    fn a_package_stops_before_the_tablet_is_used() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("rawprogram0.xml"), row("super", "a.img", 0, "8712", 8)).unwrap();
        package(dir.path()).unwrap();
        programs(dir.path(), "rawprogram0.xml").unwrap();
        let name = "rawprogram4.xml";
        fs::write(dir.path().join(name), row("devinfo", "a.img", 4, "341742", 1)).unwrap();
        let expected = format!("{OWN_AREA} · devinfo · {name}");
        assert_eq!(package(dir.path()).unwrap_err().to_string(), expected);
        let both = programs(dir.path(), "rawprogram0.xml,rawprogram4.xml");
        assert_eq!(both.unwrap_err().to_string(), expected);
        assert!(programs(dir.path(), "missing.xml").is_err());
        // The real preparation runs it too, before any connection.
        fs::create_dir(dir.path().join("image")).unwrap();
        fs::copy(dir.path().join(name), dir.path().join("image").join(name)).unwrap();
        let p = serde_json::json!({"kind": "edl_update"});
        let (tx, _rx) = mpsc::channel();
        let stopped = loader_workspace(&p, dir.path(), &tx, &Default::default());
        assert_eq!(stopped.err().unwrap().to_string(), expected);
    }
    #[test]
    fn the_reason_is_shown_in_every_language() {
        let table = Languages::parse(include_str!("languages.txt")).unwrap();
        for lang in 1..7 {
            for text in [OWN_AREA, UNCLEAR] {
                let shown = table.translate(lang, &format!("{text} · persist"));
                assert!(!shown.chars().any(|c| ('가'..='힣').contains(&c)), "{shown}");
            }
        }
    }
    /// One folder per published package with its XML files, and the untouched
    /// stock list `orig0.xml`, which writes persist.
    #[test]
    #[ignore = "requires TB371FC_QA_XML with the lists of the published packages"]
    fn published_packages_pass_and_the_stock_list_does_not() {
        let root = PathBuf::from(std::env::var_os("TB371FC_QA_XML").unwrap());
        let sent = |n: &str| {
            let core = n.trim_end_matches(".xml");
            let tail = core.strip_prefix("rawprogram").or_else(|| core.strip_prefix("patch"));
            tail.is_some_and(|t| {
                matches!(t, "0" | "1" | "2" | "3" | "4" | "5")
                    || (t.starts_with('_') && !t.starts_with("_unsparse"))
            })
        };
        let mut seen = 0;
        for folder in fs::read_dir(root.join("xml")).unwrap() {
            let folder = folder.unwrap().path();
            for entry in fs::read_dir(&folder).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                if sent(&name) {
                    programs(&folder, &name).unwrap_or_else(|e| panic!("{folder:?} {e}"));
                    seen += 1;
                }
            }
        }
        println!("{seen} lists passed");
        assert!(seen > 60);
        let stock = programs(&root, "orig0.xml").unwrap_err().to_string();
        assert!(stock.contains("persist"), "{stock}");
    }
}
