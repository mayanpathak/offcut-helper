//! Tests of `update.rs` against a small site on 127.0.0.1 (no Internet).
//! The "programs" are text files that say their version, and `version_of`
//! reads them: nothing here is ever run.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::*;
use crate::manifest::tests::{public, sign, test_key};
use crate::net::Mode;
use crate::sys::Sha256;

const TEST_KEY: &str = include_str!("../tests/samples/update/test-key.asc");
const SUMS: &[u8] = include_bytes!("../tests/samples/update/test-SHA2-256SUMS");
const SUMS_SIG: &[u8] = include_bytes!("../tests/samples/update/test-SHA2-256SUMS.sig");
/// Says `2026.12.20`; its checksum is the one `SUMS` lists for `yt-dlp.exe`.
const YTDLP_BIN: &[u8] = include_bytes!("../tests/samples/update/test-yt-dlp.bin");

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

/// A site whose answers can change while it runs, and which remembers
/// every path asked for.
struct Site {
    port: u16,
    routes: Routes,
    hits: Arc<Mutex<Vec<String>>>,
}

fn ok(body: &[u8]) -> Vec<u8> {
    let mut r = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

impl Site {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let routes: Routes = Arc::default();
        let hits: Arc<Mutex<Vec<String>>> = Arc::default();
        let (r, h) = (Arc::clone(&routes), Arc::clone(&hits));
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut buf = vec![0u8; 8192];
                let mut head = Vec::new();
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => head.extend_from_slice(&buf[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&head).to_string();
                let path = text.split(' ').nth(1).unwrap_or("").to_string();
                let answer = r
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| {
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    });
                h.lock().unwrap_or_else(PoisonError::into_inner).push(path);
                let _ = s.write_all(&answer);
                let _ = s.flush();
            }
        });
        let site = Self { port, routes, hits };
        // yt-dlp's releases: the newest is 2026.12.20.
        site.put_raw(
            "/yt/latest",
            b"HTTP/1.1 302 Found\r\nLocation: /yt/tag/2026.12.20\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        site.put("/yt/download/2026.12.20/SHA2-256SUMS", SUMS);
        site.put("/yt/download/2026.12.20/SHA2-256SUMS.sig", SUMS_SIG);
        site.put("/yt/download/2026.12.20/yt-dlp.exe", YTDLP_BIN);
        site
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn put_raw(&self, path: &str, answer: &[u8]) {
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.into(), answer.to_vec());
    }

    fn put(&self, path: &str, body: &[u8]) {
        self.put_raw(path, &ok(body));
    }

    fn remove(&self, path: &str) {
        self.routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path);
    }

    fn asked(&self, part: &str) -> usize {
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|p| p.contains(part))
            .count()
    }

    /// Puts a signed list on the site, and the files it names.
    fn publish(&self, r: &Release) {
        let helper = format!("HELPER {}", r.helper);
        let deno = r
            .deno_says
            .map_or_else(|| format!("deno {}\n", r.deno), str::to_string);
        let ffmpeg = "ffmpeg version 9.0.3\n";
        let file = |path: &str, body: &str| {
            self.put(path, body.as_bytes());
            format!(
                r#"{{"url":"{}","size":{},"sha256":"{}"}}"#,
                self.url(path),
                body.len(),
                sha(body.as_bytes())
            )
        };
        let text = format!(
            r#"{{"format":1,"serial":{},
  "helper":{{"version":"{}","min_version":"{}","blocked":[{}],"file":{}}},
  "ytdlp":{},
  "deno":{{"version":"{}","file":{}}},
  "ffmpeg":{{"version":"9.0.3","file":{}}}}}"#,
            r.serial,
            r.helper,
            r.min,
            r.blocked,
            file("/u/helper.exe", &helper),
            r.ytdlp,
            r.deno,
            file("/u/deno.exe", &deno),
            file("/u/ffmpeg.exe", ffmpeg),
        );
        self.put("/u/manifest.json", text.as_bytes());
        let signature = sign(&r.key.clone().unwrap_or_else(test_key), text.as_bytes());
        self.put("/u/manifest.json.sig", signature.as_bytes());
    }
}

struct Release {
    serial: u64,
    helper: &'static str,
    min: &'static str,
    blocked: &'static str,
    ytdlp: &'static str,
    deno: &'static str,
    /// What Deno's file says, when not its listed version.
    deno_says: Option<&'static str>,
    key: Option<ed25519_dalek::SigningKey>,
}

impl Default for Release {
    fn default() -> Self {
        Self {
            serial: 5,
            helper: "0.2.0",
            min: "0.1.0",
            blocked: "",
            ytdlp: "{}",
            deno: "2.9.9",
            deno_says: None,
            key: None,
        }
    }
}

fn sha(bytes: &[u8]) -> String {
    let mut h = Sha256::new().unwrap_or_else(|e| panic!("{e}"));
    h.update(bytes).unwrap_or_else(|e| panic!("{e}"));
    h.finish().unwrap_or_else(|e| panic!("{e}"))
}

fn says(path: &Path, _flag: &str) -> Option<String> {
    crate::tools::parse_version(&String::from_utf8_lossy(&std::fs::read(path).ok()?))
}

/// A helper installed at 0.1.0 with the tools as the bundle has them.
struct Pc {
    root: PathBuf,
    site: Site,
    activity: Arc<Activity>,
    restarts: Arc<AtomicUsize>,
    refreshes: Arc<AtomicUsize>,
}

impl Pc {
    fn new(tag: &str, ytdlp: &str) -> Self {
        let root = std::env::temp_dir().join(format!("update-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let tools = root.join("install").join("tools");
        std::fs::create_dir_all(&tools).unwrap_or_else(|e| panic!("{e}"));
        let put = |path: PathBuf, text: &str| {
            std::fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
        };
        put(root.join("install").join(HELPER_EXE), "HELPER 0.1.0");
        put(tools.join("yt-dlp.exe"), &format!("{ytdlp}\n"));
        put(tools.join("deno.exe"), "deno 2.9.9\n");
        put(tools.join("ffmpeg.exe"), "ffmpeg version 9.0.3\n");
        Self {
            root,
            site: Site::start(),
            activity: Activity::new(),
            restarts: Arc::default(),
            refreshes: Arc::default(),
        }
    }

    /// The helper, started (again).
    fn updater(&self) -> Arc<Updater> {
        self.updater_at(&self.site.url("/u"))
    }

    fn updater_at(&self, base: &str) -> Arc<Updater> {
        let settings = Settings {
            base: base.into(),
            ytdlp_releases: self.site.url("/yt"),
            manifest_key: public(&test_key()),
            ytdlp_keys: pgp::public_keys_armored(TEST_KEY),
            install_dir: self.root.join("install"),
            data_dir: self.root.join("data"),
            current: Version::parse("0.1.0").unwrap_or_else(|| panic!("version")),
            recheck: RECHECK,
            tick: Duration::from_millis(10),
            version_of: says,
        };
        let u = Updater::new(
            settings,
            Client::new(Mode::Loopback),
            Arc::clone(&self.activity),
        );
        let (a, b) = (Arc::clone(&self.restarts), Arc::clone(&self.refreshes));
        u.on_restart(move || {
            a.fetch_add(1, Ordering::SeqCst);
        });
        u.on_refresh(move || {
            b.fetch_add(1, Ordering::SeqCst);
        });
        u
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root.join(rel)).unwrap_or_else(|_| "(missing)".into())
    }

    fn helper(&self) -> String {
        self.read("install/offcut-helper.exe")
    }

    fn update_files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join("data").join("update"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn restarts(&self) -> usize {
        self.restarts.load(Ordering::SeqCst)
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn state(u: &Updater) -> (UpdateState, Option<String>) {
    let s = u.status();
    (s.state, s.version)
}

fn ready() -> (UpdateState, Option<String>) {
    (UpdateState::Ready, Some("0.2.0".into()))
}

fn until(what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "waited for: {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_round_updates_what_is_older_and_keeps_the_new_helper_ready() {
    let pc = Pc::new("round", "2026.12.12");
    pc.site.publish(&Release {
        deno: "2.9.10",
        ..Release::default()
    });
    let u = pc.updater();
    assert_eq!(state(&u), (UpdateState::None, None));
    u.run(false);
    assert_eq!(pc.read("install/tools/deno.exe"), "deno 2.9.10\n");
    assert_eq!(pc.read("install/tools/yt-dlp.exe").as_bytes(), YTDLP_BIN);
    // ffmpeg was already the listed version: not fetched.
    assert_eq!(pc.site.asked("/u/ffmpeg.exe"), 0);
    assert_eq!(pc.refreshes.load(Ordering::SeqCst), 1);
    // The helper is ready but not swapped while it runs, and nobody restarts it.
    assert_eq!(state(&u), ready());
    assert_eq!(pc.helper(), "HELPER 0.1.0");
    assert_eq!(pc.restarts(), 0);
    assert!(!u.helper_outdated());
    assert_eq!(
        pc.update_files(),
        [
            "manifest.json",
            "manifest.json.sig",
            "new-offcut-helper-0.2.0.exe"
        ]
    );
    // A second quiet round inside six hours asks the network nothing.
    let before = pc.site.asked("/");
    u.run(false);
    assert_eq!(pc.site.asked("/"), before);
}

#[test]
fn the_ready_helper_goes_in_at_exit_even_after_a_restart() {
    let pc = Pc::new("exit", "2026.12.20");
    pc.site.publish(&Release::default());
    pc.updater().run(false);
    // Started again with no network: the verified file is still trusted.
    let u = pc.updater_at("http://127.0.0.1:9/u");
    assert_eq!(state(&u), ready());
    assert!(u.apply_on_exit());
    assert_eq!(pc.helper(), "HELPER 0.2.0");
    assert_eq!(pc.read("install/offcut-helper.old.exe"), "HELPER 0.1.0");
    assert!(!u.apply_on_exit(), "only once");
    // The next start sweeps the replaced program.
    let _ = pc.updater_at("http://127.0.0.1:9/u");
    assert_eq!(pc.read("install/offcut-helper.old.exe"), "(missing)");

    // A ready file that was changed on disk is not trusted.
    let pc = Pc::new("exit-tampered", "2026.12.20");
    pc.site.publish(&Release::default());
    pc.updater().run(false);
    let staged = pc.root.join("data/update/new-offcut-helper-0.2.0.exe");
    std::fs::write(&staged, "HELPER 6.6.6").unwrap_or_else(|e| panic!("{e}"));
    let u = pc.updater_at("http://127.0.0.1:9/u");
    assert_eq!(state(&u), (UpdateState::None, None));
    assert!(!u.apply_on_exit());
    assert_eq!(pc.helper(), "HELPER 0.1.0");
    assert!(!staged.exists(), "swept");
}

#[test]
fn a_wrong_file_is_never_put_in_place() {
    // The right size, the wrong bytes.
    let pc = Pc::new("wrong-sum", "2026.12.20");
    pc.site.publish(&Release {
        deno: "2.9.10",
        ..Release::default()
    });
    pc.site.put("/u/deno.exe", b"deno 6.6.66\n");
    let u = pc.updater();
    u.run(true);
    assert_eq!(pc.read("install/tools/deno.exe"), "deno 2.9.9\n");
    // The other parts went on: the helper is ready all the same.
    assert_eq!(state(&u), ready());
    assert_eq!(
        pc.update_files(),
        [
            "manifest.json",
            "manifest.json.sig",
            "new-offcut-helper-0.2.0.exe"
        ]
    );

    // The right checksum, but the program says another version.
    let pc = Pc::new("wrong-version", "2026.12.20");
    pc.site.publish(&Release {
        helper: "0.1.0",
        deno: "2.9.10",
        deno_says: Some("deno 2.9.8\n"),
        ..Release::default()
    });
    let u = pc.updater();
    u.run(true);
    assert_eq!(pc.read("install/tools/deno.exe"), "deno 2.9.9\n");
    assert_eq!(state(&u), (UpdateState::Failed, None));
    assert_eq!(pc.update_files(), ["manifest.json", "manifest.json.sig"]);
    assert_eq!(pc.refreshes.load(Ordering::SeqCst), 0);
}

#[test]
fn ytdlp_is_taken_only_with_its_makers_signature() {
    let program = "/yt/download/2026.12.20/yt-dlp.exe";
    // The checksum file was changed: its signature no longer fits.
    let pc = Pc::new("yt-sums", "2026.12.12");
    pc.site.publish(&Release::default());
    let mut sums = SUMS.to_vec();
    sums[0] ^= 1;
    pc.site.put("/yt/download/2026.12.20/SHA2-256SUMS", &sums);
    pc.updater().run(false);
    assert_eq!(pc.read("install/tools/yt-dlp.exe"), "2026.12.12\n");
    assert_eq!(pc.site.asked(program), 0, "not even fetched");

    // The checksum file is right, the program is another one.
    let pc = Pc::new("yt-program", "2026.12.12");
    pc.site.publish(&Release::default());
    pc.site
        .put(program, b"FAKE-YT-DLP 2026.12.20 with something added\n");
    pc.updater().run(false);
    assert_eq!(pc.read("install/tools/yt-dlp.exe"), "2026.12.12\n");
    assert_eq!(pc.site.asked(program), 1);

    // Signed by a key that is not yt-dlp's.
    let pc = Pc::new("yt-key", "2026.12.12");
    pc.site.publish(&Release::default());
    let real = include_str!("../../../keys/yt-dlp-public.asc");
    let mut settings = pc.updater().s.clone();
    settings.ytdlp_keys = pgp::public_keys_armored(real);
    let u = Updater::new(
        settings,
        Client::new(Mode::Loopback),
        Arc::clone(&pc.activity),
    );
    u.run(false);
    assert_eq!(pc.read("install/tools/yt-dlp.exe"), "2026.12.12\n");
    assert_eq!(pc.site.asked(program), 0);
}

#[test]
fn the_list_can_block_or_pin_ytdlp() {
    let pc = Pc::new("yt-blocked", "2026.12.12");
    pc.site.publish(&Release {
        ytdlp: r#"{"blocked":["2026.12.20"]}"#,
        ..Release::default()
    });
    pc.updater().run(false);
    assert_eq!(pc.read("install/tools/yt-dlp.exe"), "2026.12.12\n");
    assert_eq!(pc.site.asked("/yt/download/"), 0);

    // A pin needs no "latest": the list alone names the version.
    let pc = Pc::new("yt-pin", "2026.12.12");
    pc.site.remove("/yt/latest");
    pc.site.publish(&Release {
        ytdlp: r#"{"pin":"2026.12.20"}"#,
        ..Release::default()
    });
    pc.updater().run(false);
    assert_eq!(pc.read("install/tools/yt-dlp.exe").as_bytes(), YTDLP_BIN);
    assert_eq!(pc.site.asked("/yt/latest"), 0);
}

#[test]
fn an_asked_update_waits_for_the_job_then_swaps_and_restarts() {
    let pc = Pc::new("asked", "2026.12.20");
    pc.site.publish(&Release::default());
    let u = pc.updater();
    let job = pc.activity.busy();
    u.request();
    until("the update is seen", || {
        state(&u) == (UpdateState::Available, Some("0.2.0".into()))
    });
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        pc.site.asked("/u/helper.exe"),
        0,
        "no download during a job"
    );
    assert_eq!((pc.helper().as_str(), pc.restarts()), ("HELPER 0.1.0", 0));
    drop(job);
    until("the restart", || pc.restarts() == 1);
    assert_eq!(pc.helper(), "HELPER 0.2.0");
    assert_eq!(state(&u), ready());
}

#[test]
fn a_withdrawn_helper_updates_without_being_asked() {
    let pc = Pc::new("withdrawn", "2026.12.20");
    pc.site.publish(&Release {
        min: "0.2.0",
        ..Release::default()
    });
    let u = pc.updater();
    assert!(!u.helper_outdated());
    u.run(false);
    assert!(u.helper_outdated());
    assert_eq!((pc.helper().as_str(), pc.restarts()), ("HELPER 0.2.0", 1));

    // Withdrawn by name, with nothing newer offered: the page is told.
    let pc = Pc::new("withdrawn-alone", "2026.12.20");
    pc.site.publish(&Release {
        helper: "0.1.0",
        blocked: r#""0.1.0""#,
        ..Release::default()
    });
    let u = pc.updater();
    u.run(false);
    assert!(u.helper_outdated());
    assert_eq!(state(&u), (UpdateState::Failed, None));
    assert_eq!((pc.helper().as_str(), pc.restarts()), ("HELPER 0.1.0", 0));
}

#[test]
fn an_older_or_wrongly_signed_list_is_refused() {
    let pc = Pc::new("refused", "2026.12.20");
    pc.site.publish(&Release {
        helper: "0.1.0",
        ..Release::default()
    });
    let u = pc.updater();
    u.run(true);
    assert_eq!(state(&u), (UpdateState::None, None));
    let kept = pc.read("data/update/manifest.json");

    // An old list played back: it would bring 0.2.0 and call 0.1.0 too old.
    pc.site.publish(&Release {
        serial: 4,
        min: "0.2.0",
        ..Release::default()
    });
    u.run(true);
    assert_eq!(state(&u), (UpdateState::Failed, None));
    assert!(!u.helper_outdated());

    // A newer list signed with somebody else's key.
    pc.site.publish(&Release {
        serial: 6,
        min: "0.2.0",
        key: Some(ed25519_dalek::SigningKey::from_bytes(&[9u8; 32])),
        ..Release::default()
    });
    u.run(true);
    assert_eq!(state(&u), (UpdateState::Failed, None));
    assert!(!u.helper_outdated());

    assert_eq!(pc.read("data/update/manifest.json"), kept);
    assert_eq!(pc.site.asked("/u/helper.exe"), 0);
    assert_eq!(pc.helper(), "HELPER 0.1.0");
}

#[test]
fn a_lower_helper_version_is_never_installed() {
    let pc = Pc::new("lower", "2026.12.20");
    pc.site.publish(&Release {
        helper: "0.0.9",
        ..Release::default()
    });
    let u = pc.updater();
    u.request();
    until("the round", || pc.site.asked("/u/manifest.json.sig") == 1);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(state(&u), (UpdateState::None, None));
    assert_eq!(pc.site.asked("/u/helper.exe"), 0);
    assert_eq!((pc.helper().as_str(), pc.restarts()), ("HELPER 0.1.0", 0));
}

#[test]
fn the_kept_list_still_counts_when_offline() {
    let pc = Pc::new("offline", "2026.12.20");
    pc.site.publish(&Release {
        helper: "0.1.0",
        min: "0.1.5",
        ..Release::default()
    });
    pc.updater().run(false);
    // Started again with no network: still withdrawn, at once.
    let u = pc.updater_at("http://127.0.0.1:9/u");
    assert!(u.helper_outdated());
    u.run(false);
    assert!(u.helper_outdated());

    // A kept list that was edited by hand is not believed.
    let list = pc.root.join("data/update/manifest.json");
    let text = pc
        .read("data/update/manifest.json")
        .replace("0.1.5", "9.9.9");
    std::fs::write(&list, text).unwrap_or_else(|e| panic!("{e}"));
    assert!(!pc.updater_at("http://127.0.0.1:9/u").helper_outdated());
}

#[test]
fn a_missing_tool_is_fetched_and_the_helper_starts_again() {
    let pc = Pc::new("missing", "2026.12.20");
    pc.site.publish(&Release::default());
    let u = pc.updater();
    u.run(false);
    assert_eq!(pc.restarts(), 0);
    // Six hours have not passed, but a tool has gone (an antivirus, say).
    std::fs::remove_file(pc.root.join("install/tools/deno.exe")).unwrap_or_else(|e| panic!("{e}"));
    u.run(false);
    assert_eq!(pc.read("install/tools/deno.exe"), "deno 2.9.9\n");
    assert_eq!(pc.restarts(), 1);
    // The helper's own update was not forced by it.
    assert_eq!(pc.helper(), "HELPER 0.1.0");
}

/// The one real check, run by hand and never in CI: yt-dlp's newest
/// official release, from GitHub, through the steps a user's helper takes
/// (the version from the "latest" link, the checksum file, its signature
/// by yt-dlp's own key, the program, its checksum, its `--version`).
/// `cargo test -p helper-core --lib real_ytdlp -- --ignored --nocapture`
#[test]
#[ignore = "downloads about 18 MB from GitHub"]
fn real_ytdlp_release_is_fetched_verified_and_runs() {
    let root = std::env::temp_dir().join(format!("update-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let key = test_key();
    let text = crate::manifest::tests::list(1, "0.1.0", "0.1.0", "", "{}");
    let m = Manifest::verified(text.as_bytes(), &sign(&key, text.as_bytes()), &public(&key))
        .unwrap_or_else(|e| panic!("{e:?}"));
    let settings = Settings::for_this_build(root.join("install"), root.join("data"))
        .unwrap_or_else(|| panic!("settings"));
    assert!(!settings.ytdlp_keys.is_empty(), "yt-dlp's key is built in");
    let u = Updater::new(settings, Client::new(Mode::Updates), Activity::new());
    let (newest, tag) = u.newest_ytdlp().unwrap_or_else(|e| panic!("{e:?}"));
    let started = Instant::now();
    assert_eq!(u.ytdlp(&m), Ok(Some(true)));
    let exe = root.join("install").join("tools").join("yt-dlp.exe");
    let size = std::fs::metadata(&exe).map(|d| d.len()).unwrap_or(0);
    println!(
        "yt-dlp {tag}: {size} bytes, fetched and verified in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    let says = crate::tools::version(&exe, "--version");
    assert_eq!(says.as_deref().and_then(Version::parse), Some(newest));
    // Looked at again, there is nothing to do, and nothing is left over.
    assert_eq!(u.ytdlp(&m), Ok(None));
    let left: Vec<_> = std::fs::read_dir(root.join("data").join("update"))
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&root);
}
