//! Offcut Helper. Started with nothing, or by the browser with exactly
//! `offcut-helper://start` (plan D-2, D-4); one copy per session; serves the
//! contract on the first free port of its three on 127.0.0.1; shows a tray
//! icon; quits after 10 idle minutes (contract §7). The installer's build
//! keeps itself and its tools up to date (`updates.rs`).
//!
//! Developer switches (`--fake`, `--port`, `--register-link`, …: `args.rs`)
//! need a debug build or the `fake` feature. A release build has no console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod clipboard;
mod control;
mod details;
mod instance;
mod registry;
mod tray;
mod updates;

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use helper_core::engine::Engine;
use helper_core::hello::{Update, UpdateState};
use helper_core::log::{self, Field};
use helper_core::net::Client;
use helper_core::update::Updater;
use helper_core::{Activity, PORTS};
use helper_server::{Config, bind, serve};

use crate::args::{LinkSwitch, Options};
use crate::control::{Answer, Ask, Listener};
use crate::instance::Claim;

/// Exit codes: 0 done (or another copy already runs), 1 could not start,
/// 2 arguments refused; for `--quit-if-idle` and `--quit`, see `control.rs`.
const REFUSED: u8 = 2;

/// The updater, where this build has one: the ways out of the program
/// (`quit`, the tray's loop ending) put a ready new helper in place.
static UPDATER: OnceLock<Arc<Updater>> = OnceLock::new();

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let dev = cfg!(any(debug_assertions, feature = "fake"));
    let opts = match args::parse(&raw, dev) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Offcut Helper: {e}");
            return ExitCode::from(REFUSED);
        }
    };
    if let Some(switch) = opts.link_switch {
        return link_switch(switch, &opts);
    }
    let name = opts.instance.as_deref().unwrap_or(instance::DEFAULT_NAME);
    if let Some(ask) = opts.quit {
        return match control::ask(name, ask, control::ANSWER_LIMIT) {
            Answer::NotRunning | Answer::Quit => ExitCode::SUCCESS,
            Answer::Busy => ExitCode::from(control::EXIT_BUSY),
            Answer::Silent => ExitCode::from(control::EXIT_NO_ANSWER),
        };
    }
    // The new copy after an update waits for the old one to end.
    let wait = if opts.after_update {
        updates::WAIT_FOR_OLD
    } else {
        instance::WAIT_FOR_QUITTING
    };
    let _instance = match instance::claim_within(name, wait) {
        Ok(Claim::First(i)) => i,
        // The page finds the copy that is already running.
        Ok(Claim::Taken) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Offcut Helper: could not check for another copy ({e})");
            return ExitCode::from(1);
        }
    };
    // The log (no links, no titles: `helper_core::log`). The fake helper's
    // goes to its own folder, once that is known. A developer's copy keeps
    // no file (tests start many): the installed helper's log stays its own.
    if !dev {
        log::init(&Engine::default_data_dir().join("logs"));
    }
    // Straight after the lock, so a setup program that finds the lock also
    // finds someone to ask.
    let asks = Listener::open(name);
    if asks.is_err() {
        eprintln!("Offcut Helper: it cannot be asked to quit by the setup program");
    }
    // yt-dlp and ffmpeg end with the helper, however it ends.
    if !control::tie_children_to_this_process() {
        eprintln!("Offcut Helper: its tools are not tied to it");
    }
    // A new helper that was ready when the last run ended without a word
    // (Windows shutting down) goes in now, before anything is served.
    let update = updates::settings(&opts, &Engine::default_data_dir());
    if let Some((settings, mode)) = &update
        && !opts.fake
        && Updater::new(settings.clone(), Client::new(*mode), Activity::new()).apply_on_exit()
        && updates::start_again(&raw).is_ok()
    {
        return ExitCode::SUCCESS;
    }
    if updates::this_build(&opts) == updates::Source::Official {
        // After an update, "Installed apps" shows this version.
        let _ = registry::note_version(registry::INSTALLED_KEY, env!("CARGO_PKG_VERSION"));
    }
    let ports: Vec<u16> = opts.port.map_or(PORTS.to_vec(), |p| vec![p]);
    let (listener, port) = match bind_ports(&ports, opts.after_update) {
        Ok(bound) => bound,
        Err(e) => {
            eprintln!("Offcut Helper: none of its ports is free ({e})");
            log::problem("start", "no_free_port");
            return ExitCode::from(1);
        }
    };
    let version = env!("CARGO_PKG_VERSION");
    println!("Offcut Helper {version} on 127.0.0.1:{port}");

    let mut cfg = match config(&opts) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Offcut Helper: could not start its fake YouTube ({e})");
            return ExitCode::from(1);
        }
    };
    let activity = Arc::clone(&cfg.activity);
    let engine = Arc::clone(&cfg.engine);
    if opts.fake {
        log::init(&engine.data_dir.join("logs"));
    }
    let build = build_name(&opts);
    log::event(
        "start",
        &[
            ("version", Field::version(version)),
            ("build", Field::Word(build)),
            ("port", Field::Num(port.into())),
            ("after_update", Field::Num(opts.after_update.into())),
        ],
    );

    let quit_tray = if opts.tray {
        let shown = Arc::clone(&engine);
        let details = move || {
            let (number, release, patch) = registry::windows_build();
            details::text(&details::Details {
                version,
                build,
                port,
                windows: details::windows_line(number, release.as_deref(), patch),
                tools: shown.versions(),
                update: UPDATER.get().map(|u| u.status()),
                free_bytes: shown.free_bytes_at(&helper_core::sys::profile_dir()),
                busy: shown.jobs.busy(),
                errors: log::last_errors(),
            })
        };
        tray::start(
            format!("Offcut Helper {version} · port {port}"),
            Box::new(details),
        )
    } else {
        None
    };
    if opts.tray {
        let shown = if quit_tray.is_some() {
            "shown"
        } else {
            "not available"
        };
        eprintln!("Offcut Helper: tray icon {shown}");
    }
    // Before the server starts, so the page's "update now" always finds it whole.
    if let Some((mut settings, mode)) = update {
        if opts.fake {
            // The fake helper's own folder, never the user's.
            settings.data_dir.clone_from(&engine.data_dir);
        }
        let updater = Updater::new(settings, Client::new(mode), Arc::clone(&activity));
        let tools = Arc::clone(&engine);
        updater.on_refresh(move || tools.set_versions(tools.tools.versions()));
        let args = raw.clone();
        updater.on_restart(move || {
            if let Err(e) = updates::start_again(&args) {
                eprintln!("Offcut Helper: the new version could not be started ({e})");
                log::problem("update", "not_started_again");
            }
            log::event("quit", &[("why", Field::Word("update"))]);
            quit(quit_tray);
        });
        updater.start(updates::START_DELAY);
        cfg.updater = Some(Arc::clone(&updater));
        let _ = UPDATER.set(updater);
    }
    let server = std::thread::Builder::new()
        .name("server".into())
        .spawn(move || serve(listener, port, cfg));
    if server.is_err() {
        eprintln!("Offcut Helper: could not start its server");
        return ExitCode::from(1);
    }
    if let Ok(asks) = asks {
        watch_control(asks, Arc::clone(&activity), engine, quit_tray);
    }
    watch_idle(activity, opts.idle, quit_tray);
    match quit_tray {
        // The tray's loop ends on "Quit" or when the idle watch asks.
        Some(_) => {
            tray::run();
            apply_ready_update();
        }
        // No tray: the idle watch ends the process itself.
        None => loop {
            std::thread::park();
        },
    }
    ExitCode::SUCCESS
}

fn config(opts: &Options) -> std::io::Result<Config> {
    let mut cfg = if opts.fake {
        // Contract §11: the fake yt-dlp and the fake YouTube inside the helper.
        let activity = Activity::new();
        let (engine, _youtube) = helper_server::fake::engine(
            helper_server::fake::temp_data_dir("fake"),
            Arc::clone(&activity),
        )?;
        Config::with_engine(engine, activity)
    } else {
        let cfg = Config::for_this_build();
        // yt-dlp takes about 4 s to start (H1), 36 s on a slow PC (H17): read the versions off the start path.
        let engine = Arc::clone(&cfg.engine);
        let _ = std::thread::Builder::new()
            .name("versions".into())
            .spawn(move || {
                let v = engine.tools.versions();
                log::event(
                    "tools",
                    &[
                        ("ytdlp", Field::version_of(v.ytdlp.as_deref())),
                        ("deno", Field::version_of(v.deno.as_deref())),
                        ("ffmpeg", Field::version_of(v.ffmpeg.as_deref())),
                    ],
                );
                engine.set_versions(v);
            });
        cfg
    };
    cfg.fake = opts.fake;
    if opts.fake {
        // Contract §11: the update card can be shown; the call answers 202.
        let state = opts.update_state.unwrap_or(UpdateState::None);
        let named = matches!(
            state,
            UpdateState::Available | UpdateState::Downloading | UpdateState::Ready
        );
        cfg.fake_update = Some(Update {
            state,
            version: named.then(|| "9.9.9".to_string()),
        });
    }
    if let Some(o) = &opts.origin {
        cfg.origins.exact.push(o.clone());
    }
    cfg.engine.set_free_bytes(opts.free_bytes);
    // Every job folder left by an earlier run goes (contract §7).
    cfg.engine.clear_jobs();
    Ok(cfg)
}

/// Checks the idle clock every second (or sooner for a short test limit).
fn watch_idle(activity: Arc<Activity>, limit: Duration, tray: Option<tray::QuitHandle>) {
    let tick = (limit / 4).clamp(Duration::from_millis(100), Duration::from_secs(1));
    let spawned = std::thread::Builder::new()
        .name("idle".into())
        .spawn(move || {
            loop {
                std::thread::sleep(tick);
                if activity.should_quit(limit) {
                    break;
                }
            }
            log::event("quit", &[("why", Field::Word("idle"))]);
            quit(tray);
        });
    if spawned.is_err() {
        eprintln!("Offcut Helper: no idle watch; it will run until closed");
    }
}

/// The word for this build in the log and in "Copy details".
fn build_name(opts: &Options) -> &'static str {
    if opts.fake {
        "fake"
    } else if cfg!(feature = "store") {
        "store"
    } else if updates::this_build(opts) == updates::Source::Official {
        "installer"
    } else {
        "developer"
    }
}

/// Ends the helper: through the tray's loop when there is one.
fn quit(tray: Option<tray::QuitHandle>) {
    match tray {
        Some(t) => t.quit(),
        None => {
            apply_ready_update();
            std::process::exit(0)
        }
    }
}

/// On the way out: a new helper that is ready takes the program's place,
/// so the next start is already the new version.
fn apply_ready_update() {
    if let Some(updater) = UPDATER.get() {
        updater.apply_on_exit();
    }
}

/// Binds one of the ports. The new copy after an update may come a moment
/// before Windows has freed the old copy's port: it tries for a few seconds.
fn bind_ports(ports: &[u16], after_update: bool) -> std::io::Result<(std::net::TcpListener, u16)> {
    let until = Instant::now() + Duration::from_secs(if after_update { 5 } else { 0 });
    loop {
        match bind(ports) {
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(200)),
            done => return done,
        }
    }
}

/// Answers the setup program and the uninstaller (`control.rs`): a polite
/// ask is refused while busy; a firm one cancels the job first (its tools
/// end with the helper).
fn watch_control(
    listener: Listener,
    activity: Arc<Activity>,
    engine: Arc<Engine>,
    tray: Option<tray::QuitHandle>,
) {
    let spawned = std::thread::Builder::new()
        .name("control".into())
        .spawn(move || {
            loop {
                match listener.wait() {
                    Some(Ask::IfIdle) if activity.is_busy() => listener.say_busy(),
                    Some(Ask::IfIdle) => break,
                    Some(Ask::Now) => {
                        for job in engine.jobs.all() {
                            job.cancel();
                        }
                        break;
                    }
                    None => return,
                }
            }
            log::event("quit", &[("why", Field::Word("asked"))]);
            quit(tray);
        });
    if spawned.is_err() {
        eprintln!("Offcut Helper: it cannot be asked to quit by the setup program");
    }
}

fn link_switch(switch: LinkSwitch, opts: &Options) -> ExitCode {
    let key = opts.link_key.as_deref().unwrap_or(registry::DEFAULT_KEY);
    let done = match switch {
        LinkSwitch::Register => {
            std::env::current_exe().and_then(|exe| registry::register(key, &exe))
        }
        LinkSwitch::Unregister => registry::unregister(key),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Offcut Helper: the link could not be changed ({e})");
            ExitCode::from(1)
        }
    }
}
