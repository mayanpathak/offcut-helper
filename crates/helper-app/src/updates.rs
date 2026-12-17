//! Updates, in the program (H14; the work itself is `helper_core::update`).
//!
//! **Which builds update themselves.** The installer's build does, from
//! Offcut's file host. A Store build never does: the Store replaces the
//! whole package. A developer's build does only when told where to look
//! (`--update-base`), which is also how the tests reach it.
//!
//! **When the new helper goes in.** A verified new helper waits in the
//! helper's own folder. It replaces the program when the helper quits, at
//! the next start if that quit never came (Windows shutting down ends a
//! program without asking), or at the first idle moment when the page
//! asked for the update or this version was withdrawn. In the last two
//! cases the helper then starts its new version with `--after-update` and
//! leaves; the new copy waits for the old one's lock and port.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use helper_core::manifest::key_from_hex;
use helper_core::net::Mode;
use helper_core::update::Settings;

use crate::args::{Options, is_start_link};

/// The background check starts this long after the helper: the page's
/// first call (a probe, most often) goes first.
pub const START_DELAY: Duration = Duration::from_secs(3);

/// How long the new copy waits for the old one to end.
pub const WAIT_FOR_OLD: Duration = Duration::from_secs(20);

/// The switch the new copy is started with.
pub const AFTER_UPDATE: &str = "--after-update";

/// Windows' "not part of my job": the new copy must outlive the old one,
/// whose tools are tied to its life (`control.rs`).
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// Where this build looks for updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Nowhere: no updater at all.
    None,
    /// Offcut's file host and yt-dlp's official releases.
    Official,
    /// The address given with `--update-base`.
    Given,
}

/// `store`: built for the Microsoft Store. `dev`: a build that accepts the
/// developer switches. `given`: `--update-base` was passed.
pub fn source(store: bool, dev: bool, given: bool) -> Source {
    if store {
        Source::None
    } else if given {
        Source::Given
    } else if dev {
        Source::None
    } else {
        Source::Official
    }
}

/// This build's source.
pub fn this_build(opts: &Options) -> Source {
    source(
        cfg!(feature = "store"),
        cfg!(any(debug_assertions, feature = "fake")),
        opts.update_base.is_some(),
    )
}

/// The updater's settings, and the hosts its client may reach. `None`:
/// this build has no updater (or its settings cannot be made).
pub fn settings(opts: &Options, data_dir: &Path) -> Option<(Settings, Mode)> {
    let source = this_build(opts);
    if source == Source::None {
        return None;
    }
    let install_dir: PathBuf = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let mut s = Settings::for_this_build(install_dir, data_dir.to_path_buf())?;
    let mut mode = Mode::Updates;
    if let Some(base) = &opts.update_base {
        s.base = base.trim_end_matches('/').to_string();
        s.ytdlp_releases = format!("{}/yt-dlp", s.base);
        if let Some(key) = &opts.update_key {
            s.manifest_key = key_from_hex(key)?;
        }
        if s.base.starts_with("http://127.0.0.1:") {
            mode = Mode::Loopback;
        }
    }
    Some((s, mode))
}

/// The arguments for the new copy: this copy's own, without the start
/// link (the new copy was not started by a page), and the switch.
pub fn again_args(raw: &[String]) -> Vec<String> {
    let mut args: Vec<String> = raw
        .iter()
        .filter(|a| !is_start_link(a) && a.as_str() != AFTER_UPDATE)
        .cloned()
        .collect();
    args.push(AFTER_UPDATE.into());
    args
}

/// Starts the program's file again (the new version, once it is in place).
pub fn start_again(raw: &[String]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let args = again_args(raw);
    let spawn = |flags: u32| {
        Command::new(&exe)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    // If Windows refuses the break-away, a plain start is still tried: at
    // worst the new copy ends with this one and the page starts it again.
    spawn(CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| spawn(0))
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installers_build_updates_itself_unless_told_where() {
        // (store, dev, given)
        assert_eq!(source(false, false, false), Source::Official);
        assert_eq!(source(false, true, false), Source::None);
        assert_eq!(source(false, true, true), Source::Given);
        // A Store build never, whatever else is said.
        assert_eq!(source(true, false, false), Source::None);
        assert_eq!(source(true, true, true), Source::None);
    }

    #[test]
    fn the_new_copy_gets_the_same_switches_and_never_the_link() {
        let raw = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        assert_eq!(again_args(&raw(&[])), ["--after-update"]);
        assert_eq!(
            again_args(&raw(&["offcut-helper://start"])),
            ["--after-update"]
        );
        assert_eq!(
            again_args(&raw(&["--port", "0", "--after-update", "--no-tray"])),
            ["--port", "0", "--no-tray", "--after-update"]
        );
    }
}
