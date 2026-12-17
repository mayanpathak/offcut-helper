//! Offcut Helper's server: listens on `127.0.0.1` only (contract §1), runs
//! the §2 checks on every request, then the contract's calls.
//!
//! One thread per connection, at most [`MAX_CONNECTIONS`] at once. Each
//! connection carries one request.

pub mod fake;
pub mod files;
pub mod guard;
pub mod http;
pub mod jobs;
pub mod routes;

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use helper_core::engine::Engine;
use helper_core::hello::Update;
use helper_core::net::{Client, Mode};
use helper_core::tools::Tools;
use helper_core::update::Updater;
use helper_core::ytdlp::Source;
use helper_core::{Activity, ErrorCode, Origins};

use crate::guard::Pass;
use crate::http::{ReadError, Response};

/// Connections served at once; more are closed at once.
pub const MAX_CONNECTIONS: usize = 32;

/// How long a client may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// How long one write may wait for a page that stopped reading.
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Config {
    pub origins: Origins,
    /// `--fake` mode (contract §11).
    pub fake: bool,
    /// The idle clock: jobs, event streams and waiting files hold it busy
    /// (from H7a); `helper-app` quits when it has been idle long enough.
    pub activity: Arc<Activity>,
    /// Probes, jobs, tools and the HTTP client.
    pub engine: Arc<Engine>,
    /// Updates (H14). `None` in a Store build (the Store replaces the whole
    /// package), in `--fake` and in a developer's run: `POST /v1/update`
    /// then answers `not_supported`.
    pub updater: Option<Arc<Updater>>,
    /// `--fake --update-state` (contract §11): the update state `hello`
    /// shows and `POST /v1/update` answers, so the page's card can be shown.
    pub fake_update: Option<Update>,
}

impl Config {
    /// The real helper: the tools it finds (`tools.rs`), its own folder,
    /// YouTube over WinHTTP.
    pub fn for_this_build() -> Self {
        let activity = Activity::new();
        let tools = Tools::find(cfg!(debug_assertions));
        let data_dir = Engine::default_data_dir();
        let source = match &tools.ytdlp {
            Some(exe) => Source::Program {
                exe: exe.clone(),
                deno: tools.deno.clone(),
                data_dir: data_dir.clone(),
            },
            None => Source::Missing,
        };
        let engine = Engine::new(
            source,
            Client::new(Mode::Internet),
            tools,
            data_dir,
            Arc::clone(&activity),
        );
        Self::with_engine(engine, activity)
    }

    /// A helper around a given engine (`--fake`, tests). Its janitor
    /// starts here (the 30-minute rule, stray folders).
    pub fn with_engine(engine: Engine, activity: Arc<Activity>) -> Self {
        let engine = Arc::new(engine);
        engine.start_janitor();
        Self {
            origins: Origins::for_this_build(),
            fake: false,
            activity,
            engine,
            updater: None,
            fake_update: None,
        }
    }
}

/// Binds the first free port of `ports` on 127.0.0.1 (contract §1), so
/// that no other program can bind it too (H11: `SO_EXCLUSIVEADDRUSE`).
pub fn bind(ports: &[u16]) -> std::io::Result<(TcpListener, u16)> {
    let mut last = std::io::Error::new(std::io::ErrorKind::AddrInUse, "no port given");
    for port in ports {
        match helper_core::sys::listen_exclusive(*port) {
            Ok(listener) => {
                let actual = listener.local_addr()?.port();
                return Ok((listener, actual));
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Serves until the listener fails. Each connection gets its own thread.
pub fn serve(listener: TcpListener, port: u16, cfg: Config) {
    let cfg = Arc::new(cfg);
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::SeqCst);
            drop(stream);
            continue;
        }
        let cfg = Arc::clone(&cfg);
        let open = Arc::clone(&open);
        let spawned = std::thread::Builder::new()
            .name("conn".into())
            .spawn(move || {
                handle(stream, port, &cfg);
                open.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            // The thread could not start; its closure, and the stream, are dropped.
        }
    }
}

/// One connection: read, check, answer.
pub fn handle(mut stream: TcpStream, port: u16, cfg: &Config) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let req = match http::read_request(&mut stream) {
        Ok(r) => r,
        Err(ReadError::Closed) => return,
        // The head could not be read, so no origin is known: a bare 400.
        Err(ReadError::Malformed) => {
            let _ = Response::empty(400).write_to(&mut stream);
            return;
        }
        // The head was read: the §2 checks run first, then `bad_request`.
        Err(ReadError::TooLarge(head)) => {
            let response = match guard::check(&head, port, &cfg.origins) {
                Err(why) => guard::refused(why, &head),
                Ok(Pass::Preflight { origin } | Pass::Call { origin }) => {
                    guard::with_cors(bad_request(), &origin)
                }
            };
            let _ = response.write_to(&mut stream);
            return;
        }
    };
    let response = match guard::check(&req, port, &cfg.origins) {
        Err(why) => guard::refused(why, &req),
        Ok(Pass::Preflight { origin }) => guard::preflight(&origin),
        Ok(Pass::Call { origin }) => guard::with_cors(routes::route(&req, cfg), &origin),
    };
    let _ = response.write_to(&mut stream);
    let _ = stream.flush();
}

/// The `bad_request` answer for a body that is too large or not JSON.
pub fn bad_request() -> Response {
    routes::error(ErrorCode::BadRequest)
}
