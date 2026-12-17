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

/// The folder a release is made from: four small files under their
/// release names.
fn release_folder(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
    for (name, bytes) in [
        ("offcut-helper-0.1.1.exe", &b"the helper"[..]),
        ("deno-2.9.9.exe", b"deno"),
        ("ffmpeg-9.0.3.exe", b"ffmpeg, a little longer"),
        ("OffcutHelperSetup-0.1.1.exe", b"setup"),
    ] {
        std::fs::write(dir.join(name), bytes).unwrap_or_else(|e| panic!("{e}"));
    }
}

fn list_args<'a>(folder: &'a str, out: &'a str, serial: &'a str) -> Vec<&'a str> {
    vec![
        "list",
        folder,
        out,
        "--serial",
        serial,
        "--base",
        "http://127.0.0.1:9/helper/v1",
        "--helper",
        "0.1.1",
        "--min-version",
        "0.1.0",
        "--blocked",
        "0.1.0",
        "--deno",
        "2.9.9",
        "--ffmpeg",
        "9.0.3",
        "--setup",
        "0.1.1",
        "--ytdlp-pin",
        "2026.12.12",
    ]
}

#[test]
fn a_list_is_written_from_the_files_and_the_files_are_checked_against_it() {
    let dir = std::env::temp_dir().join(format!("offcut-release-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files = dir.join("files");
    release_folder(&files);
    let out = dir.join("manifest.json");

    let (code, said) = run(&list_args(s(&files), s(&out), "3"));
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("serial 3, helper 0.1.1 (lowest allowed 0.1.0, withdrawn [\"0.1.0\"])"),
        "{said}"
    );
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    // Sizes and sums are the files' own.
    assert!(text.contains(
        r#""url": "http://127.0.0.1:9/helper/v1/offcut-helper-0.1.1.exe", "size": 10, "sha256": ""#
    ));
    assert!(text.contains(r#""pin": "2026.12.12""#));
    assert!(text.contains(r#""setup": {"#));
    // A list is never overwritten.
    let (code, said) = run(&list_args(s(&files), s(&out), "4"));
    assert_eq!(code, Some(1));
    assert!(said.contains("never overwritten"), "{said}");

    // The files fit the list; the names come out for the upload.
    let (code, said) = run(&["check", s(&out), s(&files)]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(said.lines().count(), 4, "{said}");
    let (code, said) = run(&["names", s(&out)]);
    assert_eq!(code, Some(0));
    assert!(
        said.contains("setup OffcutHelperSetup-0.1.1.exe 5 "),
        "{said}"
    );
    assert!(
        said.contains("helper offcut-helper-0.1.1.exe 10 "),
        "{said}"
    );

    // One changed byte, same size: named. A missing file: named.
    std::fs::write(files.join("deno-2.9.9.exe"), b"den0").unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_file(files.join("OffcutHelperSetup-0.1.1.exe"))
        .unwrap_or_else(|e| panic!("{e}"));
    let (code, said) = run(&["check", s(&out), s(&files)]);
    assert_eq!(code, Some(1));
    assert!(said.contains("WRONG    deno deno-2.9.9.exe"), "{said}");
    assert!(
        said.contains("MISSING  setup OffcutHelperSetup-0.1.1.exe"),
        "{said}"
    );
    assert!(said.contains("ok   helper"), "{said}");

    // A file that is not there: no list is written.
    let other = dir.join("other.json");
    let (code, said) = run(&list_args(s(&files), s(&other), "4"));
    assert_eq!(code, Some(1), "{said}");
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_the_record_a_serial_is_never_signed_twice_and_never_goes_down() {
    let dir = std::env::temp_dir().join(format!("offcut-release-record-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files = dir.join("files");
    release_folder(&files);
    let key = dir.join("key.txt");
    let record = dir.join("kept").join("signed-serials.txt");
    assert_eq!(run(&["keygen", s(&key)]).0, Some(0));

    let sign = |serial: &str| {
        let out = dir.join(format!("manifest-{serial}.json"));
        let _ = std::fs::remove_file(&out);
        let (code, said) = run(&list_args(s(&files), s(&out), serial));
        assert_eq!(code, Some(0), "{said}");
        let (code, said) = run(&["sign", s(&out), s(&key), s(&record)]);
        let signed = Path::new(&format!("{}.sig", s(&out))).exists();
        (code, said, signed)
    };
    let (code, said, signed) = sign("2");
    assert_eq!((code, signed), (Some(0), true), "{said}");
    // The same serial again, and a lower one: refused, and no signature is left.
    std::fs::remove_file(dir.join("manifest-2.json.sig")).unwrap_or_else(|e| panic!("{e}"));
    for serial in ["2", "1"] {
        let (code, said, signed) = sign(serial);
        assert_eq!((code, signed), (Some(1), false), "{said}");
        assert!(said.contains("never signed twice"), "{said}");
    }
    let (code, said, signed) = sign("5");
    assert_eq!((code, signed), (Some(0), true), "{said}");
    let kept = std::fs::read_to_string(&record).unwrap_or_default();
    let lines: Vec<&str> = kept.lines().collect();
    assert_eq!(lines.len(), 2, "{kept}");
    assert!(lines[0].starts_with("serial=2 helper=0.1.1 min=0.1.0 blocked=0.1.0 list_sha256="));
    assert!(lines[1].starts_with("serial=5 "));
    // A record that cannot be read stops the signing.
    std::fs::write(&record, "who knows\n").unwrap_or_else(|e| panic!("{e}"));
    let (code, _, signed) = sign("9");
    assert_eq!((code, signed), (Some(1), false));
    let _ = std::fs::remove_dir_all(&dir);
}
