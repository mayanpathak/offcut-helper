//! Offcut Helper's core: the frozen contract's constants and types
//! (`docs/contract-v1.md`), its error codes, the link rule, yt-dlp's details
//! and their error map, the probes, the HTTP client (WinHTTP), and the few
//! Windows calls the helper needs.

pub mod captions;
pub mod contract;
pub mod details;
pub mod engine;
pub mod error;
pub mod hello;
pub mod idle;
pub mod link;
pub mod mp4;
pub mod net;
pub mod probe;
pub mod refusal;
pub mod sys;
pub mod tools;
pub mod ytdlp;

pub use contract::{Origins, PORTS};
pub use error::{Action, ErrorCode};
pub use idle::{Activity, Busy, IDLE_LIMIT};
