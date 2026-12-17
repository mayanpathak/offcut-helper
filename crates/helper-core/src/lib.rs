//! Offcut Helper's core: the frozen contract's constants and types
//! (`docs/contract-v1.md`), its error codes, the link rule, yt-dlp's details
//! and their error map, the probes, the jobs (fetch, join, events), the HTTP
//! client (WinHTTP), and the few Windows calls the helper needs.

pub mod captions;
pub mod collect;
pub mod contract;
pub mod details;
pub mod engine;
pub mod error;
pub mod events;
pub mod fetch;
pub mod hello;
pub mod idle;
pub mod job;
pub mod join;
pub mod link;
pub mod log;
pub mod manifest;
pub mod mp4;
pub mod net;
pub mod part;
pub mod pgp;
pub mod probe;
pub mod refusal;
pub mod sys;
pub mod tools;
pub mod update;
mod update_files;
pub mod worker;
pub mod ytdlp;

pub use contract::{Origins, PORTS};
pub use error::{Action, ErrorCode};
pub use idle::{Activity, Busy, IDLE_LIMIT};
