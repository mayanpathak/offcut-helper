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

/// One call as an allowed page would make it: the status and the whole answer.
fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{e}"));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://localhost:5173\r\n\
         X-Offcut-Helper: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    let status = answer
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    (status, answer)
}

fn hello_status(port: u16) -> u16 {
    call(port, "GET", "/v1/hello", "").0
}

/// The value of `"key":"…"` in a JSON answer.
fn field(answer: &str, key: &str) -> String {
    let mark = format!("\"{key}\":\"");
    let at = answer
        .find(&mark)
        .unwrap_or_else(|| panic!("no {key} in {answer}"));
    answer[at + mark.len()..]
        .chars()
        .take_while(|c| *c != '"')
        .collect()
}

/// Runs the helper with one of the setup program's switches against the copy
/// holding `name`, and returns its exit code.
fn ask(switch: &str, name: &str) -> Option<i32> {
    let mut asker = Command::new(EXE)
        .args([switch, "--instance", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn: {e}"));
    wait(&mut asker, Duration::from_secs(30))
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

#[test]
fn asked_to_quit_when_no_copy_runs_the_answer_is_done() {
    let name = lock("nobody");
    assert_eq!(ask("--quit-if-idle", &name), Some(0));
    assert_eq!(ask("--quit", &name), Some(0));
}

#[test]
fn an_idle_copy_quits_when_the_setup_program_asks() {
    // Once without a tray and once with it (the tray's loop must end too).
    for (tag, tray) in [("polite", false), ("polite-tray", true)] {
        let name = lock(tag);
        let mut args = vec!["--instance", &name, "--port", "0", "--idle-seconds", "60"];
        if !tray {
            args.push("--no-tray");
        }
        let (mut child, port) = spawn(&args);
        assert_eq!(hello_status(port), 200);
        assert_eq!(ask("--quit-if-idle", &name), Some(0), "{tag}");
        assert_eq!(wait(&mut child, Duration::from_secs(5)), Some(0), "{tag}");
    }
}

#[test]
fn a_busy_copy_stays_for_a_polite_ask_and_quits_for_a_firm_one() {
    let name = lock("busy");
    let (mut child, port) = spawn(&[
        "--fake",
        "--instance",
        &name,
        "--port",
        "0",
        "--no-tray",
        "--idle-seconds",
        "60",
    ]);
    // A slow download (contract §10): the job is still running when asked.
    let (status, probe) = call(
        port,
        "POST",
        "/v1/probe",
        r#"{"url":"https://youtu.be/FAKEslow001"}"#,
    );
    assert_eq!(status, 200, "{probe}");
    let body = format!(
        r#"{{"probe_id":"{}","height":720,"accept":["avc1"],"max_duration_ms":3600000}}"#,
        field(&probe, "probe_id")
    );
    let (status, job) = call(port, "POST", "/v1/jobs", &body);
    assert_eq!(status, 201, "{job}");

    // The setup program's ask: refused, and the helper goes on serving.
    assert_eq!(ask("--quit-if-idle", &name), Some(3));
    let path = format!("/v1/jobs/{}", field(&job, "job_id"));
    let (status, state) = call(port, "GET", &path, "");
    assert_eq!(status, 200);
    assert_eq!(field(&state, "state"), "downloading", "{state}");

    // The uninstaller's ask: the job is cancelled and the helper quits.
    assert_eq!(ask("--quit", &name), Some(0));
    assert_eq!(wait(&mut child, Duration::from_secs(5)), Some(0));
}
