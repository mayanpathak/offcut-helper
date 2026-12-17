//! The founder's signing tool (plan §3 "Updates and releases", H14, H16). It
//! runs on the founder's own PC only and is never shipped.
//!
//! ```text
//! offcut-release keygen <private key file>      make a key; prints the public key
//! offcut-release public <private key file>      print the public key again
//! offcut-release list   <folder> <list> --serial N --base URL --helper V
//!                       --min-version V --deno V --ffmpeg V [--blocked a,b]
//!                       [--setup V] [--ytdlp-min V] [--ytdlp-blocked a,b] [--ytdlp-pin V]
//!                                               write an update list from the files in
//!                                               <folder>: sizes and sums are read, not typed
//! offcut-release check  <list> <folder>         every file the list names is in <folder>,
//!                                               with the size and SHA-256 the list says
//! offcut-release names  <list>                  the files a list names, one a line
//! offcut-release sign   <list> <private key file> [<record>]
//!                                               write <list>.sig; the list must be one a
//!                                               helper can read. <record> is the file that
//!                                               keeps every serial signed: with it, a serial
//!                                               is never signed twice and never goes down
//! offcut-release verify <list> [<public key>]   check <list>.sig (default: the built-in key)
//! ```
//!
//! The private key is 32 random bytes from Windows, kept as 64 hex
//! characters in a file that never leaves the founder's PC and its backups.
//! It is never printed. Whoever holds it can publish updates; if it is
//! lost, installed helpers can never be updated again.
//!
//! **The key built into the helper signs only a real release list**: the
//! record of serials is then required, and every file the list names must be
//! under the real update address. A test list is signed with a throwaway key.

mod list;

use std::path::Path;
use std::process::ExitCode;

use ed25519_dalek::{Signer, SigningKey};
use helper_core::manifest::{Manifest, PUBLIC_KEY_HEX, key_from_hex, signed_by};
use helper_core::sys::{random_bytes, sha256_file};
use helper_core::update::UPDATE_BASE;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_key(path: &str) -> Result<SigningKey, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let seed = key_from_hex(&text).ok_or_else(|| format!("{path} is not a private key file"))?;
    Ok(SigningKey::from_bytes(&seed))
}

fn keygen(path: &str) -> Result<(), String> {
    if Path::new(path).exists() {
        return Err(format!("{path} already exists; a key is never overwritten"));
    }
    let seed: [u8; 32] = random_bytes().map_err(|e| e.to_string())?;
    let key = SigningKey::from_bytes(&seed);
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, format!("{}\n", hex(&seed))).map_err(|e| format!("{path}: {e}"))?;
    println!("{}", hex(&key.verifying_key().to_bytes()));
    Ok(())
}

/// The highest serial in the record; 0 for a record that does not exist
/// yet. A line that cannot be read is an error: the tool never guesses.
fn last_serial(record: &str) -> Result<u64, String> {
    let text = match std::fs::read_to_string(record) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("{record}: {e}")),
    };
    let mut last = 0;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let serial = line
            .strip_prefix("serial=")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or_else(|| format!("{record}: a line that is not a signed serial: {line:?}"))?;
        last = last.max(serial);
    }
    Ok(last)
}

/// What the key built into the helper may sign: only with the record of
/// serials, and only a list whose every file is under the real address.
fn founder_key_rules(bytes: &[u8], record: Option<&str>) -> Result<(), String> {
    if record.is_none() {
        return Err(
            "this is the key built into the helper: it signs only with the record of serials \
             (offcut-release sign <list> <key> <record>)"
                .into(),
        );
    }
    let real = format!("{UPDATE_BASE}/");
    for (what, file) in list::files(bytes)? {
        if !file.url.starts_with(&real) {
            return Err(format!(
                "this is the key built into the helper: it signs only a real release list, \
                 and the {what} file is not under {UPDATE_BASE}"
            ));
        }
    }
    Ok(())
}

fn sign(file: &str, key_path: &str, record: Option<&str>) -> Result<(), String> {
    let key = read_key(key_path)?;
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let signature = hex(&key.sign(&bytes).to_bytes());
    // Checked as a helper will check it, before anything is written: a list
    // no helper can read must never be published.
    let public = key.verifying_key().to_bytes();
    let list = Manifest::verified(&bytes, &signature, &public)
        .map_err(|e| format!("{file} is not an update list a helper can read ({e:?})"))?;
    let founders = key_from_hex(PUBLIC_KEY_HEX) == Some(public);
    if founders {
        founder_key_rules(&bytes, record)?;
    }
    if let Some(record) = record {
        let last = last_serial(record)?;
        if list.serial <= last {
            return Err(format!(
                "serial {} is not above the last one signed ({last}, in {record}): a serial is never signed twice",
                list.serial
            ));
        }
    }
    let out = format!("{file}.sig");
    std::fs::write(&out, format!("{signature}\n")).map_err(|e| format!("{out}: {e}"))?;
    if let Some(record) = record {
        let kept = keep(record, &list, file);
        if let Err(e) = kept {
            // Unrecorded means unsigned: the signature does not stay.
            let _ = std::fs::remove_file(&out);
            return Err(e);
        }
    }
    println!(
        "signed: serial {}, helper {} (lowest allowed {}), Deno {}, ffmpeg {}",
        list.serial,
        list.helper.version,
        list.helper.min_version,
        list.deno.version,
        list.ffmpeg.version
    );
    if !founders {
        println!(
            "NOTE: this is not the key built into the helper; no installed helper will accept it"
        );
    }
    println!("{out}");
    Ok(())
}

/// One more line in the record of serials.
fn keep(record: &str, list: &Manifest, file: &str) -> Result<(), String> {
    use std::io::Write;
    let sum = sha256_file(Path::new(file)).map_err(|e| format!("{file}: {e}"))?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let blocked = if list.helper.blocked.is_empty() {
        "-".to_string()
    } else {
        list.helper.blocked.join(",")
    };
    let line = format!(
        "serial={} helper={} min={} blocked={} list_sha256={} unix_time={}\n",
        list.serial, list.helper.version, list.helper.min_version, blocked, sum, time
    );
    if let Some(parent) = Path::new(record).parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{record}: {e}"))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(record)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .map_err(|e| format!("{record}: {e}"))
}

fn verify(file: &str, public: Option<&str>) -> Result<(), String> {
    let key = key_from_hex(public.unwrap_or(PUBLIC_KEY_HEX)).ok_or("not a public key")?;
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let sig =
        std::fs::read_to_string(format!("{file}.sig")).map_err(|e| format!("{file}.sig: {e}"))?;
    if signed_by(&key, &bytes, &sig) {
        println!("signature good");
        Ok(())
    } else {
        Err("signature BAD".into())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["keygen", path] => keygen(path),
        ["public", path] => {
            read_key(path).map(|k| println!("{}", hex(&k.verifying_key().to_bytes())))
        }
        ["list", rest @ ..] => list::ListArgs::parse(rest)
            .and_then(|a| list::write(&a))
            .map(|said| println!("{said}")),
        ["check", file, folder] => list::check(file, folder).map(|said| println!("{said}")),
        ["names", file] => list::names(file).map(|said| println!("{said}")),
        ["sign", file, key] => sign(file, key, None),
        ["sign", file, key, record] => sign(file, key, Some(record)),
        ["verify", file] => verify(file, None),
        ["verify", file, public] => verify(file, Some(public)),
        _ => Err("usage: offcut-release keygen|public|list|check|names|sign|verify … (see the top of crates/release-tool/src/main.rs)".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("offcut-release: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6";

    fn list_at(base: &str, setup_base: &str) -> String {
        let file = |name: &str| format!(r#"{{"url":"{base}/{name}","size":10,"sha256":"{SUM}"}}"#);
        format!(
            r#"{{"format":1,"serial":7,
  "helper":{{"version":"0.2.0","min_version":"0.1.0","blocked":[],"file":{}}},
  "ytdlp":{{}},
  "deno":{{"version":"2.9.9","file":{}}},
  "ffmpeg":{{"version":"9.0.3","file":{}}},
  "setup":{{"version":"0.2.0","file":{{"url":"{setup_base}/s.exe","size":10,"sha256":"{SUM}"}}}}}}"#,
            file("h.exe"),
            file("d.exe"),
            file("f.exe")
        )
    }

    #[test]
    fn the_built_in_key_signs_only_a_real_release_list_with_the_record() {
        let real = list_at(UPDATE_BASE, UPDATE_BASE);
        assert!(founder_key_rules(real.as_bytes(), Some("record.txt")).is_ok());
        let said = founder_key_rules(real.as_bytes(), None)
            .err()
            .unwrap_or_default();
        assert!(said.contains("record of serials"), "{said}");
        // A rehearsal list, a look-alike host, and a setup file elsewhere.
        let lookalike = format!("{}.example", UPDATE_BASE.replace("/helper/v1", ""));
        for (base, setup) in [
            ("http://127.0.0.1:8080/helper/v1", UPDATE_BASE),
            (lookalike.as_str(), UPDATE_BASE),
            (UPDATE_BASE, "https://elsewhere.example"),
            (
                "https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1-test",
                UPDATE_BASE,
            ),
        ] {
            let text = list_at(base, setup);
            let said = founder_key_rules(text.as_bytes(), Some("record.txt"))
                .err()
                .unwrap_or_default();
            assert!(said.contains("only a real release list"), "{base}: {said}");
        }
    }

    #[test]
    fn the_record_gives_the_highest_serial_and_never_guesses() {
        let dir = std::env::temp_dir().join(format!("offcut-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let record = dir.join("serials.txt");
        let path = record.to_str().unwrap_or_else(|| panic!("path"));
        assert_eq!(last_serial(path), Ok(0), "no record yet");
        std::fs::write(
            &record,
            "# the record\nserial=2 helper=0.1.0\n\nserial=9 x\nserial=4 y\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(last_serial(path), Ok(9));
        std::fs::write(&record, "serial=2 helper=0.1.0\nseria1=3\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(last_serial(path).is_err(), "a damaged line");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
