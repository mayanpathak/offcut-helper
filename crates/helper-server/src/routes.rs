//! The contract's calls. H3 serves `hello`; the other calls of §4–§7 answer
//! `not_supported` until their prompts build them, and every other path
//! answers `not_found`.

use helper_core::ErrorCode;
use helper_core::hello::{Hello, Tools};
use helper_core::sys;

use crate::Config;
use crate::http::{Request, Response};

/// What the helper can do in this build (contract §4, `features`).
const FEATURES: &[&str] = &[];

pub fn route(req: &Request, cfg: &Config) -> Response {
    let path = req.path.as_str();
    match (req.method.as_str(), path) {
        ("GET", "/v1/hello") => hello(cfg),
        ("POST", "/v1/update") => error(ErrorCode::NotSupported),
        ("POST", "/v1/probe") | ("GET", "/v1/jobs") | ("POST", "/v1/jobs") => {
            error(ErrorCode::NotSupported)
        }
        (_, p) if p.starts_with("/v1/probes/") || p.starts_with("/v1/jobs/") => {
            error(ErrorCode::NotSupported)
        }
        _ => error(ErrorCode::NotFound),
    }
}

pub fn error(code: ErrorCode) -> Response {
    Response::json(code.status(), &code.body(None))
}

fn hello(cfg: &Config) -> Response {
    let free = cfg
        .free_bytes_override
        .unwrap_or_else(|| sys::free_bytes(&sys::profile_dir()).unwrap_or(0));
    let mut h = Hello::new(FEATURES.to_vec(), free, Tools::default(), false);
    if cfg.fake {
        h.fake = Some(true);
    }
    match serde_json::to_value(&h) {
        Ok(v) => Response::json(200, &v),
        Err(_) => error(ErrorCode::Internal),
    }
}
