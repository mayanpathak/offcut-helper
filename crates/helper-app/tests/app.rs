//! The helper as a program (H5): the exact start link, one copy per
//! session, the idle quit (with and without the tray), and the developer
//! link switch. Every copy uses its own lock name and `--port 0`, so tests
//! run side by side and never touch the contract's three ports.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const EXE: &str = env!("CARGO_BIN_EXE_offcut-helper");

fn lock(name: &str) -> String {
    format!("OffcutHelperTest-{name}-{}", std::process::id())
}

/// Starts a copy and returns it with the port it printed.
fn spawn(extra: &[&str]) -> (Child, u16) {
    let mut child = Command::new(EXE)
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn: {e}"));
    let out = child.stdout.take().unwrap_or_else(|| panic!("no stdout"));
    let mut line = String::new();
    let _ = BufReader::new(out).read_line(&mut line);
    let port = line
        .trim()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("no port in {line:?}"));
    (child, port)
}

/// Waits up to `limit` for the copy to exit; kills it if it does not.
fn wait(child: &mut Child, limit: Duration) -> Option<i32> {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn hello_status(port: u16) -> u16 {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "GET /v1/hello HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://localhost:5173\r\n\
         X-Offcut-Helper: 1\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    answer
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

#[test]
fn any_link_but_the_start_link_is_refused_before_anything_starts() {
    for link in [
        "offcut-helper://start?x=1",
        "offcut-helper://stop",
        "offcut-helper:start",
    ] {
        let status = Command::new(EXE)
            .args([link, "--instance", &lock("bad"), "--port", "0", "--no-tray"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(status.code(), Some(2), "{link}");
    }
}

#[test]
fn started_by_the_link_it_serves_hello() {
    let name = lock("link");
    let (mut child, port) = spawn(&[
        "offcut-helper://start/",
        "--instance",
        &name,
        "--port",
        "0",
        "--no-tray",
        "--idle-seconds",
        "60",
    ]);
    assert_eq!(hello_status(port), 200);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn a_second_copy_gives_way_to_the_first() {
    let name = lock("second");
    let args = ["--instance", &name, "--port", "0", "--no-tray"];
    let (mut first, port) = spawn(&[&args[..], &["--idle-seconds", "60"]].concat());
    let started = Instant::now();
    let mut second = Command::new(EXE)
        .args(["offcut-helper://start"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(wait(&mut second, Duration::from_secs(10)), Some(0));
    // It waited for a quitting first copy, then gave way; it never served.
    assert!(started.elapsed() >= Duration::from_millis(1500));
    let mut printed = String::new();
    if let Some(mut out) = second.stdout.take() {
        let _ = out.read_to_string(&mut printed);
    }
    assert!(printed.is_empty(), "{printed:?}");
    // The first still serves.
    assert_eq!(hello_status(port), 200);
    let _ = first.kill();
    let _ = first.wait();
}

#[test]
fn it_quits_by_itself_when_idle_without_a_tray() {
    let (mut child, _) = spawn(&[
        "--instance",
        &lock("idle"),
        "--port",
        "0",
        "--no-tray",
        "--idle-seconds",
        "1",
    ]);
    assert_eq!(wait(&mut child, Duration::from_secs(10)), Some(0));
}

#[test]
fn it_quits_by_itself_when_idle_with_the_tray() {
    // Where Windows offers no tray (a service session), the helper runs
    // without one and still quits: either way it exits 0.
    let (mut child, _) = spawn(&[
        "--instance",
        &lock("tray"),
        "--port",
        "0",
        "--idle-seconds",
        "1",
    ]);
    assert_eq!(wait(&mut child, Duration::from_secs(10)), Some(0));
}

#[test]
fn a_copy_that_has_quit_frees_the_lock() {
    let name = lock("again");
    let args = ["--instance", &name, "--port", "0", "--no-tray"];
    let (mut first, _) = spawn(&[&args[..], &["--idle-seconds", "1"]].concat());
    assert_eq!(wait(&mut first, Duration::from_secs(10)), Some(0));
    let (mut next, port) = spawn(&[&args[..], &["--idle-seconds", "60"]].concat());
    assert_eq!(hello_status(port), 200);
    let _ = next.kill();
    let _ = next.wait();
}

fn reg_query(key: &str) -> Option<String> {
    let out = Command::new("reg")
        .args([
            "query",
            &format!("HKCU\\Software\\Classes\\{key}\\shell\\open\\command"),
            "/ve",
        ])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn the_developer_switch_registers_and_removes_the_link() {
    let key = format!("offcut-helper-test-{}", std::process::id());
    let run = |switch: &str| {
        Command::new(EXE)
            .args([switch, "--link-key", &key])
            .status()
            .ok()
            .and_then(|s| s.code())
    };
    assert_eq!(run("--register-link"), Some(0));
    let command = reg_query(&key).unwrap_or_default();
    let unregistered = run("--unregister-link");
    assert!(
        command.contains("offcut-helper.exe\" \"%1\""),
        "{command:?}"
    );
    assert_eq!(unregistered, Some(0));
    assert_eq!(reg_query(&key), None);
    // Removing it twice is fine.
    assert_eq!(run("--unregister-link"), Some(0));
}
