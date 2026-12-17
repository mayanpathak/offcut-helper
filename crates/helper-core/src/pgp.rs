//! Just enough OpenPGP (RFC 4880) to check yt-dlp's release signature
//! (plan §3 "Updates and releases", audit E-1).
//!
//! yt-dlp publishes `SHA2-256SUMS` with a detached signature beside it,
//! `SHA2-256SUMS.sig`: a version-4 signature over a binary document, RSA
//! with SHA-512 (trial H1). This module reads yt-dlp's public key block
//! (`keys/yt-dlp-public.asc`, built into the helper) and such a signature,
//! and checks one against the other with Windows' own RSA (`sys.rs`).
//! Nothing else of OpenPGP is here: no encryption, no key trust, no other
//! algorithm. What it does not understand, it refuses.

use sha2::{Digest, Sha256, Sha512};

use crate::sys::{SignedHash, rsa_pkcs1_verify};

/// An RSA public key: modulus and exponent, big-endian.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaKey {
    pub n: Vec<u8>,
    pub e: Vec<u8>,
}

const TAG_SIGNATURE: u8 = 2;
const TAG_PUBLIC_KEY: u8 = 6;
const TAG_PUBLIC_SUBKEY: u8 = 14;
/// RSA "encrypt or sign", and RSA "sign only".
const RSA: [u8; 2] = [1, 3];
const HASH_SHA256: u8 = 8;
const HASH_SHA512: u8 = 10;
/// A signature over a binary document.
const BINARY_DOCUMENT: u8 = 0;

/// The bytes inside an ASCII-armoured block (`-----BEGIN PGP …-----`).
pub fn dearmor(text: &str) -> Option<Vec<u8>> {
    let mut lines = text.lines().map(str::trim);
    lines.by_ref().find(|l| l.starts_with("-----BEGIN PGP "))?;
    // The headers end at the first empty line.
    lines.by_ref().find(|l| l.is_empty())?;
    let mut data = String::new();
    for line in lines {
        if line.starts_with("-----END PGP ") {
            return base64(&data);
        }
        // A line starting with `=` is the armour's own checksum.
        if !line.starts_with('=') {
            data.push_str(line);
        }
    }
    None
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

/// One packet: its tag and its body. `None` at the end or at a packet
/// whose length form is not supported (partial or indeterminate).
fn packet(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let first = *data.first()?;
    if first & 0x80 == 0 {
        return None;
    }
    let (tag, len, head): (u8, usize, usize) = if first & 0x40 != 0 {
        // New format.
        let l0 = usize::from(*data.get(1)?);
        match l0 {
            0..=191 => (first & 0x3F, l0, 2),
            192..=223 => (
                first & 0x3F,
                ((l0 - 192) << 8) + usize::from(*data.get(2)?) + 192,
                3,
            ),
            255 => (
                first & 0x3F,
                u32::from_be_bytes(data.get(2..6)?.try_into().ok()?) as usize,
                6,
            ),
            _ => return None,
        }
    } else {
        // Old format.
        let tag = (first >> 2) & 0x0F;
        match first & 3 {
            0 => (tag, usize::from(*data.get(1)?), 2),
            1 => (
                tag,
                usize::from(u16::from_be_bytes(data.get(1..3)?.try_into().ok()?)),
                3,
            ),
            2 => (
                tag,
                u32::from_be_bytes(data.get(1..5)?.try_into().ok()?) as usize,
                5,
            ),
            _ => return None,
        }
    };
    let end = head.checked_add(len)?;
    Some((tag, data.get(head..end)?, data.get(end..)?))
}

/// A multi-precision integer: a two-byte bit count, then the bytes.
fn mpi(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let bits = usize::from(u16::from_be_bytes(data.get(..2)?.try_into().ok()?));
    let len = bits.div_ceil(8);
    Some((data.get(2..2 + len)?, data.get(2 + len..)?))
}

/// Every version-4 RSA key and subkey in a key block (binary, dearmoured).
pub fn public_keys(block: &[u8]) -> Vec<RsaKey> {
    let mut keys = Vec::new();
    let mut rest = block;
    while let Some((tag, body, next)) = packet(rest) {
        rest = next;
        if tag != TAG_PUBLIC_KEY && tag != TAG_PUBLIC_SUBKEY {
            continue;
        }
        // Version, four bytes of creation time, the algorithm, then n and e.
        if body.first() != Some(&4) || !body.get(5).is_some_and(|a| RSA.contains(a)) {
            continue;
        }
        let Some((n, after)) = body.get(6..).and_then(mpi) else {
            continue;
        };
        let Some((e, _)) = mpi(after) else {
            continue;
        };
        keys.push(RsaKey {
            n: n.to_vec(),
            e: e.to_vec(),
        });
    }
    keys
}

/// Every RSA key of an armoured key block.
pub fn public_keys_armored(text: &str) -> Vec<RsaKey> {
    dearmor(text).map_or_else(Vec::new, |block| public_keys(&block))
}

struct Signature<'a> {
    hash: u8,
    /// From the version byte to the end of the hashed subpackets.
    signed_head: &'a [u8],
    /// The first two bytes of the digest, as the signer wrote them.
    left16: &'a [u8],
    value: &'a [u8],
}

fn signature(data: &[u8]) -> Option<Signature<'_>> {
    let (tag, body, _) = packet(data)?;
    if tag != TAG_SIGNATURE || body.first() != Some(&4) {
        return None;
    }
    if *body.get(1)? != BINARY_DOCUMENT || !RSA.contains(body.get(2)?) {
        return None;
    }
    let hash = *body.get(3)?;
    let hashed_len = usize::from(u16::from_be_bytes(body.get(4..6)?.try_into().ok()?));
    let head_end = 6usize.checked_add(hashed_len)?;
    let signed_head = body.get(..head_end)?;
    let unhashed_len = usize::from(u16::from_be_bytes(
        body.get(head_end..head_end + 2)?.try_into().ok()?,
    ));
    let after = body.get(head_end + 2 + unhashed_len..)?;
    let (value, _) = mpi(after.get(2..)?)?;
    Some(Signature {
        hash,
        signed_head,
        left16: after.get(..2)?,
        value,
    })
}

/// True when `signature` (binary, or ASCII-armoured) is a valid signature
/// over exactly `message` by one of `keys`.
pub fn verify_detached(keys: &[RsaKey], signature_bytes: &[u8], message: &[u8]) -> bool {
    let dearmored;
    let binary = if signature_bytes.starts_with(b"-----") {
        let Some(d) = std::str::from_utf8(signature_bytes).ok().and_then(dearmor) else {
            return false;
        };
        dearmored = d;
        &dearmored[..]
    } else {
        signature_bytes
    };
    let Some(sig) = signature(binary) else {
        return false;
    };
    // What is hashed: the document, the signature's own head, and a trailer
    // of 0x04 0xFF and that head's length.
    let mut trailer = vec![0x04, 0xFF];
    trailer.extend_from_slice(&(sig.signed_head.len() as u32).to_be_bytes());
    let (digest, kind): (Vec<u8>, SignedHash) = match sig.hash {
        HASH_SHA512 => {
            let mut h = Sha512::new();
            h.update(message);
            h.update(sig.signed_head);
            h.update(&trailer);
            (h.finalize().to_vec(), SignedHash::Sha512)
        }
        HASH_SHA256 => {
            let mut h = Sha256::new();
            h.update(message);
            h.update(sig.signed_head);
            h.update(&trailer);
            (h.finalize().to_vec(), SignedHash::Sha256)
        }
        _ => return false,
    };
    if digest.get(..2) != Some(sig.left16) {
        return false;
    }
    keys.iter()
        .any(|k| rsa_pkcs1_verify(&k.n, &k.e, kind, &digest, sig.value))
}

/// The SHA-256 a checksum file (`<hex>  <name>` a line) gives for `name`.
pub fn sum_for<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hex, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(hex)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // yt-dlp's real public key, and the real signed checksum file of its
    // release 2026.12.12, as published.
    const KEY: &str = include_str!("../../../keys/yt-dlp-public.asc");
    const SUMS: &[u8] = include_bytes!("../tests/samples/update/SHA2-256SUMS");
    const SIG: &[u8] = include_bytes!("../tests/samples/update/SHA2-256SUMS.sig");

    #[test]
    fn yt_dlps_real_release_signature_is_accepted() {
        let keys = public_keys_armored(KEY);
        assert!(!keys.is_empty());
        assert!(keys.iter().all(|k| k.n.len() >= 256));
        assert!(verify_detached(&keys, SIG, SUMS));
    }

    #[test]
    fn a_changed_file_a_changed_signature_or_another_key_is_refused() {
        let keys = public_keys_armored(KEY);
        // One byte of the checksum file changed.
        let mut sums = SUMS.to_vec();
        sums[10] ^= 1;
        assert!(!verify_detached(&keys, SIG, &sums));
        // One more line added.
        let mut longer = SUMS.to_vec();
        longer.extend_from_slice(b"00  evil.exe\n");
        assert!(!verify_detached(&keys, SIG, &longer));
        // One byte of the signature's value changed.
        let mut sig = SIG.to_vec();
        let last = sig.len() - 1;
        sig[last] ^= 1;
        assert!(!verify_detached(&keys, &sig, SUMS));
        // One byte of the signed head (its creation time) changed.
        let mut sig = SIG.to_vec();
        sig[12] ^= 1;
        assert!(!verify_detached(&keys, &sig, SUMS));
        // Another key: the same one with its modulus changed.
        let mut other = keys.clone();
        for k in &mut other {
            let at = k.n.len() - 1;
            k.n[at] ^= 2;
        }
        assert!(!verify_detached(&other, SIG, SUMS));
        // No key, a cut signature, nonsense.
        assert!(!verify_detached(&[], SIG, SUMS));
        assert!(!verify_detached(&keys, &SIG[..SIG.len() / 2], SUMS));
        assert!(!verify_detached(&keys, b"not a signature", SUMS));
        assert!(!verify_detached(&keys, &[], SUMS));
    }

    #[test]
    fn the_checksum_file_names_yt_dlps_exe() {
        let text = String::from_utf8_lossy(SUMS);
        let sum = sum_for(&text, "yt-dlp.exe");
        assert_eq!(
            sum,
            Some("4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6")
        );
        assert_eq!(sum_for(&text, "yt-dlp.ex"), None);
        assert_eq!(sum_for("abc  yt-dlp.exe\n", "yt-dlp.exe"), None);
    }

    #[test]
    fn armour_is_read_and_nonsense_is_not() {
        assert_eq!(base64("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(base64("aGVsbG8h"), Some(b"hello!".to_vec()));
        assert_eq!(base64("a b"), None);
        let block = "-----BEGIN PGP SIGNATURE-----\nVersion: x\n\naGVs\nbG8=\n=abcd\n-----END PGP SIGNATURE-----\n";
        assert_eq!(dearmor(block), Some(b"hello".to_vec()));
        assert_eq!(dearmor("-----BEGIN PGP SIGNATURE-----\n\naGVs"), None);
        assert_eq!(dearmor("hello"), None);
        assert!(public_keys(b"\x00\x01\x02").is_empty());
        assert!(public_keys_armored("nothing").is_empty());
    }
}
