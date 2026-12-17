//! Updates (plan §3 "Updates and releases", D-20, audit E-1; H14).
//!
//! One round, in the background:
//!
//! 1. **The signed list** (`manifest.rs`) is fetched from Offcut's file
//!    host, its signature checked against the built-in key, its serial
//!    against the last accepted one, and a copy kept on disk, so a helper
//!    that is offline still knows it was withdrawn.
//! 2. **Deno and ffmpeg**: when the list names a newer version than the one
//!    installed (or the tool is missing), its file is fetched and checked by
//!    size and SHA-256.
//! 3. **yt-dlp**: the newest official release (or the list's pin), never a
//!    version the list blocks. The helper downloads it itself, never
//!    `yt-dlp -U`: yt-dlp's checksum file, that file's signature checked
//!    with yt-dlp's own public key (`pgp.rs`), then the program, checked
//!    against the signed checksum.
//! 4. **The helper itself**: a newer version from the list is fetched,
//!    checked by size and SHA-256 and kept ready. It replaces the running
//!    program when the helper quits, or at the first idle moment when the
//!    page asked for the update or this version was withdrawn; the app then
//!    starts the new one.
//!
//! No file is run before it is verified, and every verified tool must then
//! report the version it was fetched as. Downloads wait while a job runs.
//! A program that is running can be renamed but not deleted: a replaced
//! file is moved aside as `*.old` and swept at the next start.
//!
//! A Store build has no updater at all (`POST /v1/update` answers
//! `not_supported`): the Store replaces the whole package.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::hello::{Update, UpdateState};
use crate::idle::Activity;
use crate::log::{self, Field};
use crate::manifest::{Manifest, ManifestError, PUBLIC_KEY_HEX, ToolEntry, Version, key_from_hex};
use crate::net::Client;
use crate::pgp::{self, RsaKey};
use crate::sys::sha256_file;
use crate::update_files::{fetch_file, fetch_small, fetched_path, swap, sweep, write_whole};

/// Where the signed list and Offcut's own update files are (founder's
/// answer, 2026-12-17: Offcut's file host, under `/helper/v1`).
pub const UPDATE_BASE: &str = "https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1";
/// yt-dlp's official releases.
pub const YTDLP_RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
/// A background round asks the network at most this often.
pub const RECHECK: Duration = Duration::from_secs(6 * 60 * 60);
/// yt-dlp's public key, as yt-dlp publishes it.
const YTDLP_KEY: &str = include_str!("../../../keys/yt-dlp-public.asc");

pub const HELPER_EXE: &str = "offcut-helper.exe";
const HELPER_OLD: &str = "offcut-helper.old.exe";

struct Tool {
    file: &'static str,
    /// The switch that makes it print its version.
    flag: &'static str,
}

const YTDLP: Tool = Tool {
    file: "yt-dlp.exe",
    flag: "--version",
};
const DENO: Tool = Tool {
    file: "deno.exe",
    flag: "--version",
};
const FFMPEG: Tool = Tool {
    file: "ffmpeg.exe",
    flag: "-version",
};

#[derive(Debug, Clone)]
pub struct Settings {
    /// `manifest.json` and `manifest.json.sig` are straight under it.
    pub base: String,
    /// `<this>/latest` redirects to `<this>/tag/<version>`; a release's
    /// files are at `<this>/download/<version>/<name>`.
    pub ytdlp_releases: String,
    pub manifest_key: [u8; 32],
    pub ytdlp_keys: Vec<RsaKey>,
    /// Holds `offcut-helper.exe` and `tools\`.
    pub install_dir: PathBuf,
    /// The helper's own folder; update files go to `update\` in it.
    pub data_dir: PathBuf,
    /// This helper's own version.
    pub current: Version,
    pub recheck: Duration,
    /// How often a waiting round looks whether the helper is idle.
    pub tick: Duration,
    /// Runs a program with a switch and reads the version it prints.
    pub version_of: fn(&Path, &str) -> Option<String>,
}

impl Settings {
    /// The installed helper's settings. `None` only if the build itself is
    /// broken (no key, no version).
    pub fn for_this_build(install_dir: PathBuf, data_dir: PathBuf) -> Option<Self> {
        Some(Self {
            base: UPDATE_BASE.into(),
            ytdlp_releases: YTDLP_RELEASES.into(),
            manifest_key: key_from_hex(PUBLIC_KEY_HEX)?,
            ytdlp_keys: pgp::public_keys_armored(YTDLP_KEY),
            install_dir,
            data_dir,
            current: Version::parse(env!("CARGO_PKG_VERSION"))?,
            recheck: RECHECK,
            tick: Duration::from_millis(500),
            version_of: crate::tools::version,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    /// The network did not answer.
    Offline,
    /// The file is not there (any status but 200).
    NotThere,
    /// A signature that is not the right key's.
    BadSignature,
    /// A list older than the last one accepted.
    OlderList,
    /// A file of the wrong size, checksum or version, or a list this
    /// helper cannot read.
    BadFile,
    /// The disk refused: full, or the folder cannot be written.
    Disk,
    /// yt-dlp's newest release could not be told.
    NoVersion,
}

impl UpdateError {
    /// The log's word for it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::NotThere => "not_there",
            Self::BadSignature => "bad_signature",
            Self::OlderList => "older_list",
            Self::BadFile => "bad_file",
            Self::Disk => "disk",
            Self::NoVersion => "no_version",
        }
    }
}

type Hook = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    status: Update,
    manifest: Option<Manifest>,
    outdated: bool,
    /// The helper's own new file, verified, and its version.
    staged: Option<(PathBuf, Version)>,
    /// The page asked: replace the helper at the first idle moment.
    now: bool,
    running: bool,
    /// A request came during a round: go round once more.
    again: bool,
    restart: Option<Hook>,
    refresh: Option<Hook>,
}

pub struct Updater {
    s: Settings,
    client: Client,
    activity: Arc<Activity>,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

fn none() -> Update {
    Update {
        state: UpdateState::None,
        version: None,
    }
}

impl Updater {
    pub fn new(s: Settings, client: Client, activity: Arc<Activity>) -> Arc<Self> {
        let u = Arc::new(Self {
            s,
            client,
            activity,
            inner: Mutex::new(Inner {
                status: none(),
                manifest: None,
                outdated: false,
                staged: None,
                now: false,
                running: false,
                again: false,
                restart: None,
                refresh: None,
            }),
        });
        u.load_cached();
        let keep = u.lock().staged.as_ref().map(|(file, _)| file.clone());
        sweep(&u.s.install_dir, &u.dir(), HELPER_OLD, keep.as_deref());
        u
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dir(&self) -> PathBuf {
        self.s.data_dir.join("update")
    }

    fn tool_path(&self, tool: &Tool) -> PathBuf {
        self.s.install_dir.join("tools").join(tool.file)
    }

    /// What `hello` reports (contract §4).
    pub fn status(&self) -> Update {
        self.lock().status.clone()
    }

    /// This helper was withdrawn or is below the lowest allowed version:
    /// probes and jobs answer `helper_outdated` until it has updated.
    pub fn helper_outdated(&self) -> bool {
        self.lock().outdated
    }

    /// Called when the helper should start again: its own file was
    /// replaced, or a tool that was missing at start has arrived.
    pub fn on_restart(&self, f: impl Fn() + Send + Sync + 'static) {
        self.lock().restart = Some(Arc::new(f));
    }

    /// Called after a tool was replaced, so `hello` can report its version.
    pub fn on_refresh(&self, f: impl Fn() + Send + Sync + 'static) {
        self.lock().refresh = Some(Arc::new(f));
    }

    /// The background round, a little after start.
    pub fn start(self: &Arc<Self>, delay: Duration) {
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                std::thread::sleep(delay);
                me.run(false);
            });
    }

    /// `POST /v1/update`: check now, and replace the helper as soon as it is
    /// idle. Answers with the state as it is; the page watches `hello`.
    pub fn request(self: &Arc<Self>) -> Update {
        {
            let mut inner = self.lock();
            inner.now = true;
            if inner.running {
                inner.again = true;
                return inner.status.clone();
            }
        }
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("update".into())
            .spawn(move || me.run(true));
        self.status()
    }

    /// One round (two if a request came meanwhile). Never two at once.
    pub fn run(&self, force: bool) {
        {
            let mut inner = self.lock();
            if inner.running {
                return;
            }
            inner.running = true;
        }
        let mut force = force;
        loop {
            let result = self.round(force);
            let mut inner = self.lock();
            if let Err(e) = result {
                eprintln!("Offcut Helper: update: {e:?}");
                // Being offline at a quiet check is no error worth keeping.
                if force || e != UpdateError::Offline {
                    log::problem("update", e.as_str());
                }
                // A helper that is ready stays ready. Otherwise the page is
                // told only if it asked, or if this version was withdrawn.
                if inner.status.state != UpdateState::Ready {
                    let state = if force || inner.outdated {
                        UpdateState::Failed
                    } else {
                        UpdateState::None
                    };
                    inner.status = Update {
                        state,
                        version: None,
                    };
                }
            }
            if inner.again {
                inner.again = false;
                force = true;
                continue;
            }
            inner.running = false;
            return;
        }
    }

    /// When the helper quits: put a ready new helper in place, so the next
    /// start is already the new version. True when it did.
    pub fn apply_on_exit(&self) -> bool {
        self.apply_helper()
    }

    fn set(&self, state: UpdateState, version: Option<&Version>) {
        self.lock().status = Update {
            state,
            version: version.map(Version::to_string),
        };
    }

    fn wait_idle(&self) {
        while self.activity.is_busy() {
            std::thread::sleep(self.s.tick);
        }
    }

    /// The list kept from the last round, believed only with its signature;
    /// and a helper file that was ready but never put in place.
    fn load_cached(&self) {
        let dir = self.dir();
        let (Ok(bytes), Ok(sig)) = (
            std::fs::read(dir.join("manifest.json")),
            std::fs::read_to_string(dir.join("manifest.json.sig")),
        ) else {
            return;
        };
        let Ok(m) = Manifest::verified(&bytes, &sig, &self.s.manifest_key) else {
            return;
        };
        let mut inner = self.lock();
        inner.outdated = m.helper_outdated(&self.s.current);
        if let Some(v) = m.helper_update(&self.s.current) {
            let file = fetched_path(&dir, &staged_name(&v));
            let whole = std::fs::metadata(&file).is_ok_and(|d| d.len() == m.helper.file.size)
                && sha256_file(&file).is_ok_and(|sum| sum == m.helper.file.sha256);
            if whole {
                inner.status = Update {
                    state: UpdateState::Ready,
                    version: Some(v.to_string()),
                };
                inner.staged = Some((file, v));
            }
        }
        inner.manifest = Some(m);
    }

    fn round(&self, force: bool) -> Result<(), UpdateError> {
        let Some((m, fetched)) = self.manifest(force)? else {
            return Ok(());
        };
        // One part failing does not stop the others: a new helper may be
        // the very fix for a tool that will not update.
        let mut first = None;
        let mut restart = false;
        if fetched {
            let mut changed = false;
            let done = [
                self.tool(&DENO, &m.deno),
                self.tool(&FFMPEG, &m.ffmpeg),
                self.ytdlp(&m),
            ];
            for result in done {
                match result {
                    Ok(Some(was_missing)) => {
                        changed = true;
                        restart |= was_missing;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        first.get_or_insert(e);
                    }
                }
            }
            if changed {
                let refresh = self.lock().refresh.clone();
                if let Some(f) = refresh {
                    f();
                }
            }
            if let Err(e) = self.helper(&m) {
                first.get_or_insert(e);
            }
        }
        let (now, outdated, staged) = {
            let mut inner = self.lock();
            let now = std::mem::take(&mut inner.now);
            (now, inner.outdated, inner.staged.is_some())
        };
        if staged && (now || outdated) {
            self.wait_idle();
            restart |= self.apply_helper();
        }
        if restart {
            self.wait_idle();
            let hook = self.lock().restart.clone();
            if let Some(f) = hook {
                f();
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// Deno's or ffmpeg's part of a round. `Some(was_missing)` when the
    /// tool was replaced. The list's version is a floor: a newer installed
    /// one is kept.
    fn tool(&self, tool: &Tool, entry: &ToolEntry) -> Result<Option<bool>, UpdateError> {
        let wanted = Version::parse(&entry.version).ok_or(UpdateError::BadFile)?;
        let have = self.installed(tool);
        if have.as_ref().is_some_and(|h| *h >= wanted) {
            return Ok(None);
        }
        self.wait_idle();
        self.set_downloading();
        let file = fetch_file(
            &self.client,
            &self.dir(),
            &entry.file.url,
            tool.file,
            Some(entry.file.size),
            &entry.file.sha256,
        )?;
        self.install_tool(&file, tool, &wanted)?;
        Ok(Some(have.is_none()))
    }

    /// A tool is being fetched: shown only when no helper update is.
    fn set_downloading(&self) {
        let mut inner = self.lock();
        if inner.status.state != UpdateState::Ready {
            inner.status = Update {
                state: UpdateState::Downloading,
                version: None,
            };
        }
    }

    /// The list to work from, and whether it was fetched just now. A quiet
    /// round uses the kept copy when it is recent, or when offline.
    fn manifest(&self, force: bool) -> Result<Option<(Manifest, bool)>, UpdateError> {
        let cached = self.lock().manifest.clone();
        let recent = std::fs::metadata(self.dir().join("manifest.json"))
            .and_then(|d| d.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < self.s.recheck);
        // A tool that has gone missing is fetched again at once.
        let whole = [&YTDLP, &DENO, &FFMPEG]
            .iter()
            .all(|t| self.tool_path(t).is_file());
        if !force && recent && whole && cached.is_some() {
            return Ok(cached.map(|m| (m, false)));
        }
        match self.fetch_manifest(cached.as_ref()) {
            Ok(m) => Ok(Some((m, true))),
            Err(UpdateError::Offline | UpdateError::NotThere) if !force => {
                Ok(cached.map(|m| (m, false)))
            }
            Err(e) => Err(e),
        }
    }

    fn fetch_manifest(&self, cached: Option<&Manifest>) -> Result<Manifest, UpdateError> {
        let url = format!("{}/manifest.json", self.s.base);
        let bytes = fetch_small(&self.client, &url, 256 * 1024)?;
        let sig = fetch_small(&self.client, &format!("{url}.sig"), 1024)?;
        let sig = String::from_utf8_lossy(&sig);
        let m = Manifest::verified(&bytes, &sig, &self.s.manifest_key).map_err(|e| match e {
            ManifestError::BadSignature => UpdateError::BadSignature,
            _ => UpdateError::BadFile,
        })?;
        if cached.is_some_and(|c| m.serial < c.serial) {
            return Err(UpdateError::OlderList);
        }
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|_| UpdateError::Disk)?;
        // The signature first: a list on disk without its signature is ignored.
        write_whole(&dir.join("manifest.json.sig"), sig.as_bytes())?;
        write_whole(&dir.join("manifest.json"), &bytes)?;
        let mut inner = self.lock();
        inner.outdated = m.helper_outdated(&self.s.current);
        inner.manifest = Some(m.clone());
        log::event(
            "update_list",
            &[
                ("serial", Field::Num(m.serial)),
                ("helper", Field::version(&m.helper.version)),
                ("outdated", Field::Num(inner.outdated.into())),
            ],
        );
        Ok(m)
    }

    fn installed(&self, tool: &Tool) -> Option<Version> {
        let path = self.tool_path(tool);
        if !path.is_file() {
            return None;
        }
        (self.s.version_of)(&path, tool.flag)
            .as_deref()
            .and_then(Version::parse)
    }

    /// A verified tool file is tried, then put in place.
    fn install_tool(&self, file: &Path, tool: &Tool, wanted: &Version) -> Result<(), UpdateError> {
        let says = (self.s.version_of)(file, tool.flag)
            .as_deref()
            .and_then(Version::parse);
        if says.as_ref() != Some(wanted) {
            let _ = std::fs::remove_file(file);
            return Err(UpdateError::BadFile);
        }
        let dest = self.tool_path(tool);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|_| UpdateError::Disk)?;
        }
        let old = dest.with_file_name(format!("{}.old", tool.file));
        swap(file, &dest, &old)?;
        // Gone at once unless the old program is still running.
        let _ = std::fs::remove_file(&old);
        log::event(
            "tool_updated",
            &[
                ("tool", Field::Word(tool.file)),
                ("version", Field::version(&wanted.to_string())),
            ],
        );
        Ok(())
    }

    /// yt-dlp's part of a round. `Some(was_missing)` when it was replaced.
    fn ytdlp(&self, m: &Manifest) -> Result<Option<bool>, UpdateError> {
        let have = self.installed(&YTDLP);
        // The version as its release names it: `2026.01.05` keeps its zeroes.
        let (newest, tag) = match m.ytdlp.pin.as_deref() {
            Some(pin) => (
                Version::parse(pin).ok_or(UpdateError::BadFile)?,
                pin.trim().to_string(),
            ),
            None => self.newest_ytdlp()?,
        };
        let Some(wanted) = m.ytdlp_wanted(have.as_ref(), &newest) else {
            return Ok(None);
        };
        let base = format!("{}/download/{tag}", self.s.ytdlp_releases);
        let sums = fetch_small(&self.client, &format!("{base}/SHA2-256SUMS"), 64 * 1024)?;
        let sig = fetch_small(&self.client, &format!("{base}/SHA2-256SUMS.sig"), 8 * 1024)?;
        if !pgp::verify_detached(&self.s.ytdlp_keys, &sig, &sums) {
            return Err(UpdateError::BadSignature);
        }
        let text = String::from_utf8_lossy(&sums);
        let sum = pgp::sum_for(&text, YTDLP.file).ok_or(UpdateError::BadFile)?;
        self.wait_idle();
        self.set_downloading();
        let url = format!("{base}/{}", YTDLP.file);
        let file = fetch_file(&self.client, &self.dir(), &url, YTDLP.file, None, sum)?;
        self.install_tool(&file, &YTDLP, &wanted)?;
        Ok(Some(have.is_none()))
    }

    fn newest_ytdlp(&self) -> Result<(Version, String), UpdateError> {
        let to = self
            .client
            .redirect_of(&format!("{}/latest", self.s.ytdlp_releases))
            .map_err(|_| UpdateError::Offline)?
            .ok_or(UpdateError::NoVersion)?;
        let tag = to
            .rsplit_once("/tag/")
            .map(|(_, t)| t.trim())
            .ok_or(UpdateError::NoVersion)?;
        let version = Version::parse(tag).ok_or(UpdateError::NoVersion)?;
        Ok((version, tag.to_string()))
    }

    /// The helper's own part of a round: fetch a newer one and keep it ready.
    fn helper(&self, m: &Manifest) -> Result<(), UpdateError> {
        let Some(v) = m.helper_update(&self.s.current) else {
            // Withdrawn with nothing newer offered: the page is told.
            let state = if m.helper_outdated(&self.s.current) {
                UpdateState::Failed
            } else {
                UpdateState::None
            };
            self.set(state, None);
            return Ok(());
        };
        let have = self.lock().staged.as_ref().map(|(_, have)| have.clone());
        if have.as_ref() != Some(&v) {
            self.set(UpdateState::Available, Some(&v));
            self.wait_idle();
            self.set(UpdateState::Downloading, Some(&v));
            let file = fetch_file(
                &self.client,
                &self.dir(),
                &m.helper.file.url,
                &staged_name(&v),
                Some(m.helper.file.size),
                &m.helper.file.sha256,
            )?;
            self.lock().staged = Some((file, v.clone()));
            log::event(
                "helper_ready",
                &[("version", Field::version(&v.to_string()))],
            );
        }
        self.set(UpdateState::Ready, Some(&v));
        Ok(())
    }

    /// Puts the ready helper in place of the running one. The running file
    /// is moved aside (Windows lets a running program be renamed).
    fn apply_helper(&self) -> bool {
        let Some((file, version)) = self.lock().staged.take() else {
            return false;
        };
        let dest = self.s.install_dir.join(HELPER_EXE);
        let old = self.s.install_dir.join(HELPER_OLD);
        if swap(&file, &dest, &old).is_err() {
            eprintln!("Offcut Helper: update: the new helper could not be put in place");
            log::problem("update", "not_replaced");
            self.lock().staged = Some((file, version));
            return false;
        }
        log::event(
            "helper_replaced",
            &[("version", Field::version(&version.to_string()))],
        );
        true
    }
}

fn staged_name(version: &Version) -> String {
    format!("offcut-helper-{version}.exe")
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
