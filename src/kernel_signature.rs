use sha2::{Digest, Sha256};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDestroyKey, BCryptImportKeyPair,
    BCryptOpenAlgorithmProvider, BCryptVerifySignature, CryptStringToBinaryA, BCRYPT_PAD_PKCS1,
    BCRYPT_PKCS1_PADDING_INFO, BCRYPT_RSAPUBLIC_BLOB, BCRYPT_RSA_ALGORITHM,
    BCRYPT_SHA256_ALGORITHM, CRYPT_STRING_BASE64, CRYPT_STRING_STRICT,
};

const PUBLIC_KEY: &[u8] = include_bytes!("../kernel-edl/kernel-public.blob");
pub(super) const MAX_INDEX_BYTES: usize = 512 * 1024;
const SIGNATURE_BYTES: usize = 384; // The pinned RSA key has a 3072-bit modulus.

pub(super) fn verify(index: &str) -> bool {
    if index.len() > MAX_INDEX_BYTES || !index.bytes().all(|b| matches!(b, b' '..=b'~' | b'\n')) {
        return false;
    }
    let Some((body, encoded)) = index.strip_suffix('\n').and_then(|s| s.rsplit_once('\n')) else {
        return false;
    };
    // A 384-byte signature encodes to 512 characters with no padding.
    if body.is_empty()
        || encoded.len() != SIGNATURE_BYTES / 3 * 4
        || !encoded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return false;
    }

    let mut signature = [0_u8; SIGNATURE_BYTES];
    let mut length = signature.len() as u32;
    // The input length excludes any terminator. The output buffer is writable for exactly length bytes.
    let decoded = unsafe {
        CryptStringToBinaryA(
            encoded.as_ptr(),
            encoded.len() as u32,
            CRYPT_STRING_BASE64 | CRYPT_STRING_STRICT,
            signature.as_mut_ptr(),
            &mut length,
            null_mut(),
            null_mut(),
        )
    };
    if decoded == 0 || length as usize != signature.len() {
        return false;
    }

    // Include the LF immediately before the signature, with no normalization of the signed bytes.
    let hash = Sha256::digest(&index.as_bytes()[..body.len() + 1]);
    let padding = BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
    };
    let mut provider = null_mut();
    let mut key = null_mut();
    // All buffers and the padding structure live through their calls. Handles are used and
    // released only after successful creation, with the key destroyed before the provider.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut provider, BCRYPT_RSA_ALGORITHM, null(), 0) != 0 {
            return false;
        }
        let valid = if BCryptImportKeyPair(
            provider,
            null_mut(),
            BCRYPT_RSAPUBLIC_BLOB,
            &mut key,
            PUBLIC_KEY.as_ptr(),
            PUBLIC_KEY.len() as u32,
            0,
        ) == 0
        {
            let status = BCryptVerifySignature(
                key,
                std::ptr::from_ref(&padding).cast(),
                hash.as_ptr(),
                hash.len() as u32,
                signature.as_ptr(),
                length,
                BCRYPT_PAD_PKCS1,
            );
            BCryptDestroyKey(key);
            status == 0
        } else {
            false
        };
        BCryptCloseAlgorithmProvider(provider, 0);
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = include_str!("../kernel-edl/kernel_manifest.kmi");

    #[test]
    fn accepts_signed_index() {
        assert!(verify(INDEX));
    }

    #[test]
    fn rejects_changed_body_or_signature() {
        let body_changed = INDEX.replacen("TB371FC", "TB371FD", 1);
        assert!(!verify(&body_changed));

        let (body, signature) = INDEX.strip_suffix('\n').unwrap().rsplit_once('\n').unwrap();
        let replacement = if signature.starts_with('A') { 'B' } else { 'A' };
        assert!(!verify(&format!(
            "{body}\n{replacement}{}\n",
            &signature[1..]
        )));
    }

    #[test]
    fn rejects_invalid_signature_encoding_and_length() {
        let (body, signature) = INDEX.strip_suffix('\n').unwrap().rsplit_once('\n').unwrap();
        assert!(!verify(&format!("{body}\n {}\n", &signature[1..])));
        assert!(!verify(INDEX.trim_end_matches('\n')));
        assert!(!verify(&"a".repeat(MAX_INDEX_BYTES + 1)));
    }
}
