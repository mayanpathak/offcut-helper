//! Offcut Helper. Started with nothing, or by the browser with exactly
//! `offcut-helper://start` (plan D-2, D-4); one copy per session; serves the
//! contract on the first free port of its three on 127.0.0.1; shows a tray
//! icon; quits after 10 idle minutes (contract §7).
//!
//! Developer switches (`--fake`, `--port`, `--register-link`, …: `args.rs`)
//! need a debug build or the `fake` feature. A release build has no console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod instance;
mod registry;
mod tray;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use helper_core::{Activity, PORTS};
use helper_server::{Config, bind, serve};

use crate::args::{LinkSwitch, Options};
use crate::instance::Claim;

/// Exit codes: 0 done (or another copy already runs), 1 could not start,
/// 2 arguments refused.
const REFUSED: u8 = 2;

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
    let _instance = match instance::claim(name) {
        Ok(Claim::First(i)) => i,
        // The page finds the copy that is already running.
        Ok(Claim::Taken) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Offcut Helper: could not check for another copy ({e})");
            return ExitCode::from(1);
        }
    };
    let ports: Vec<u16> = opts.port.map_or(PORTS.to_vec(), |p| vec![p]);
    let (listener, port) = match bind(&ports) {
        Ok(bound) => bound,
        Err(e) => {
            eprintln!("Offcut Helper: none of its ports is free ({e})");
            return ExitCode::from(1);
        }
    };
    let version = env!("CARGO_PKG_VERSION");
    println!("Offcut Helper {version} on 127.0.0.1:{port}");

    let cfg = match config(&opts) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Offcut Helper: could not start its fake YouTube ({e})");
            return ExitCode::from(1);
        }
    };
    let activity = Arc::clone(&cfg.activity);
    let server = std::thread::Builder::new()
        .name("server".into())
        .spawn(move || serve(listener, port, cfg));
    if server.is_err() {
        eprintln!("Offcut Helper: could not start its server");
        return ExitCode::from(1);
    }

    let quit_tray = if opts.tray {
        tray::start(format!("Offcut Helper {version} · port {port}"))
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
    watch_idle(activity, opts.idle, quit_tray);
    match quit_tray {
        // The tray's loop ends on "Quit" or when the idle watch asks.
        Some(_) => tray::run(),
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
        // yt-dlp takes about 4 s to start (H1): read the versions off the start path.
        let engine = Arc::clone(&cfg.engine);
        let _ = std::thread::Builder::new()
            .name("versions".into())
            .spawn(move || engine.set_versions(engine.tools.versions()));
        cfg
    };
    cfg.fake = opts.fake;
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
            match tray {
                Some(t) => t.quit(),
                None => std::process::exit(0),
            }
        });
    if spawned.is_err() {
        eprintln!("Offcut Helper: no idle watch; it will run until closed");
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
