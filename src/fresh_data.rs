//! Gives a full install the whole storage of the tablet.
//! The packages carry a data area that was formatted for 45 GiB. The first start
//! keeps that size, so only a factory reset brought the rest. This sends a list
//! that clears the start of the data area instead. Android then formats the area
//! to its real size, which is what the factory reset did.
//! The package itself is not changed: the list lives in the folder of one run.
use super::*;
use std::borrow::Cow;

const LIST: &str = "rawprogram0.xml";
pub const NAME: &str = "fresh_rawprogram0.xml";
const ZEROS: &str = "fresh_userdata.bin";
const BLOCK: u64 = 4096;
/// The file system keeps its description in the first block and a copy in the second.
const BLOCKS: u64 = 2;

/// The same list without the data images, and None when it writes no formatted
/// data area. Only for a text that `guard` has already accepted.
fn cleared(text: &str, formatted: &dyn Fn(&str) -> bool) -> Result<Option<String>> {
    let mut data = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("<program") {
        let start = from + at;
        let end = start + text[start..].find('>').ok_or(guard::UNCLEAR)? + 1;
        from = end;
        let tag = &text[start..end];
        let get = |key| guard::value(tag, key);
        if get("label") != Some("userdata") || get("filename").is_none_or(str::is_empty) {
            continue;
        }
        let first: Option<u64> = get("start_sector").and_then(|v| v.parse().ok());
        let unit = get("physical_partition_number");
        let hidden = text[..start].rfind("<!--") > text[..start].rfind("-->");
        let whole = !hidden && tag.ends_with("/>") && get("file_sector_offset").is_none_or(|v| v == "0");
        let (Some(first), Some("0"), true) = (first, unit, whole) else {
            return Err(guard::UNCLEAR.into());
        };
        data.push((first, start..end, get("filename").unwrap()));
    }
    let Some((first, _, image)) = data.iter().min_by_key(|d| d.0) else {
        return Ok(None);
    };
    if !formatted(image) {
        return Ok(None);
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (i, (_, tag, _)) in data.iter().enumerate() {
        out += &text[from..tag.start];
        from = tag.end;
        // In the place of the first image, so that the order stays.
        if i == 0 {
            out += &format!(
                r#"<program SECTOR_SIZE_IN_BYTES="{BLOCK}" file_sector_offset="0" filename="{ZEROS}" label="userdata" num_partition_sectors="{BLOCKS}" partofsingleimage="false" physical_partition_number="0" readbackverify="false" start_sector="{first}" />"#
            );
        }
    }
    out += &text[from..];
    Ok(Some(out))
}

/// The start of an f2fs data area.
fn formatted(path: &Path) -> bool {
    let mut head = [0; 1028];
    File::open(path).is_ok_and(|mut f| f.read_exact(&mut head).is_ok())
        && head[1024..] == 0xF2F5_2010_u32.to_le_bytes()
}

fn made(p: &Value, image: &Path) -> Result<Option<String>> {
    // Everything else keeps the data of the tablet and must never come here.
    if package_category(p) != 0 {
        return Ok(None);
    }
    guard::programs(image, LIST)?;
    let text = fs::read_to_string(image.join(LIST))?;
    let Some(list) = cleared(&text, &|name| formatted(&image.join(name)))? else {
        return Ok(None);
    };
    // The loader looks among the images first.
    if [NAME, ZEROS].iter().any(|name| image.join(name).exists()) {
        return Err(guard::UNCLEAR.into());
    }
    guard::list(&list, &|name| fs::metadata(image.join(name)).ok().map(|m| m.len()))?;
    Ok(Some(list))
}

/// Puts the list and the zeros into the folder of this run.
pub fn prepare(p: &Value, image: &Path, work: &Path) -> Result<()> {
    let Some(list) = made(p, image)? else {
        return Ok(());
    };
    fs::write(work.join(ZEROS), [0; (BLOCK * BLOCKS) as usize])?;
    fs::write(work.join(NAME), list)?;
    diagnostics::event("fresh_data=on");
    Ok(())
}

/// What the loader is told to send.
pub fn names<'a>(names: &'a str, work: &Path) -> Cow<'a, str> {
    match names.strip_prefix(LIST) {
        Some(rest) if work.join(NAME).is_file() => format!("{NAME}{rest}").into(),
        _ => names.into(),
    }
}

/// Right before the transfer: both files are still what this package gives.
pub fn check(p: &Value, image: &Path, work: &Path) -> Result<()> {
    let list = fs::read(work.join(NAME)).ok();
    let zeros = fs::read(work.join(ZEROS)).ok();
    let same = match made(p, image)? {
        None => list.is_none(),
        Some(want) => {
            list == Some(want.into_bytes())
                && zeros.is_some_and(|z| z.len() as u64 == BLOCK * BLOCKS && z.iter().all(|b| *b == 0))
        }
    };
    same.then_some(()).ok_or_else(|| CHANGED_FILES.into())
}

#[cfg(test)]
mod tests;
