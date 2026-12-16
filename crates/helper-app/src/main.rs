//! Offcut Helper. H3: binds the first free port of the contract's three on
//! 127.0.0.1 and serves. The tray, the single instance, the link handler
//! and the idle quit come in H5.
//!
//! `--fake` (contract §11) needs a debug build or the `fake` feature; `--origin <o>` adds an
//! allowed origin in that mode only.

use helper_core::PORTS;
use helper_server::{Config, bind, serve};

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::for_this_build();
    if args.iter().any(|a| a == "--fake") {
        // A release build answers `--fake` only when built with the `fake` feature.
        if !cfg!(any(debug_assertions, feature = "fake")) {
            eprintln!("--fake is not available in this build");
            return std::process::ExitCode::from(2);
        }
        cfg.fake = true;
        if let Some(o) = value_of(&args, "--origin") {
            cfg.origins.exact.push(o);
        }
        if let Some(b) = value_of(&args, "--free-bytes").and_then(|v| v.parse().ok()) {
            cfg.free_bytes_override = Some(b);
        }
    }
    let (listener, port) = match bind(&PORTS) {
        Ok(bound) => bound,
        Err(e) => {
            eprintln!("Offcut Helper: none of its ports is free ({e})");
            return std::process::ExitCode::from(1);
        }
    };
    println!(
        "Offcut Helper {} on 127.0.0.1:{port}",
        env!("CARGO_PKG_VERSION")
    );
    serve(listener, port, cfg);
    std::process::ExitCode::SUCCESS
}

fn value_of(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
