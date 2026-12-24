//! TB371FC live GPT and logical partition checks for the full R12 installer.
use sha2::{Digest, Sha256};
use std::collections::HashMap;

type Check = Result<(), String>;
// First sector, length and slot flags of each named partition.
pub(super) type Parts = HashMap<String, (u64, u64, u8)>;

// Offsets are fixed or bounded by the validated GPT count. GPT uses 4096-byte
// sectors; LP linear extents use 512-byte sectors.
pub(super) fn u32_at(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(b[p..p + 4].try_into().unwrap())
}

pub(super) fn u64_at(b: &[u8], p: usize) -> u64 {
    u64::from_le_bytes(b[p..p + 8].try_into().unwrap())
}

pub(super) fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

const TARGETS: [(&str, u8, u64, u64); 6] = [
    ("super", 0, 8712, 3145728),
    ("recovery_a", 0, 3154440, 25600),
    ("vbmeta_system_a", 0, 3205640, 16),
    ("boot_a", 4, 130566, 24576),
    ("vbmeta_a", 4, 155450, 16),
    ("dtbo_a", 4, 155466, 6144),
];

pub(super) fn table(data: &[u8], lun: u8) -> Result<Parts, String> {
    if data.len() != 6 * 4096 {
        return Err("GPT read length".into());
    }
    let mut h = data[4096..4188].to_vec();
    let checksum = u32_at(&h, 16);
    h[16..20].fill(0);
    if crc32(&h) != checksum {
        return Err("GPT header CRC".into());
    }
    let last = u64_at(&h, 48);
    let count = u32_at(&h, 80);
    if &h[..8] != b"EFI PART"
        || u32_at(&h, 8) != 65536
        || u32_at(&h, 12) != 92
        || u32_at(&h, 20) != 0
        || u64_at(&h, 24) != 1
        || u64_at(&h, 40) != 6
        || last < 6
        || last.checked_add(5) != Some(u64_at(&h, 32))
        || h[56..72] == [0; 16]
        || u64_at(&h, 72) != 2
        || !matches!(count, 32 | 64 | 96 | 128)
        || u32_at(&h, 84) != 128
    {
        return Err("Unsupported GPT header".into());
    }
    let entries = &data[8192..8192 + count as usize * 128];
    if crc32(entries) != u32_at(&h, 88) {
        return Err("GPT entries CRC".into());
    }
    let mut parts = HashMap::new();
    let mut ranges = Vec::new();
    for entry in entries.chunks_exact(128) {
        if entry[..16] == [0; 16] {
            continue;
        }
        let raw: Vec<_> = entry[56..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let decoded = String::from_utf16(&raw).map_err(|_| "GPT label encoding")?;
        let name = decoded.trim_end_matches('\0');
        let start = u64_at(entry, 32);
        let end = u64_at(entry, 40);
        if name.is_empty()
            || name.contains('\0')
            || start < 6
            || end < start
            || end > last
            || parts
                .insert(name.to_owned(), (start, end - start + 1, entry[54]))
                .is_some()
        {
            return Err("Invalid or duplicate GPT partition".into());
        }
        ranges.push((start, end));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 >= pair[1].0) {
        return Err("Overlapping GPT partitions".into());
    }
    for (name, unit, start, size) in TARGETS {
        let actual = parts.get(name).map(|&(s, n, _)| (s, n));
        if actual != (unit == lun).then_some((start, size)) {
            return Err(format!("Unexpected GPT layout: LUN {lun} {name}"));
        }
    }
    Ok(parts)
}

fn gpt(data: &[u8], lun: u8) -> Check {
    let parts = table(data, lun)?;
    // slot_mark adds a missing success flag after the write. An exhausted slot
    // is still refused because Android could not have started from it.
    if lun == 4
        && (!matches!(parts.get("boot_a"), Some((_, _, f)) if f & 0x84 == 4)
            || !matches!(parts.get("boot_b"), Some((_, _, f)) if f & 4 == 0))
    {
        return Err("Require bootable active boot_a and inactive boot_b".into());
    }
    Ok(())
}

/// Slot flags of boot_a and boot_b on a fully validated TB371FC LUN 4 table.
pub(super) fn boot_flags(data: &[u8]) -> Result<(u8, u8), String> {
    let parts = table(data, 4)?;
    match (parts.get("boot_a"), parts.get("boot_b")) {
        (Some(a), Some(b)) => Ok((a.2, b.2)),
        _ => Err("Missing boot slots".into()),
    }
}

fn digest(blob: &[u8], pos: usize) -> [u8; 32] {
    Sha256::new()
        .chain_update(&blob[..pos])
        .chain_update([0; 32])
        .chain_update(&blob[pos + 32..])
        .finalize()
        .into()
}

fn name_is(raw: &[u8], name: &str) -> bool {
    raw.starts_with(name.as_bytes()) && raw[name.len()..].iter().all(|&x| x == 0)
}

pub(super) fn logical(data: &[u8]) -> Check {
    if data.len() != 99 * 4096 {
        return Err("LP read length".into());
    }
    let geom = &data[4096..4148];
    if geom != &data[8192..8244]
        || u32_at(geom, 0) != 0x616c4467
        || u32_at(geom, 4) != 52
        || u32_at(geom, 40) != 65536
        || u32_at(geom, 44) != 3
        || u32_at(geom, 48) != 4096
        || digest(geom, 8) != geom[8..40]
    {
        return Err("LP geometry".into());
    }
    let h = &data[12288..12544];
    let t = &data[12544..12544 + 592];
    if u32_at(h, 0) != 0x414c5030
        || u32_at(h, 4) != 0x0002000a
        || u32_at(h, 8) != 256
        || u32_at(h, 44) != 592
        || h[128] != 1
        || h[129..].iter().any(|&x| x != 0)
        || digest(h, 12) != h[12..44]
        || Sha256::digest(t)[..] != h[48..80]
    {
        return Err("LP header or checksum".into());
    }
    for slot in 1..6 {
        let p = 12288 + slot * 65536;
        if data[p..p + 848] != data[12288..12288 + 848] {
            return Err("LP metadata copies differ".into());
        }
    }
    for (i, expected) in [0, 6, 52, 312, 3, 24, 384, 3, 48, 528, 1, 64]
        .into_iter()
        .enumerate()
    {
        if u32_at(h, 80 + i * 4) != expected {
            return Err("LP descriptor".into());
        }
    }
    let dev = &t[528..];
    if u64_at(dev, 0) != 2048
        || u32_at(dev, 8) != 1048576
        || u32_at(dev, 12) != 0
        || u64_at(dev, 16) != 12884901888
        || !name_is(&dev[24..60], "super")
        || u32_at(dev, 60) != 0
    {
        return Err("LP super device".into());
    }
    for (group, (name, limit)) in t[384..528].chunks_exact(48).zip([
        ("default", 0),
        ("qti_dynamic_partitions_a", 12876513280),
        ("qti_dynamic_partitions_b", 12876513280),
    ]) {
        if !name_is(&group[..36], name) || u32_at(group, 36) != 0 || u64_at(group, 40) != limit {
            return Err("LP groups".into());
        }
    }
    // Exactly six distinct partitions. No slot B extents, COW or snapshot groups.
    for (i, name) in [
        "system_a", "vendor_a", "odm_a", "system_b", "vendor_b", "odm_b",
    ]
    .into_iter()
    .enumerate()
    {
        let Some(p) = t[..312].chunks_exact(52).find(|p| name_is(&p[..36], name)) else {
            return Err(format!("LP missing {name}"));
        };
        if u32_at(p, 36) != 1
            || u32_at(p, 40) != i.min(3) as u32
            || u32_at(p, 44) != u32::from(i < 3)
            || u32_at(p, 48) != if i < 3 { 1 } else { 2 }
        {
            return Err(format!("LP unexpected {name}"));
        }
    }
    let vendor = u64_at(t, 336);
    let odm = u64_at(t, 372);
    if !matches!((vendor, odm), (1570976, 22792192) | (1998848, 23218176)) {
        return Err("Unsupported LP family".into());
    }
    for (row, (len, start)) in
        t[312..384]
            .chunks_exact(24)
            .zip([(21217280, 2048), (vendor, 21219328), (2144, odm)])
    {
        if u64_at(row, 0) != len
            || u32_at(row, 8) != 0
            || u64_at(row, 12) != start
            || u32_at(row, 20) != 0
        {
            return Err("LP linear extents".into());
        }
    }
    Ok(())
}

pub(super) fn validate(gpt0: &[u8], gpt4: &[u8], lp: &[u8]) -> Result<(), String> {
    gpt(gpt0, 0)?;
    gpt(gpt4, 4)?;
    logical(lp)
}

/// Logical partition metadata as an R12 or later package carries it.
#[cfg(test)]
pub(super) fn sample() -> Vec<u8> {
    let mut data = vec![0; 99 * 4096];
    let put32 = |b: &mut [u8], at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
    let put64 = |b: &mut [u8], at: usize, n: u64| b[at..at + 8].copy_from_slice(&n.to_le_bytes());
    let mut geom = [0; 52];
    for (at, n) in [(0, 0x616c4467), (4, 52), (40, 65536), (44, 3), (48, 4096)] {
        put32(&mut geom, at, n);
    }
    let sum = digest(&geom, 8);
    geom[8..40].copy_from_slice(&sum);
    data[4096..4148].copy_from_slice(&geom);
    data[8192..8244].copy_from_slice(&geom);

    let mut t = [0; 592];
    let parts = ["system_a", "vendor_a", "odm_a", "system_b", "vendor_b", "odm_b"];
    for (i, name) in parts.into_iter().enumerate() {
        let row = &mut t[i * 52..];
        row[..name.len()].copy_from_slice(name.as_bytes());
        let used = i < 3;
        for (at, n) in [(36, 1), (40, i.min(3) as u32), (44, used.into()), (48, 2 - u32::from(used))] {
            put32(row, at, n);
        }
    }
    for (i, (len, start)) in [(21217280, 2048), (1998848, 21219328), (2144, 23218176)].into_iter().enumerate() {
        put64(&mut t, 312 + i * 24, len);
        put64(&mut t, 324 + i * 24, start);
    }
    let groups = ["default", "qti_dynamic_partitions_a", "qti_dynamic_partitions_b"];
    for (i, name) in groups.into_iter().enumerate() {
        t[384 + i * 48..][..name.len()].copy_from_slice(name.as_bytes());
        put64(&mut t, 424 + i * 48, if i == 0 { 0 } else { 12876513280 });
    }
    put64(&mut t, 528, 2048);
    put32(&mut t, 536, 1048576);
    put64(&mut t, 544, 12884901888);
    t[552..557].copy_from_slice(b"super");

    let mut h = [0; 256];
    for (at, n) in [(0, 0x414c5030), (4, 0x0002000a), (8, 256), (44, 592)] {
        put32(&mut h, at, n);
    }
    for (i, n) in [0, 6, 52, 312, 3, 24, 384, 3, 48, 528, 1, 64].into_iter().enumerate() {
        put32(&mut h, 80 + i * 4, n);
    }
    h[128] = 1;
    h[48..80].copy_from_slice(&Sha256::digest(t));
    let sum = digest(&h, 12);
    h[12..44].copy_from_slice(&sum);
    for slot in 0..6 {
        let at = 12288 + slot * 65536;
        data[at..at + 256].copy_from_slice(&h);
        data[at + 256..at + 848].copy_from_slice(&t);
    }
    data
}

#[cfg(test)]
mod tests {
    #[test]
    fn sample_layout_is_checked_closely() {
        let good = super::sample();
        logical(&good).unwrap();
        // The first copy, both geometries and the last copy: no byte may differ.
        for at in [4096, 4110, 8192, 12288, 12300, 12416, 12544, 12856, 13072, 12288 + 65536 * 5 + 847] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(logical(&bad).is_err(), "{at}");
        }
    }
    use super::*;
    use std::{fs, path::Path};

    #[test]
    fn crc_and_read_bounds() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        for size in [0, 4096, 24575, 24576, 24577, 405503, 405504, 405505] {
            let data = vec![0; size];
            assert!(gpt(&data, 0).is_err());
            assert!(logical(&data).is_err());
        }
    }

    fn fix_gpt(data: &mut [u8]) {
        let end = 8192 + u32_at(data, 4176) as usize * 128;
        let array_crc = crc32(&data[8192..end]);
        data[4184..4188].copy_from_slice(&array_crc.to_le_bytes());
        data[4112..4116].fill(0);
        let header_crc = crc32(&data[4096..4188]);
        data[4112..4116].copy_from_slice(&header_crc.to_le_bytes());
    }

    fn edit_lp(original: &[u8], edits: &[(usize, &[u8])]) -> Vec<u8> {
        let mut data = original.to_vec();
        for slot in data[12288..].chunks_exact_mut(65536) {
            let (h, body) = slot.split_at_mut(256);
            for &(offset, bytes) in edits {
                body[offset..offset + bytes.len()].copy_from_slice(bytes);
            }
            h[48..80].copy_from_slice(&Sha256::digest(&body[..592]));
            let checksum = digest(h, 12);
            h[12..44].copy_from_slice(&checksum);
        }
        data
    }

    #[test]
    fn captured_gpt_and_full_image() {
        // Neither the device capture nor the full image ships with Flash source archives.
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let table = work.join("kernel-v4/wqdb7/device/v4fixed/install-n/table");
        let image = work.join("r12-force49/image/super_qfil_1.img");
        if !table.exists() && !image.exists() {
            eprintln!("Skipping device fixtures outside the TB371FC build workspace");
            return;
        }
        let zero = fs::read(table.join("gpt0.bin")).unwrap();
        let four = fs::read(table.join("gpt4.bin")).unwrap();
        let lp = fs::read(image).unwrap();
        validate(&zero, &four, &lp).unwrap();
        let old = edit_lp(
            &lp,
            &[
                (336, &1570976u64.to_le_bytes()),
                (372, &22792192u64.to_le_bytes()),
            ],
        );
        validate(&zero, &four, &old).unwrap();
        assert!(validate(&four, &zero, &lp).is_err());
        for offset in [4096, 8192, 12300, 12544, 12288 + 65536 * 5] {
            let mut bad = lp.clone();
            bad[offset] ^= 1;
            assert!(logical(&bad).is_err());
        }
        for (offset, value) in [
            (0, &b"system-cow"[..]),
            (200, &[1]),
            (384, b"cow"),
            (320, &[1]),
            (336, &1570976u64.to_le_bytes()),
            (552, b"other"),
        ] {
            assert!(logical(&edit_lp(&lp, &[(offset, value)])).is_err());
        }
        for offset in [4152, 8208] {
            let mut bad = zero.clone();
            bad[offset] ^= 1;
            assert!(gpt(&bad, 0).unwrap_err().contains("CRC"));
        }
        for (label, flag) in [
            ("boot_a", 0x40),
            ("boot_a", 0x84),
            ("boot_a", 0xc4),
            ("boot_b", 4),
        ] {
            let mut bad = four.clone();
            let raw: Vec<_> = label.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let row = bad[8192..]
                .chunks_exact_mut(128)
                .find(|r| r[56..].starts_with(&raw))
                .unwrap();
            row[54] = flag;
            fix_gpt(&mut bad);
            assert!(gpt(&bad, 4).unwrap_err().contains("active"));
        }
        for (pos, num, reason) in [(32, 8713u64, "layout"), (40, 3154440, "Overlapping")] {
            let mut bad = zero.clone();
            let row = bad[8192..]
                .chunks_exact_mut(128)
                .find(|r| u64_at(r, 32) == 8712)
                .unwrap();
            row[pos..pos + 8].copy_from_slice(&num.to_le_bytes());
            fix_gpt(&mut bad);
            assert!(gpt(&bad, 0).unwrap_err().contains(reason));
        }
    }
}
