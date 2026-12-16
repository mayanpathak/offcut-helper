//! The answer to `GET /v1/hello` (contract §4).

use serde::Serialize;

use crate::contract::{API, API_MINOR, MAX_BYTES, MAX_DURATION_MS};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Hello {
    pub app: &'static str,
    pub version: &'static str,
    pub api: u32,
    pub api_minor: u32,
    pub features: Vec<&'static str>,
    pub caps: Caps,
    pub free_bytes: u64,
    pub tools: Tools,
    pub busy: bool,
    pub update: Update,
    /// Present only in `--fake` mode (§11).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fake: Option<bool>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Caps {
    pub max_duration_ms: u64,
    pub max_bytes: u64,
}

/// The bundled tools' versions; `None` when a tool is missing.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Tools {
    pub ytdlp: Option<String>,
    pub deno: Option<String>,
    pub ffmpeg: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Update {
    pub state: UpdateState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    None,
    Available,
    Downloading,
    Ready,
    Failed,
}

impl Hello {
    /// A hello with this build's fixed parts; the caller fills what changes.
    pub fn new(features: Vec<&'static str>, free_bytes: u64, tools: Tools, busy: bool) -> Self {
        Self {
            app: "offcut-helper",
            version: env!("CARGO_PKG_VERSION"),
            api: API,
            api_minor: API_MINOR,
            features,
            caps: Caps {
                max_duration_ms: MAX_DURATION_MS,
                max_bytes: MAX_BYTES,
            },
            free_bytes,
            tools,
            busy,
            update: Update {
                state: UpdateState::None,
                version: None,
            },
            fake: None,
        }
    }
}
