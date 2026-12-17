//! Writing an update list from the release files themselves, and checking
//! files against a list (plan H16). The sizes and SHA-256 sums in a list
//! are never typed by hand: they are read from the very files that will be
//! uploaded.

use std::path::Path;

use ed25519_dalek::{Signer, SigningKey};
use helper_core::manifest::{FileRef, Manifest, Version};
use helper_core::sys::{random_bytes, sha256_file};

/// What `offcut-release list` was asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ListArgs {
    pub folder: String,
    pub out: String,
    pub serial: u64,
    pub base: String,
    pub helper: String,
    pub min_version: String,
    pub blocked: Vec<String>,
    pub deno: String,
    pub ffmpeg: String,
    pub setup: Option<String>,
    pub ytdlp_min: Option<String>,
    pub ytdlp_blocked: Vec<String>,
    pub ytdlp_pin: Option<String>,
}

/// A version exactly as it will be written: digits and dots, no spaces.
fn version(text: &str, what: &str) -> Result<String, String> {
    let plain = text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if plain && Version::parse(text).is_some() {
        Ok(text.to_string())
    } else {
        Err(format!(
            "{what}: {text:?} is not a version (digits and dots)"
        ))
    }
}

fn versions(text: &str, what: &str) -> Result<Vec<String>, String> {
    text.split(',')
        .filter(|v| !v.is_empty())
        .map(|v| version(v, what))
        .collect()
}

/// Where the files will be: https, or a rehearsal site on this computer.
fn base(text: &str) -> Result<String, String> {
    let plain = text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-._~:/".contains(&b));
    let place = text.starts_with("https://") || text.starts_with("http://127.0.0.1:");
    if plain && place && !text.ends_with('/') {
        Ok(text.to_string())
    } else {
        Err(format!(
            "--base: {text:?} must be an https address (or http://127.0.0.1:<port> for a rehearsal), with no slash at its end"
        ))
    }
}

impl ListArgs {
    /// `<folder> <out> --serial N --base URL --helper V --min-version V
    /// --deno V --ffmpeg V [--blocked a,b] [--setup V] [--ytdlp-min V]
    /// [--ytdlp-blocked a,b] [--ytdlp-pin V]`
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let [folder, out, rest @ ..] = args else {
            return Err("list: the files' folder and the list to write are missing".into());
        };
        let mut a = ListArgs {
            folder: (*folder).to_string(),
            out: (*out).to_string(),
            ..Self::default()
        };
        let mut seen = Vec::new();
        let mut it = rest.iter();
        while let Some(name) = it.next() {
            let value = it.next().ok_or_else(|| format!("{name} needs a value"))?;
            if seen.contains(name) {
                return Err(format!("{name} is given twice"));
            }
            seen.push(name);
            match *name {
                "--serial" => {
                    a.serial = value
                        .parse()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("--serial is a whole number above 0")?;
                }
                "--base" => a.base = base(value)?,
                "--helper" => a.helper = version(value, name)?,
                "--min-version" => a.min_version = version(value, name)?,
                "--blocked" => a.blocked = versions(value, name)?,
                "--deno" => a.deno = version(value, name)?,
                "--ffmpeg" => a.ffmpeg = version(value, name)?,
                "--setup" => a.setup = Some(version(value, name)?),
                "--ytdlp-min" => a.ytdlp_min = Some(version(value, name)?),
                "--ytdlp-blocked" => a.ytdlp_blocked = versions(value, name)?,
                "--ytdlp-pin" => a.ytdlp_pin = Some(version(value, name)?),
                other => return Err(format!("list: not understood: {other}")),
            }
        }
        for needed in [
            "--serial",
            "--base",
            "--helper",
            "--min-version",
            "--deno",
            "--ffmpeg",
        ] {
            if !seen.iter().any(|name| **name == *needed) {
                return Err(format!("list: {needed} is missing"));
            }
        }
        Ok(a)
    }
}

fn quoted(list: &[String]) -> String {
    let parts: Vec<String> = list.iter().map(|v| format!("\"{v}\"")).collect();
    format!("[{}]", parts.join(", "))
}

fn or_null(value: Option<&String>) -> String {
    value.map_or_else(|| "null".to_string(), |v| format!("\"{v}\""))
}

/// One file's entry, read from the file itself.
fn entry(folder: &str, base: &str, name: &str) -> Result<String, String> {
    let path = Path::new(folder).join(name);
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    let sum = sha256_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(format!(
        "{{ \"url\": \"{base}/{name}\", \"size\": {size}, \"sha256\": \"{sum}\" }}"
    ))
}

/// The list's text for these files.
pub fn text(a: &ListArgs) -> Result<String, String> {
    let helper = entry(
        &a.folder,
        &a.base,
        &format!("offcut-helper-{}.exe", a.helper),
    )?;
    let deno = entry(&a.folder, &a.base, &format!("deno-{}.exe", a.deno))?;
    let ffmpeg = entry(&a.folder, &a.base, &format!("ffmpeg-{}.exe", a.ffmpeg))?;
    let setup = match &a.setup {
        Some(v) => {
            let file = entry(&a.folder, &a.base, &format!("OffcutHelperSetup-{v}.exe"))?;
            format!(",\n  \"setup\": {{\n    \"version\": \"{v}\",\n    \"file\": {file}\n  }}")
        }
        None => String::new(),
    };
    Ok(format!(
        "{{\n  \"format\": 1,\n  \"serial\": {serial},\n  \"helper\": {{\n    \"version\": \"{helper_v}\",\n    \"min_version\": \"{min}\",\n    \"blocked\": {blocked},\n    \"file\": {helper}\n  }},\n  \"ytdlp\": {{ \"min_version\": {ymin}, \"blocked\": {yblocked}, \"pin\": {ypin} }},\n  \"deno\": {{\n    \"version\": \"{deno_v}\",\n    \"file\": {deno}\n  }},\n  \"ffmpeg\": {{\n    \"version\": \"{ffmpeg_v}\",\n    \"file\": {ffmpeg}\n  }}{setup}\n}}\n",
        serial = a.serial,
        helper_v = a.helper,
        min = a.min_version,
        blocked = quoted(&a.blocked),
        ymin = or_null(a.ytdlp_min.as_ref()),
        yblocked = quoted(&a.ytdlp_blocked),
        ypin = or_null(a.ytdlp_pin.as_ref()),
        deno_v = a.deno,
        ffmpeg_v = a.ffmpeg,
    ))
}

/// Reads a list exactly as a helper will, signature check included: it is
/// signed here with a key made for this one call and thrown away, so the
/// helper's own reader is the only reader there is.
pub fn readable(bytes: &[u8]) -> Result<Manifest, String> {
    let seed: [u8; 32] = random_bytes().map_err(|e| e.to_string())?;
    let key = SigningKey::from_bytes(&seed);
    let signature: String = key
        .sign(bytes)
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Manifest::verified(bytes, &signature, &key.verifying_key().to_bytes())
        .map_err(|e| format!("not an update list a helper can read ({e:?})"))
}

/// `offcut-release list`: writes the list and says what is in it.
pub fn write(a: &ListArgs) -> Result<String, String> {
    if Path::new(&a.out).exists() {
        return Err(format!(
            "{} already exists; a list is never overwritten",
            a.out
        ));
    }
    let text = text(a)?;
    let m = readable(text.as_bytes())?;
    // A list that withdraws the very version it offers leaves helpers with
    // nothing to go to. It can be meant (a bad release with no fix yet), so
    // it is said, not refused.
    let offered = Version::parse(&m.helper.version);
    let stuck = offered.is_some_and(|v| m.helper_outdated(&v));
    std::fs::write(&a.out, &text).map_err(|e| format!("{}: {e}", a.out))?;
    let mut said = format!(
        "list written: serial {}, helper {} (lowest allowed {}, withdrawn {}), Deno {}, ffmpeg {}",
        m.serial,
        m.helper.version,
        m.helper.min_version,
        quoted(&m.helper.blocked),
        m.deno.version,
        m.ffmpeg.version
    );
    if stuck {
        said.push_str(
            "\nNOTE: this list withdraws the version it offers: helpers stop and cannot update",
        );
    }
    Ok(said)
}

/// The setup file's entry, if the list names one. A helper ignores it.
fn setup_entry(bytes: &[u8]) -> Result<Option<FileRef>, String> {
    let whole: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    match whole.get("setup").and_then(|s| s.get("file")) {
        None => Ok(None),
        Some(file) => serde_json::from_value(file.clone())
            .map(Some)
            .map_err(|e| format!("the setup entry: {e}")),
    }
}

/// Every file the list names: (what it is, the entry).
pub fn files(bytes: &[u8]) -> Result<Vec<(&'static str, FileRef)>, String> {
    let m = readable(bytes)?;
    let mut all = vec![
        ("helper", m.helper.file),
        ("deno", m.deno.file),
        ("ffmpeg", m.ffmpeg.file),
    ];
    if let Some(setup) = setup_entry(bytes)? {
        all.push(("setup", setup));
    }
    Ok(all)
}

/// The last part of an address: the file's name.
pub fn name_of(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// `offcut-release check`: every file the list names is in `folder`, with
/// the size and the SHA-256 the list says.
pub fn check(list: &str, folder: &str) -> Result<String, String> {
    let bytes = std::fs::read(list).map_err(|e| format!("{list}: {e}"))?;
    let mut said = Vec::new();
    let mut wrong = Vec::new();
    for (what, file) in files(&bytes)? {
        let name = name_of(&file.url);
        let path = Path::new(folder).join(name);
        let size = std::fs::metadata(&path).map(|d| d.len()).ok();
        let sum = sha256_file(&path).ok();
        if size == Some(file.size) && sum.as_deref() == Some(file.sha256.as_str()) {
            said.push(format!("ok   {what:<6} {name}  {} bytes", file.size));
        } else if size.is_none() {
            wrong.push(format!("MISSING  {what} {name}"));
        } else {
            wrong.push(format!(
                "WRONG    {what} {name}: the list says {} bytes, sha256 {}",
                file.size, file.sha256
            ));
        }
    }
    if wrong.is_empty() {
        Ok(said.join("\n"))
    } else {
        said.extend(wrong);
        Err(format!(
            "the files do not fit the list\n{}",
            said.join("\n")
        ))
    }
}

/// `offcut-release names`: one line per file the list names, for the
/// upload script: `<what> <file name> <size> <sha256> <address>`.
pub fn names(list: &str) -> Result<String, String> {
    let bytes = std::fs::read(list).map_err(|e| format!("{list}: {e}"))?;
    let lines: Vec<String> = files(&bytes)?
        .iter()
        .map(|(what, f)| {
            format!(
                "{what} {} {} {} {}",
                name_of(&f.url),
                f.size,
                f.sha256,
                f.url
            )
        })
        .collect();
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEEDED: [&str; 14] = [
        "in",
        "out.json",
        "--serial",
        "4",
        "--base",
        "https://files.example/helper/v1",
        "--helper",
        "0.1.1",
        "--min-version",
        "0.1.0",
        "--deno",
        "2.9.9",
        "--ffmpeg",
        "9.0.3",
    ];

    fn with(extra: &[&'static str]) -> Result<ListArgs, String> {
        let mut args = NEEDED.to_vec();
        args.extend_from_slice(extra);
        ListArgs::parse(&args)
    }

    #[test]
    fn the_switches_are_read_and_the_needed_ones_are_needed() {
        let a = with(&[
            "--blocked",
            "0.1.0,0.0.9",
            "--setup",
            "0.1.1",
            "--ytdlp-pin",
            "2026.12.12",
        ]);
        let a = a.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((a.serial, a.helper.as_str()), (4, "0.1.1"));
        assert_eq!(a.blocked, ["0.1.0", "0.0.9"]);
        assert_eq!(a.setup.as_deref(), Some("0.1.1"));
        assert_eq!(a.ytdlp_pin.as_deref(), Some("2026.12.12"));
        // Each needed switch, left out in turn.
        for at in (2..NEEDED.len()).step_by(2) {
            let mut args = NEEDED.to_vec();
            args.drain(at..at + 2);
            assert!(ListArgs::parse(&args).is_err(), "without {}", NEEDED[at]);
        }
        assert!(with(&["--serial", "5"]).is_err(), "twice");
        assert!(with(&["--colour", "red"]).is_err());
        assert!(with(&["--setup"]).is_err(), "no value");
    }

    #[test]
    fn a_version_or_an_address_that_could_break_the_list_is_refused() {
        for bad in ["0.1.0 ", "soon", "1.0\",\"x\":\"", "", "1..2"] {
            assert!(with(&["--setup", bad]).is_err(), "{bad:?}");
        }
        for bad in [
            "http://files.example/helper/v1",
            "https://files.example/helper/v1/",
            "https://files.example/a b",
            "https://files.example/a\"b",
            "ftp://files.example",
        ] {
            assert!(base(bad).is_err(), "{bad:?}");
        }
        assert!(base("http://127.0.0.1:8080/helper/v1").is_ok());
        assert!(
            ListArgs::parse(&["in", "out.json", "--serial", "0"]).is_err(),
            "serial 0"
        );
    }
}
