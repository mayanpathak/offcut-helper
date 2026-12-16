//! Offcut Helper's core: the frozen contract's constants and types
//! (`docs/contract-v1.md`), its error codes, and the few Windows calls the
//! helper needs (random IDs, free disk space).

pub mod contract;
pub mod error;
pub mod hello;
pub mod idle;
pub mod sys;

pub use contract::{Origins, PORTS};
pub use error::{Action, ErrorCode};
pub use idle::{Activity, Busy, IDLE_LIMIT};
