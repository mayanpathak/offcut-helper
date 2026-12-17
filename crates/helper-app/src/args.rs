//! The command line. A user's helper is started with nothing, or by the
//! browser with exactly `offcut-helper://start` (plan D-2, D-4). Every other
//! switch is for developers and tests: a debug build, or a release built
//! with the `fake` feature, accepts them; the installer's build refuses them.
//!
//! Three switches are in every build: `--quit-if-idle` and `--quit`, for
//! the setup program and the uninstaller (`control.rs`), and
//! `--after-update`, with which a helper that has just replaced itself
//! starts its new version (`updates.rs`). They never come with a link, so
//! no page can use them.

use std::time::Duration;

use helper_core::IDLE_LIMIT;
use helper_core::hello::UpdateState;

use crate::control::Ask;

/// The one link the helper answers (the browser may add a trailing `/`).
pub const START_LINK: &str = "offcut-helper://start";
const SCHEME: &str = "offcut-helper:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Started by the browser through the link.
    pub by_link: bool,
    /// `--fake` (contract §11).
    pub fake: bool,
    /// `--origin <o>`: an extra allowed origin, with `--fake` only.
    pub origin: Option<String>,
    /// `--free-bytes <n>`, with `--fake` only.
    pub free_bytes: Option<u64>,
    /// `--idle-seconds <n>`: the idle limit (10 minutes otherwise).
    pub idle: Duration,
    /// `--port <n>`: one port instead of the contract's three (0 = any).
    pub port: Option<u16>,
    /// `--instance <name>`: the single-instance lock's name.
    pub instance: Option<String>,
    /// `--no-tray`: no tray icon (tests).
    pub tray: bool,
    /// `--register-link` / `--unregister-link`, then exit.
    pub link_switch: Option<LinkSwitch>,
    /// `--link-key <name>`: the registry key the two switches above use.
    pub link_key: Option<String>,
    /// `--quit-if-idle` / `--quit`: ask the running copy to quit, then exit.
    pub quit: Option<Ask>,
    /// `--after-update`: started by the copy this one replaces; wait for it
    /// to end instead of leaving at once.
    pub after_update: bool,
    /// `--update-state <state>`, with `--fake` only (contract §11).
    pub update_state: Option<UpdateState>,
    /// `--update-base <url>`: where a developer's build looks for updates
    /// (it looks nowhere otherwise).
    pub update_base: Option<String>,
    /// `--update-key <64 hex>`: the key the list at `--update-base` is signed with.
    pub update_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkSwitch {
    Register,
    Unregister,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgError {
    /// An `offcut-helper:` link other than the start link.
    BadLink,
    /// A developer switch in the installer's build.
    NotInThisBuild(String),
    /// Anything else not understood, or a switch without its value.
    Unknown(String),
}

impl std::fmt::Display for ArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The link itself is never echoed (D-13 keeps logs clean of input).
            Self::BadLink => write!(f, "only {START_LINK} is accepted"),
            Self::NotInThisBuild(s) => write!(f, "{s} is not available in this build"),
            Self::Unknown(s) => write!(f, "not understood: {s}"),
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            by_link: false,
            fake: false,
            origin: None,
            free_bytes: None,
            idle: IDLE_LIMIT,
            port: None,
            instance: None,
            tray: true,
            link_switch: None,
            link_key: None,
            quit: None,
            after_update: false,
            update_state: None,
            update_base: None,
            update_key: None,
        }
    }
}

/// True when `arg` is exactly the start link. The scheme is compared without
/// case (Windows and browsers may change it); the rest must match exactly.
pub fn is_start_link(arg: &str) -> bool {
    let Some(head) = arg.get(..SCHEME.len()) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(SCHEME) {
        return false;
    }
    let rest = &arg[SCHEME.len()..];
    let want = &START_LINK[SCHEME.len()..];
    rest == want || rest.strip_suffix('/') == Some(want)
}

fn is_any_link(arg: &str) -> bool {
    arg.get(..SCHEME.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(SCHEME))
}

/// Reads the arguments (without the program's name). `dev` says whether
/// this build accepts the developer switches.
pub fn parse(args: &[String], dev: bool) -> Result<Options, ArgError> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let a = arg.as_str();
        if is_any_link(a) {
            if !is_start_link(a) || o.by_link {
                return Err(ArgError::BadLink);
            }
            o.by_link = true;
            continue;
        }
        let ask = match a {
            "--quit-if-idle" => Some(Ask::IfIdle),
            "--quit" => Some(Ask::Now),
            _ => None,
        };
        if ask.is_some() {
            if o.quit.is_some() {
                return Err(ArgError::Unknown(a.to_string()));
            }
            o.quit = ask;
            continue;
        }
        if a == "--after-update" {
            o.after_update = true;
            continue;
        }
        let takes_value = matches!(
            a,
            "--origin"
                | "--free-bytes"
                | "--idle-seconds"
                | "--port"
                | "--instance"
                | "--link-key"
                | "--update-state"
                | "--update-base"
                | "--update-key"
        );
        let is_flag = matches!(
            a,
            "--fake" | "--no-tray" | "--register-link" | "--unregister-link"
        );
        if !takes_value && !is_flag {
            return Err(ArgError::Unknown(a.to_string()));
        }
        if !dev {
            return Err(ArgError::NotInThisBuild(a.to_string()));
        }
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| ArgError::Unknown(format!("{a} needs a value")))
        };
        let bad = |v: &str| ArgError::Unknown(format!("{a} {v}"));
        match a {
            "--fake" => o.fake = true,
            "--no-tray" => o.tray = false,
            "--register-link" => o.link_switch = Some(LinkSwitch::Register),
            "--unregister-link" => o.link_switch = Some(LinkSwitch::Unregister),
            "--origin" => o.origin = Some(value()?),
            "--instance" => o.instance = Some(value()?),
            "--link-key" => o.link_key = Some(value()?),
            "--update-base" => o.update_base = Some(value()?),
            "--update-key" => o.update_key = Some(value()?),
            "--update-state" => {
                let v = value()?;
                o.update_state = Some(match v.as_str() {
                    "none" => UpdateState::None,
                    "available" => UpdateState::Available,
                    "downloading" => UpdateState::Downloading,
                    "ready" => UpdateState::Ready,
                    "failed" => UpdateState::Failed,
                    _ => return Err(bad(&v)),
                });
            }
            "--free-bytes" => {
                let v = value()?;
                o.free_bytes = Some(v.parse().map_err(|_| bad(&v))?);
            }
            "--idle-seconds" => {
                let v = value()?;
                o.idle = Duration::from_secs(v.parse().map_err(|_| bad(&v))?);
            }
            "--port" => {
                let v = value()?;
                o.port = Some(v.parse().map_err(|_| bad(&v))?);
            }
            _ => return Err(ArgError::Unknown(a.to_string())),
        }
    }
    if o.by_link && (o.quit.is_some() || o.after_update) {
        return Err(ArgError::BadLink);
    }
    if (o.origin.is_some() || o.free_bytes.is_some() || o.update_state.is_some()) && !o.fake {
        return Err(ArgError::Unknown(
            "--origin, --free-bytes and --update-state need --fake".into(),
        ));
    }
    if o.update_key.is_some() && o.update_base.is_none() {
        return Err(ArgError::Unknown("--update-key needs --update-base".into()));
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str], dev: bool) -> Result<Options, ArgError> {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse(&v, dev)
    }

    #[test]
    fn the_update_switches() {
        // The restart after an update: every build, never beside a link.
        assert!(p(&["--after-update"], false).is_ok_and(|o| o.after_update));
        assert_eq!(
            p(&["offcut-helper://start", "--after-update"], false),
            Err(ArgError::BadLink)
        );
        // The rest are a developer's.
        for switch in ["--update-state", "--update-base", "--update-key"] {
            assert_eq!(
                p(&[switch, "x"], false),
                Err(ArgError::NotInThisBuild(switch.into()))
            );
        }
        let o = p(&["--fake", "--update-state", "ready"], true);
        assert_eq!(o.map(|o| o.update_state), Ok(Some(UpdateState::Ready)));
        assert!(p(&["--fake", "--update-state", "soon"], true).is_err());
        assert!(
            p(&["--update-state", "ready"], true).is_err(),
            "needs --fake"
        );
        assert!(p(&["--update-key", "00"], true).is_err(), "needs a base");
        let o = p(
            &[
                "--update-base",
                "http://127.0.0.1:1/u",
                "--update-key",
                "ab",
            ],
            true,
        );
        assert!(o.is_ok_and(|o| o.update_base.is_some() && o.update_key.is_some()));
    }

    #[test]
    fn the_setup_programs_switches_are_in_every_build_and_never_beside_a_link() {
        for dev in [false, true] {
            assert_eq!(
                p(&["--quit-if-idle"], dev).map(|o| o.quit),
                Ok(Some(Ask::IfIdle))
            );
            assert_eq!(p(&["--quit"], dev).map(|o| o.quit), Ok(Some(Ask::Now)));
            assert_eq!(
                p(&["offcut-helper://start", "--quit"], dev),
                Err(ArgError::BadLink)
            );
            assert_eq!(
                p(&["--quit-if-idle", "offcut-helper://start"], dev),
                Err(ArgError::BadLink)
            );
            assert!(matches!(
                p(&["--quit", "--quit-if-idle"], dev),
                Err(ArgError::Unknown(_))
            ));
        }
        // What a browser hands over is one argument: a link with a switch
        // glued on is not the start link.
        assert_eq!(
            p(&["offcut-helper://start --quit"], false),
            Err(ArgError::BadLink)
        );
        assert_eq!(
            p(&["offcut-helper://start\" --quit"], false),
            Err(ArgError::BadLink)
        );
    }

    #[test]
    fn nothing_or_the_start_link_is_a_users_start() {
        assert_eq!(p(&[], false), Ok(Options::default()));
        for link in [
            "offcut-helper://start",
            "offcut-helper://start/",
            "OFFCUT-HELPER://start",
        ] {
            let o = p(&[link], false).unwrap_or_else(|e| panic!("{link}: {e}"));
            assert!(o.by_link, "{link}");
        }
    }

    #[test]
    fn any_other_link_is_refused() {
        for link in [
            "offcut-helper://start?x=1",
            "offcut-helper://start//",
            "offcut-helper://Start",
            "offcut-helper://stop",
            "offcut-helper:start",
            "offcut-helper://",
            "offcut-helper:",
            "offcut-helper://start/../x",
            "offcut-helper://start#a",
            "offcut-helper://start/%20",
        ] {
            assert_eq!(p(&[link], false), Err(ArgError::BadLink), "{link}");
            assert_eq!(p(&[link], true), Err(ArgError::BadLink), "{link}");
        }
        // The link once only.
        assert_eq!(
            p(&["offcut-helper://start", "offcut-helper://start"], false),
            Err(ArgError::BadLink)
        );
    }

    #[test]
    fn the_error_never_repeats_the_link() {
        let e = p(&["offcut-helper://start?secret"], false).err();
        let text = e.map(|e| e.to_string()).unwrap_or_default();
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn developer_switches_are_refused_in_the_installers_build() {
        for a in [
            "--fake",
            "--no-tray",
            "--port",
            "--idle-seconds",
            "--instance",
            "--register-link",
            "--unregister-link",
            "--link-key",
        ] {
            assert_eq!(
                p(&[a, "1"], false),
                Err(ArgError::NotInThisBuild(a.to_string())),
                "{a}"
            );
        }
    }

    #[test]
    fn developer_switches_are_read_in_a_developer_build() {
        let o = p(
            &[
                "--fake",
                "--origin",
                "http://localhost:5173",
                "--free-bytes",
                "42",
                "--idle-seconds",
                "3",
                "--port",
                "0",
                "--instance",
                "t1",
                "--no-tray",
            ],
            true,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(o.fake && !o.tray && !o.by_link);
        assert_eq!(o.origin.as_deref(), Some("http://localhost:5173"));
        assert_eq!(o.free_bytes, Some(42));
        assert_eq!(o.idle, Duration::from_secs(3));
        assert_eq!(o.port, Some(0));
        assert_eq!(o.instance.as_deref(), Some("t1"));
        let o = p(&["--register-link", "--link-key", "k"], true).unwrap_or_default();
        assert_eq!(o.link_switch, Some(LinkSwitch::Register));
        assert_eq!(o.link_key.as_deref(), Some("k"));
    }

    #[test]
    fn unknown_or_incomplete_arguments_are_refused() {
        assert!(matches!(p(&["--nope"], true), Err(ArgError::Unknown(_))));
        assert!(matches!(p(&["hello"], false), Err(ArgError::Unknown(_))));
        assert!(matches!(p(&["--port"], true), Err(ArgError::Unknown(_))));
        assert!(matches!(
            p(&["--port", "x"], true),
            Err(ArgError::Unknown(_))
        ));
        assert!(matches!(
            p(&["--origin", "http://localhost:1"], true),
            Err(ArgError::Unknown(_))
        ));
    }
}
