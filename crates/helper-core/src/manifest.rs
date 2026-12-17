//! The signed update list (plan §3 "Updates and releases", audit E-1).
//!
//! The founder publishes `manifest.json` with `manifest.json.sig` beside it:
//! an ed25519 signature over the file's exact bytes, as 128 hex characters,
//! made on the founder's own PC (`offcut-release sign`). The public key is
//! built into the helper (`keys/manifest-public.txt`). The helper believes
//! nothing in the file before the signature has been checked.
//!
//! ```json
//! {
//!   "format": 1,
//!   "serial": 7,
//!   "helper": { "version": "0.1.1", "min_version": "0.1.0", "blocked": [],
//!               "file": { "url": "https://…/offcut-helper-0.1.1.exe", "size": 640000, "sha256": "…" } },
//!   "ytdlp":  { "min_version": "2026.12.12", "blocked": [], "pin": null },
//!   "deno":   { "version": "2.9.9",  "file": { "url": "…", "size": 1, "sha256": "…" } },
//!   "ffmpeg": { "version": "9.0.3",  "file": { "url": "…", "size": 1, "sha256": "…" } }
//! }
//! ```
//!
//! - `serial` only grows: the helper refuses a list with a lower serial than
//!   the last one it accepted (an old, once-valid list cannot be replayed).
//! - `helper`: the newest helper. The helper never installs a lower version
//!   than its own. A helper below `min_version` or named in `blocked` stops
//!   working until it has updated (`helper_outdated`). A bad release is
//!   withdrawn by blocking it and publishing a higher version.
//! - `ytdlp`: yt-dlp comes from its own official releases, checked against
//!   its own signature (`pgp.rs`); this entry can hold back a version
//!   (`blocked`), demand at least one (`min_version`), or fix one (`pin`).
//! - `deno`, `ffmpeg`: the exact files, by size and SHA-256. Each `file` is
//!   the program itself (an `.exe`), not an archive.
//! - A newer `format` is refused whole: a later helper understands it.
//!   Unknown fields are ignored, so format 1 can grow.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

/// The founder's public key, built in: 64 hex characters.
pub const PUBLIC_KEY_HEX: &str = include_str!("../../../keys/manifest-public.txt");

/// The one format this helper reads.
pub const FORMAT: u32 = 1;

/// A dotted version: `0.1.0`, `2026.12.12`. Compared number by number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(Vec<u32>);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Option<Vec<u32>> = text.trim().split('.').map(|p| p.parse().ok()).collect();
        parts.filter(|p| !p.is_empty() && p.len() <= 6).map(Version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u32::to_string).collect();
        write!(f, "{}", parts.join("."))
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct FileRef {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct HelperEntry {
    pub version: String,
    pub min_version: String,
    #[serde(default)]
    pub blocked: Vec<String>,
    pub file: FileRef,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct YtdlpEntry {
    #[serde(default)]
    pub min_version: Option<String>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub pin: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ToolEntry {
    pub version: String,
    pub file: FileRef,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub format: u32,
    pub serial: u64,
    pub helper: HelperEntry,
    #[serde(default)]
    pub ytdlp: YtdlpEntry,
    pub deno: ToolEntry,
    pub ffmpeg: ToolEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestError {
    /// The signature is missing, malformed or not the founder's.
    BadSignature,
    /// Signed, but not a list this helper can read.
    Unreadable,
    /// Signed, but in a newer format.
    NewerFormat,
}

fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A key from its 64 hex characters.
pub fn key_from_hex(text: &str) -> Option<[u8; 32]> {
    hex(text)
}

/// True when `signature_hex` is `key`'s signature over exactly `bytes`.
pub fn signed_by(key: &[u8; 32], bytes: &[u8], signature_hex: &str) -> bool {
    let Some(sig) = hex::<64>(signature_hex) else {
        return false;
    };
    VerifyingKey::from_bytes(key)
        .is_ok_and(|k| k.verify_strict(bytes, &Signature::from_bytes(&sig)).is_ok())
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Manifest {
    /// Checks the signature first, then reads and checks the list.
    pub fn verified(
        bytes: &[u8],
        signature_hex: &str,
        key: &[u8; 32],
    ) -> Result<Self, ManifestError> {
        if !signed_by(key, bytes, signature_hex) {
            return Err(ManifestError::BadSignature);
        }
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }
        let head: Head = serde_json::from_slice(bytes).map_err(|_| ManifestError::Unreadable)?;
        if head.format > FORMAT {
            return Err(ManifestError::NewerFormat);
        }
        let m: Manifest = serde_json::from_slice(bytes).map_err(|_| ManifestError::Unreadable)?;
        let versions_ok = Version::parse(&m.helper.version).is_some()
            && Version::parse(&m.helper.min_version).is_some()
            && m.helper.blocked.iter().all(|v| Version::parse(v).is_some())
            && m.ytdlp.blocked.iter().all(|v| Version::parse(v).is_some())
            && m.ytdlp
                .min_version
                .iter()
                .chain(&m.ytdlp.pin)
                .all(|v| Version::parse(v).is_some())
            && Version::parse(&m.deno.version).is_some()
            && Version::parse(&m.ffmpeg.version).is_some();
        let files_ok = [&m.helper.file, &m.deno.file, &m.ffmpeg.file]
            .iter()
            .all(|f| is_sha256(&f.sha256) && f.size > 0 && f.size <= MAX_FILE_BYTES);
        if m.format != FORMAT || !versions_ok || !files_ok {
            return Err(ManifestError::Unreadable);
        }
        Ok(m)
    }

    /// The helper must not go on working: below the lowest allowed version,
    /// or withdrawn.
    pub fn helper_outdated(&self, current: &Version) -> bool {
        let below = Version::parse(&self.helper.min_version).is_some_and(|min| *current < min);
        below || names(&self.helper.blocked, current)
    }

    /// The newer helper to install, if the list offers one. Never a lower
    /// or equal version, and never a blocked one.
    pub fn helper_update(&self, current: &Version) -> Option<Version> {
        let offered = Version::parse(&self.helper.version)?;
        (offered > *current && !names(&self.helper.blocked, &offered)).then_some(offered)
    }

    /// The yt-dlp version to install, given the one installed (if any) and
    /// the newest official release. `None`: keep what is there.
    pub fn ytdlp_wanted(&self, installed: Option<&Version>, newest: &Version) -> Option<Version> {
        if let Some(pin) = self.ytdlp.pin.as_deref().and_then(Version::parse) {
            // A pin is the founder's signed word: it may go down as well as up.
            return (installed != Some(&pin)).then_some(pin);
        }
        if !self.ytdlp_allowed(newest) {
            return None;
        }
        match installed {
            Some(have) if self.ytdlp_allowed(have) && have >= newest => None,
            _ => Some(newest.clone()),
        }
    }

    /// Neither blocked nor below the lowest allowed yt-dlp.
    pub fn ytdlp_allowed(&self, version: &Version) -> bool {
        let below = self
            .ytdlp
            .min_version
            .as_deref()
            .and_then(Version::parse)
            .is_some_and(|min| *version < min);
        !below && !names(&self.ytdlp.blocked, version)
    }
}

/// No update file is larger than this (Deno is about 100 MB).
pub const MAX_FILE_BYTES: u64 = 400 * 1024 * 1024;

fn names(list: &[String], version: &Version) -> bool {
    list.iter()
        .any(|v| Version::parse(v).as_ref() == Some(version))
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
pub(crate) mod tests;
