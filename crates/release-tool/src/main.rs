//! The founder's signing tool (plan §3 "Updates and releases", H14). It runs
//! on the founder's own PC only and is never shipped.
//!
//! ```text
//! offcut-release keygen <private key file>      make a key; prints the public key
//! offcut-release public <private key file>      print the public key again
//! offcut-release sign   <file> <private key file>   write <file>.sig; the file must be
//!                                               an update list a helper can read
//! offcut-release verify <file> [<public key>]   check <file>.sig (default: the built-in key)
//! ```
//!
//! The private key is 32 random bytes from Windows, kept as 64 hex
//! characters in a file that never leaves the founder's PC and its backups.
//! It is never printed. Whoever holds it can publish updates; if it is
//! lost, installed helpers can never be updated again.

use std::path::Path;
use std::process::ExitCode;

use ed25519_dalek::{Signer, SigningKey};
use helper_core::manifest::{Manifest, PUBLIC_KEY_HEX, key_from_hex, signed_by};
use helper_core::sys::random_bytes;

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

fn sign(file: &str, key_path: &str) -> Result<(), String> {
    let key = read_key(key_path)?;
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let signature = hex(&key.sign(&bytes).to_bytes());
    // Checked as a helper will check it, before anything is written: a list
    // no helper can read must never be published.
    let public = key.verifying_key().to_bytes();
    let list = Manifest::verified(&bytes, &signature, &public)
        .map_err(|e| format!("{file} is not an update list a helper can read ({e:?})"))?;
    let out = format!("{file}.sig");
    std::fs::write(&out, format!("{signature}\n")).map_err(|e| format!("{out}: {e}"))?;
    println!(
        "signed: serial {}, helper {} (lowest allowed {}), Deno {}, ffmpeg {}",
        list.serial,
        list.helper.version,
        list.helper.min_version,
        list.deno.version,
        list.ffmpeg.version
    );
    if key_from_hex(PUBLIC_KEY_HEX) != Some(public) {
        println!(
            "NOTE: this is not the key built into the helper; no installed helper will accept it"
        );
    }
    println!("{out}");
    Ok(())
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
        ["sign", file, key] => sign(file, key),
        ["verify", file] => verify(file, None),
        ["verify", file, public] => verify(file, Some(public)),
        _ => Err("usage: offcut-release keygen|public|sign|verify … (see the top of crates/release-tool/src/main.rs)".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("offcut-release: {e}");
            ExitCode::from(1)
        }
    }
}
