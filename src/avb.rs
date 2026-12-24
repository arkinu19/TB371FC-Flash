//! Bounds-checked reading of vbmeta images. The bootloader checks the signature.
//! Here only the contents are compared with the files beside them.
use super::*;

const MAX: usize = 16 * 4096;

pub(super) struct Vbmeta<'a> {
    /// The part that counts for ro.boot.vbmeta.digest.
    pub signed: &'a [u8],
    pub key: &'a [u8],
    pub rows: Vec<&'a [u8]>,
}
pub(super) struct HashRow<'a> {
    pub name: &'a [u8],
    size: u64,
    salt: &'a [u8],
    digest: &'a [u8],
}

fn field(data: &[u8], pos: usize) -> Result<usize> {
    let raw = data.get(pos..pos + 8).ok_or("Truncated AVB field")?;
    let n = u64::from_be_bytes(raw.try_into()?);
    if n > MAX as u64 {
        return Err("Invalid AVB field".into());
    }
    Ok(n as usize)
}
pub(super) fn parse(data: &[u8]) -> Result<Vbmeta<'_>> {
    // Flags other than 0 would switch verification off.
    if !(256..=MAX).contains(&data.len()) || &data[..4] != b"AVB0" || data[120..124] != [0; 4] {
        return Err("Invalid vbmeta header or flags".into());
    }
    let auth = field(data, 12)?;
    let aux_len = field(data, 20)?;
    let aux = 256 + auth;
    let limit = aux + aux_len;
    let key = aux + field(data, 64)?;
    let key_len = field(data, 72)?;
    let mut pos = aux + field(data, 96)?;
    let end = pos + field(data, 104)?;
    if auth == 0
        || aux_len == 0
        || limit > data.len()
        || key_len == 0
        || key + key_len > limit
        || end > limit
        || (pos < key + key_len && key < end)
    {
        return Err("Invalid vbmeta auxiliary data".into());
    }
    let mut rows = Vec::new();
    while pos < end {
        if pos + 16 > end {
            return Err("Truncated AVB descriptor".into());
        }
        let len = 16 + field(data, pos + 8)?;
        if len % 8 != 0 || pos + len > end {
            return Err("Invalid AVB descriptor".into());
        }
        rows.push(&data[pos..pos + len]);
        pos += len;
    }
    Ok(Vbmeta { signed: &data[..limit], key: &data[key..key + key_len], rows })
}
fn word(d: &[u8], pos: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(pos..pos + 4)?.try_into().ok()?) as usize)
}
/// The byte strings that follow each other from `pos` on.
fn split<const N: usize>(d: &[u8], mut pos: usize, lengths: [usize; N]) -> Option<[&[u8]; N]> {
    let mut out = [&d[..0]; N];
    for (part, len) in out.iter_mut().zip(lengths) {
        let end = pos.checked_add(len)?;
        *part = d.get(pos..end)?;
        pos = end;
    }
    Some(out)
}
/// The descriptor of a partition that is hashed as a whole.
pub(super) fn hash_row(d: &[u8]) -> Option<HashRow<'_>> {
    if d.get(..8)? != 2u64.to_be_bytes() {
        return None;
    }
    let [name, salt, digest] = split(d, 132, [word(d, 56)?, word(d, 60)?, word(d, 64)?])?;
    let size = u64::from_be_bytes(d[16..24].try_into().ok()?);
    let known = d[24..56].starts_with(b"sha256\0") && digest.len() == 32;
    // An unknown method matches no file.
    Some(HashRow { name, size: if known { size } else { u64::MAX }, salt, digest })
}
impl Vbmeta<'_> {
    /// `data` is the partition this image was made for.
    pub(super) fn image(&self, name: &str, data: &[u8]) -> Result<()> {
        let mut found = self.rows.iter().filter_map(|d| hash_row(d)).filter(|h| h.name == name.as_bytes());
        let (Some(h), None) = (found.next(), found.next()) else {
            return Err(format!("vbmeta {name}").into());
        };
        let body = usize::try_from(h.size).ok().and_then(|n| data.get(..n));
        let ok = body.is_some_and(|b| {
            Sha256::new().chain_update(h.salt).chain_update(b).finalize()[..] == *h.digest
        });
        ok.then_some(()).ok_or_else(|| format!("vbmeta / {name}.img").into())
    }
    /// `child` is signed with the key this image expects for it.
    pub(super) fn chain(&self, name: &str, child: &Vbmeta<'_>) -> Result<()> {
        let mut keys = self.rows.iter().filter_map(|d| {
            let row = d.get(..8)? == 4u64.to_be_bytes();
            let [n, key] = split(d, 92, [word(d, 20)?, word(d, 24)?])?;
            (row && n == name.as_bytes()).then_some(key)
        });
        let ok = keys.next() == Some(child.key) && keys.next().is_none();
        ok.then_some(()).ok_or_else(|| format!("vbmeta / {name}").into())
    }
}

/// An unsigned image for `parts`, with a chained partition that uses the same key.
#[cfg(test)]
pub(super) fn sample(parts: &[(&str, Vec<u8>)], chain: Option<&str>) -> Vec<u8> {
    const KEY: [u8; 16] = [7; 16];
    let words = |n: &[usize]| n.iter().flat_map(|&n| (n as u32).to_be_bytes()).collect::<Vec<u8>>();
    let row = |tag: u64, head: Vec<u8>, at: usize, body: Vec<u8>| {
        let mut d = [vec![0; 16], head].concat();
        d.resize(at, 0);
        d.extend(body);
        d.resize(d.len().next_multiple_of(8), 0);
        let n = d.len() as u64 - 16;
        d[..8].copy_from_slice(&tag.to_be_bytes());
        d[8..16].copy_from_slice(&n.to_be_bytes());
        d
    };
    let mut rows = Vec::new();
    for (name, data) in parts {
        let mut method = b"sha256".to_vec();
        method.resize(32, 0);
        let digest = Sha256::new().chain_update(b"salt").chain_update(data).finalize();
        let head = [(data.len() as u64).to_be_bytes().to_vec(), method, words(&[name.len(), 4, 32])].concat();
        rows.extend(row(2, head, 132, [name.as_bytes(), b"salt", &digest].concat()));
    }
    if let Some(name) = chain {
        let head = words(&[2, name.len(), KEY.len()]);
        rows.extend(row(4, head, 92, [name.as_bytes(), &KEY].concat()));
    }
    let mut out = vec![0; 256 + 64];
    out[..4].copy_from_slice(b"AVB0");
    for (pos, n) in [(12, 64), (20, rows.len() + 16), (64, rows.len()), (72, 16), (96, 0), (104, rows.len())] {
        out[pos..pos + 8].copy_from_slice(&(n as u64).to_be_bytes());
    }
    out.extend(rows);
    out.extend(KEY);
    out.resize(4096, 0);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_images_are_refused_not_read_past() {
        let parts = [("boot", b"kernel".to_vec())];
        let good = sample(&parts, Some("vbmeta_system"));
        let v = parse(&good).unwrap();
        v.image("boot", b"kernel and padding").unwrap();
        for (name, data) in [("boot", &b"kerne"[..]), ("boot", b"Kernel"), ("dtbo", b"kernel")] {
            assert!(v.image(name, data).is_err());
        }
        assert!(v.chain("vbmeta_system", &v).is_ok() && v.chain("boot", &v).is_err());
        let mut other = good.clone();
        let at = v.signed.len() - 1;
        other[at] ^= 1;
        assert!(v.chain("vbmeta_system", &parse(&other).unwrap()).is_err());
        // Two answers for one partition are no answer.
        let twice = sample(&[parts[0].clone(), parts[0].clone()], None);
        assert!(parse(&twice).unwrap().image("boot", b"kernel").is_err());
        // Every single damaged byte is either refused or harmless, never a crash.
        for i in 0..v.signed.len() {
            for bit in [1, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[i] ^= bit;
                if let Ok(v) = parse(&bad) {
                    let _ = (v.image("boot", b"kernel"), v.chain("vbmeta_system", &v));
                }
            }
        }
        for n in [0, 4, 255, 256, 300, v.signed.len() - 1] {
            assert!(parse(&good[..n]).is_err());
        }
    }
}
