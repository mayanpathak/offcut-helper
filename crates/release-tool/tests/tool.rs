//! The founder's signing tool, run as a program: a key is made once and
//! never printed, a good list is signed and verifies, a changed or
//! unreadable list does not.

use std::path::Path;
use std::process::Command;

const EXE: &str = env!("CARGO_BIN_EXE_offcut-release");

/// Runs the tool: (exit code, what it printed).
fn run(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(EXE)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("run: {e}"));
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code(), text)
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap_or_else(|| panic!("path"))
}

const SUM: &str = "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6";

fn list(format: u32) -> String {
    let file = format!(r#"{{"url":"https://example.invalid/x","size":10,"sha256":"{SUM}"}}"#);
    format!(
        r#"{{"format":{format},"serial":7,
  "helper":{{"version":"0.2.0","min_version":"0.1.0","blocked":[],"file":{file}}},
  "ytdlp":{{}},
  "deno":{{"version":"2.9.9","file":{file}}},
  "ffmpeg":{{"version":"9.0.3","file":{file}}}}}"#
    )
}

#[test]
fn a_key_is_made_once_and_a_list_is_signed_and_checked() {
    let dir = std::env::temp_dir().join(format!("offcut-release-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let key = dir.join("keys").join("private.txt");
    let file = dir.join("manifest.json");

    let (code, public) = run(&["keygen", s(&key)]);
    let public = public.trim().to_string();
    assert_eq!((code, public.len()), (Some(0), 64));
    let private = std::fs::read_to_string(&key).unwrap_or_default();
    assert_eq!(private.trim().len(), 64);
    assert_ne!(
        private.trim(),
        public,
        "the public key is not the private one"
    );
    // Asking again prints the same public key; a second key is refused.
    assert_eq!(run(&["public", s(&key)]), (Some(0), format!("{public}\n")));
    let (code, said) = run(&["keygen", s(&key)]);
    assert_eq!(code, Some(1));
    assert!(said.contains("never overwritten"));
    assert_eq!(std::fs::read_to_string(&key).unwrap_or_default(), private);

    // A good list.
    std::fs::write(&file, list(1)).unwrap_or_else(|e| panic!("{e}"));
    let (code, said) = run(&["sign", s(&file), s(&key)]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("serial 7, helper 0.2.0"));
    assert!(said.contains("not the key built into the helper"));
    assert!(
        !said.contains(private.trim()),
        "the private key is never printed"
    );
    assert_eq!(run(&["verify", s(&file), &public]).0, Some(0));
    // The built-in key is another one: with it, this signature is bad.
    assert_eq!(run(&["verify", s(&file)]).0, Some(1));
    // One changed character.
    std::fs::write(&file, list(1).replace("0.2.0", "0.2.1")).unwrap_or_else(|e| panic!("{e}"));
    let (code, said) = run(&["verify", s(&file), &public]);
    assert_eq!(code, Some(1));
    assert!(said.contains("BAD"));

    // A list no helper could read is not signed at all.
    let bad = dir.join("bad.json");
    for text in [list(2), "{}".to_string(), list(1).replace("0.1.0", "soon")] {
        std::fs::write(&bad, text).unwrap_or_else(|e| panic!("{e}"));
        let (code, said) = run(&["sign", s(&bad), s(&key)]);
        assert_eq!(code, Some(1), "{said}");
        assert!(!dir.join("bad.json.sig").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
