//! The contract's calls (§4–§7). A call not in this build (`update` where
//! there is no updater) answers `not_supported`; any other path `not_found`.

use helper_core::ErrorCode;
use helper_core::hello::{Hello, Update};
use helper_core::sys;
use serde_json::Value;

use crate::http::{Request, Response};
use crate::{Config, files, jobs};

/// What the helper can do in this build (contract §4, `features`).
pub const FEATURES: &[&str] = &["captions", "stills", "part", "ranges"];

pub fn route(req: &Request, cfg: &Config) -> Response {
    let segs: Vec<&str> = req.path.trim_start_matches('/').split('/').collect();
    // A withdrawn helper starts no new work (contract §3, `helper_outdated`);
    // what is already running, and `hello` and `update`, go on.
    let starts_work = matches!(
        (req.method.as_str(), segs.as_slice()),
        ("POST", ["v1", "probe" | "jobs"])
    );
    if starts_work && cfg.updater.as_ref().is_some_and(|u| u.helper_outdated()) {
        return error(ErrorCode::HelperOutdated);
    }
    match (req.method.as_str(), segs.as_slice()) {
        ("GET", ["v1", "hello"]) => hello(cfg),
        ("POST", ["v1", "update"]) => update(cfg),
        ("POST", ["v1", "probe"]) => probe(req, cfg),
        ("GET", ["v1", "probes", id, "thumbnail"]) => thumbnail(id, cfg),
        ("GET", ["v1", "probes", id, "captions"]) => captions(req, id, cfg),
        ("GET", ["v1", "probes", id, "stills"]) => stills(id, cfg),
        ("GET", ["v1", "probes", id, "stills", n]) => sheet(id, n, cfg),
        ("POST", ["v1", "jobs"]) => jobs::create(req, cfg),
        ("GET", ["v1", "jobs"]) => jobs::list(cfg),
        ("GET", ["v1", "jobs", id]) => jobs::state(id, cfg),
        ("GET", ["v1", "jobs", id, "events"]) => jobs::events(id, cfg),
        ("DELETE", ["v1", "jobs", id]) => jobs::cancel(id, cfg),
        ("GET", ["v1", "jobs", id, "files", n]) => files::file(req, id, n, cfg),
        ("POST", ["v1", "jobs", id, "received"]) => files::received(id, cfg),
        // Reserved for a later design (contract §7).
        ("POST", ["v1", "jobs", _, "release"]) => error(ErrorCode::NotSupported),
        _ => error(ErrorCode::NotFound),
    }
}

pub fn error(code: ErrorCode) -> Response {
    Response::json(code.status(), &code.body(None))
}

pub fn ok_json(value: &Value) -> Response {
    Response::json(200, value)
}

fn hello(cfg: &Config) -> Response {
    let free = cfg.engine.free_bytes_at(&sys::profile_dir());
    let busy = cfg.engine.jobs.busy();
    let mut h = Hello::new(FEATURES.to_vec(), free, cfg.engine.versions(), busy);
    if cfg.fake {
        h.fake = Some(true);
    }
    if let Some(u) = update_state(cfg) {
        h.update = u;
    }
    match serde_json::to_value(&h) {
        Ok(v) => ok_json(&v),
        Err(_) => error(ErrorCode::Internal),
    }
}

/// The update state, where this build has one to tell.
fn update_state(cfg: &Config) -> Option<Update> {
    match &cfg.updater {
        Some(u) => Some(u.status()),
        None => cfg.fake_update.clone(),
    }
}

/// `POST /v1/update` (contract §4): check now, and put a new helper in
/// place as soon as no job runs. `202` with the update object.
fn update(cfg: &Config) -> Response {
    let state = match &cfg.updater {
        Some(u) => Some(u.request()),
        None => cfg.fake_update.clone(),
    };
    match state.map(|s| serde_json::to_value(&s)) {
        Some(Ok(v)) => Response::json(202, &v),
        Some(Err(_)) => error(ErrorCode::Internal),
        None => error(ErrorCode::NotSupported),
    }
}

/// The request's JSON body as an object, or `bad_request`.
pub fn body_object(req: &Request) -> Result<serde_json::Map<String, Value>, ErrorCode> {
    match serde_json::from_slice::<Value>(&req.body) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(ErrorCode::BadRequest),
    }
}

fn probe(req: &Request, cfg: &Config) -> Response {
    let url = match body_object(req) {
        Ok(m) => match m.get("url") {
            Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 2000 => s.clone(),
            _ => return error(ErrorCode::BadRequest),
        },
        Err(code) => return error(code),
    };
    match cfg.engine.probe(&url) {
        Ok(p) => ok_json(&p.answer()),
        Err(code) => error(code),
    }
}

/// A well-formed ID (32 lowercase hex), else `not_found` without a lookup.
pub fn checked_id(id: &str) -> Result<&str, ErrorCode> {
    let ok = id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok { Ok(id) } else { Err(ErrorCode::NotFound) }
}

fn thumbnail(id: &str, cfg: &Config) -> Response {
    let found = checked_id(id)
        .and_then(|id| cfg.engine.probes.get(id))
        .and_then(|p| cfg.engine.thumbnail(&p));
    match found {
        Ok(t) => Response::bytes(200, Some(&t.0), t.1.clone()),
        Err(code) => error(code),
    }
}

/// A query parameter's value; `Err` if it is given twice.
pub fn query_param<'a>(query: &'a str, name: &str) -> Result<Option<&'a str>, ErrorCode> {
    let mut found = query.split('&').filter_map(|kv| {
        kv.split_once('=')
            .filter(|(k, _)| *k == name)
            .map(|(_, v)| v)
    });
    match (found.next(), found.next()) {
        (one, None) => Ok(one),
        _ => Err(ErrorCode::BadRequest),
    }
}

/// `GET /v1/probes/{id}/captions?language=en` (contract §6).
fn captions(req: &Request, id: &str, cfg: &Config) -> Response {
    let language = match query_param(&req.query, "language") {
        Ok(Some(l))
            if l.is_empty()
                || l.len() > 16
                || !l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            return error(ErrorCode::BadRequest);
        }
        Ok(l) => l,
        Err(code) => return error(code),
    };
    let found = checked_id(id)
        .and_then(|id| cfg.engine.probes.get(id))
        .and_then(|p| cfg.engine.captions(&p, language));
    match found {
        Ok(answer) => ok_json(&answer),
        Err(code) => error(code),
    }
}

/// `GET /v1/probes/{id}/stills` (contract §6).
fn stills(id: &str, cfg: &Config) -> Response {
    let found = checked_id(id)
        .and_then(|id| cfg.engine.probes.get(id))
        .and_then(|p| cfg.engine.stills(&p));
    match found {
        Ok(answer) => ok_json(&answer),
        Err(code) => error(code),
    }
}

/// `GET /v1/probes/{id}/stills/{n}`: sheet `n` as an image.
fn sheet(id: &str, n: &str, cfg: &Config) -> Response {
    let number = if !n.is_empty() && n.len() <= 6 && n.bytes().all(|b| b.is_ascii_digit()) {
        n.parse::<usize>().map_err(|_| ErrorCode::NotFound)
    } else {
        Err(ErrorCode::NotFound)
    };
    let found = number.and_then(|n| {
        let p = checked_id(id).and_then(|id| cfg.engine.probes.get(id))?;
        cfg.engine.still_sheet(&p, n)
    });
    match found {
        Ok(image) => Response::bytes(200, Some(&image.0), image.1.clone()),
        Err(code) => error(code),
    }
}
