//! The job calls (contract §7): start one, read its state, follow its
//! events, cancel it.

use helper_core::events::Cursor;
use helper_core::job::Refused;
use serde_json::{Value, json};

use crate::Config;
use crate::http::{Request, Response};
use crate::routes::{checked_id, error, ok_json};

/// A refusal with its numbers (`detail`), as §3 writes it.
pub fn refused(r: Refused) -> Response {
    Response::json(r.code.status(), &r.code.body(r.detail))
}

/// `POST /v1/jobs`: `201` with the new job's state.
pub fn create(req: &Request, cfg: &Config) -> Response {
    let body = match serde_json::from_slice::<Value>(&req.body) {
        Ok(v @ Value::Object(_)) => v,
        _ => return error(helper_core::ErrorCode::BadRequest),
    };
    match cfg.engine.start_job(&body) {
        Ok(job) => Response::json(201, &job.answer()),
        Err(r) => refused(r),
    }
}

/// `GET /v1/jobs`: every job the helper holds.
pub fn list(cfg: &Config) -> Response {
    let jobs: Vec<Value> = cfg.engine.jobs.all().iter().map(|j| j.answer()).collect();
    ok_json(&json!({ "jobs": jobs }))
}

/// `GET /v1/jobs/{id}`.
pub fn state(id: &str, cfg: &Config) -> Response {
    match checked_id(id).and_then(|id| cfg.engine.jobs.get(id)) {
        Ok(job) => ok_json(&job.answer()),
        Err(code) => error(code),
    }
}

/// `DELETE /v1/jobs/{id}`: cancel a running job or drop an ended one; `204`.
pub fn cancel(id: &str, cfg: &Config) -> Response {
    match checked_id(id).and_then(|id| cfg.engine.drop_job(id)) {
        Ok(()) => Response::empty(204),
        Err(code) => error(code),
    }
}

/// `GET /v1/jobs/{id}/events`: newline-delimited states until the end
/// state. The stream keeps the helper awake while it is open.
pub fn events(id: &str, cfg: &Config) -> Response {
    let job = match checked_id(id).and_then(|id| cfg.engine.jobs.get(id)) {
        Ok(job) => job,
        Err(code) => return error(code),
    };
    let hold = cfg.activity.busy();
    let keepalive = cfg.engine.timing.keepalive;
    Response::streamed(
        200,
        "application/x-ndjson",
        Box::new(move |out| {
            let _hold = hold;
            let mut cursor = Cursor::new(keepalive);
            while let Some(line) = cursor.next(&job).text() {
                out.write_all(line.as_bytes())?;
                out.flush()?;
            }
            Ok(())
        }),
    )
}
