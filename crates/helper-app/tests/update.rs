//! The helper replacing itself (H14), with the real program: a copy of it
//! in its own folder is told where to look for updates (a site on
//! 127.0.0.1, a list signed with a test key), the "page" asks for the
//! update, and the helper fetches the new program, puts it in its own
//! place while running, starts it and leaves. The new copy answers on the
//! same port. No Internet.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ed25519_dalek::{Signer, SigningKey};
use helper_core::sys::sha256_file;

const EXE: &str = env!("CARGO_BIN_EXE_offcut-helper");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Serves the files of `dir` under `/u/`; anything else is not there.
fn site(dir: PathBuf) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let dir = Arc::new(dir);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let dir = Arc::clone(&dir);
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut reader = BufReader::new(&mut s);
                let _ = reader.read_line(&mut line);
                // The rest of the head.
                let mut rest = String::new();
                while reader.read_line(&mut rest).is_ok_and(|n| n > 2) {
                    rest.clear();
                }
                let path = line.split(' ').nth(1).unwrap_or("");
                let body = path
                    .strip_prefix("/u/")
                    .filter(|name| !name.contains(['/', '\\']) && !name.contains(".."))
                    .and_then(|name| std::fs::read(dir.join(name)).ok());
                let head = match &body {
                    Some(b) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    ),
                    None => {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    }
                };
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body.unwrap_or_default());
                let _ = s.flush();
            });
        }
    });
    port
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// One call as an allowed page would make it; `None` when nothing answers.
fn call(port: u16, method: &str, path: &str) -> Option<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://localhost:5173\r\n\
         X-Offcut-Helper: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    let status = answer.split(' ').nth(1)?.parse().ok()?;
    Some((status, answer))
}

fn until(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < limit, "waited for: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

#[test]
fn an_asked_helper_replaces_itself_and_comes_back_on_the_same_port() {
    let root = std::env::temp_dir().join(format!("helper-self-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (install, served) = (root.join("install"), root.join("served"));
    std::fs::create_dir_all(&install).unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir_all(&served).unwrap_or_else(|e| panic!("{e}"));

    // The installed program, and the "new version": the same program with
    // a few bytes after its end, so the two can be told apart.
    let exe = install.join("offcut-helper.exe");
    std::fs::copy(EXE, &exe).unwrap_or_else(|e| panic!("{e}"));
    let old = read(&exe);
    let mut new = old.clone();
    new.extend_from_slice(b"\nthe new version\n");
    let new_file = served.join("helper.exe");
    std::fs::write(&new_file, &new).unwrap_or_else(|e| panic!("{e}"));
    let sum = sha256_file(&new_file).unwrap_or_else(|e| panic!("{e}"));

    let site_port = site(served.clone());
    let base = format!("http://127.0.0.1:{site_port}/u");
    // The tools' entries point at files that are not there: their part of
    // the round fails, and the helper's own part must go on all the same.
    let zeros = "0".repeat(64);
    let list = format!(
        r#"{{"format":1,"serial":1,
  "helper":{{"version":"9.9.9","min_version":"0.1.0","blocked":[],
            "file":{{"url":"{base}/helper.exe","size":{},"sha256":"{sum}"}}}},
  "ytdlp":{{}},
  "deno":{{"version":"2.9.9","file":{{"url":"{base}/none-d","size":1,"sha256":"{zeros}"}}}},
  "ffmpeg":{{"version":"9.0.3","file":{{"url":"{base}/none-f","size":1,"sha256":"{zeros}"}}}}}}"#,
        new.len()
    );
    let key = SigningKey::from_bytes(&[11u8; 32]);
    std::fs::write(served.join("manifest.json"), &list).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(
        served.join("manifest.json.sig"),
        hex(&key.sign(list.as_bytes()).to_bytes()),
    )
    .unwrap_or_else(|e| panic!("{e}"));

    let port = free_port();
    let name = format!("OffcutHelperTest-selfupdate-{}", std::process::id());
    let mut first = Command::new(&exe)
        .args(["--fake", "--no-tray", "--idle-seconds", "120"])
        .args(["--port", &port.to_string(), "--instance", &name])
        .args(["--update-base", &base])
        .args(["--update-key", &hex(&key.verifying_key().to_bytes())])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn: {e}"));
    until("the helper", Duration::from_secs(20), || {
        call(port, "GET", "/v1/hello").is_some_and(|(status, _)| status == 200)
    });

    // The page asks for the update.
    let asked = call(port, "POST", "/v1/update").map(|(status, _)| status);
    assert_eq!(asked, Some(202));

    // The first copy leaves by itself, having put the new program in place…
    until("the old copy to leave", Duration::from_secs(60), || {
        matches!(first.try_wait(), Ok(Some(_)))
    });
    assert!(read(&exe) == new, "the program file is the new version");
    // …and the new copy answers on the same port, and sweeps the old file.
    until("the new copy", Duration::from_secs(30), || {
        call(port, "GET", "/v1/hello").is_some_and(|(status, _)| status == 200)
    });
    let old_file = install.join("offcut-helper.old.exe");
    until("the sweep", Duration::from_secs(10), || !old_file.exists());

    // The new copy is asked to quit as the uninstaller asks.
    let quit = Command::new(&exe)
        .args(["--quit", "--instance", &name])
        .status()
        .ok()
        .and_then(|s| s.code());
    assert_eq!(quit, Some(0));
    until("the new copy to leave", Duration::from_secs(20), || {
        call(port, "GET", "/v1/hello").is_none()
    });
    let _ = std::fs::remove_dir_all(&root);
}
