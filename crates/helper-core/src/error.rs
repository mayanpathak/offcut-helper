//! The contract's error codes (§3): each with its status, action and message.
//! A message is plain English and never holds a link, an ID or a title.

use serde::Serialize;
use serde_json::{Map, Value, json};

/// What the page should offer the user (§3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    PickAnother,
    Retry,
    UpdateHelper,
    FreeDisk,
    PickPart,
    DropFile,
    None,
}

/// Every code the helper may send (§3). The order is the contract's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    BadRequest,
    LinkNotSupported,
    Playlist,
    NotFound,
    ProbeExpired,
    Private,
    AgeRestricted,
    MembersOnly,
    Unavailable,
    GeoBlocked,
    Drm,
    Live,
    Upcoming,
    TooLongPickPart,
    NoSupportedFormat,
    CaptionsUnavailable,
    StillsUnavailable,
    NotSupported,
    HelperBusy,
    NoNetwork,
    BotCheck,
    RateLimited,
    ExtractFailed,
    NeedsUpdate,
    HelperOutdated,
    ToolBlocked,
    MergeFailed,
    DiskFull,
    Cancelled,
    Internal,
}

use Action as A;
use ErrorCode as E;

impl ErrorCode {
    pub const ALL: [ErrorCode; 30] = [
        E::BadRequest,
        E::LinkNotSupported,
        E::Playlist,
        E::NotFound,
        E::ProbeExpired,
        E::Private,
        E::AgeRestricted,
        E::MembersOnly,
        E::Unavailable,
        E::GeoBlocked,
        E::Drm,
        E::Live,
        E::Upcoming,
        E::TooLongPickPart,
        E::NoSupportedFormat,
        E::CaptionsUnavailable,
        E::StillsUnavailable,
        E::NotSupported,
        E::HelperBusy,
        E::NoNetwork,
        E::BotCheck,
        E::RateLimited,
        E::ExtractFailed,
        E::NeedsUpdate,
        E::HelperOutdated,
        E::ToolBlocked,
        E::MergeFailed,
        E::DiskFull,
        E::Cancelled,
        E::Internal,
    ];

    /// The code as the contract spells it, plus its status, action and message.
    const fn row(self) -> (&'static str, u16, Action, &'static str) {
        match self {
            E::BadRequest => (
                "bad_request",
                400,
                A::None,
                "The page sent a request the helper can't read.",
            ),
            E::LinkNotSupported => (
                "link_not_supported",
                400,
                A::PickAnother,
                "That isn't a link to a YouTube video. Paste the link of one video.",
            ),
            E::Playlist => (
                "playlist",
                400,
                A::PickAnother,
                "That is a playlist. Paste the link of one video from it.",
            ),
            E::NotFound => (
                "not_found",
                404,
                A::None,
                "The helper has no such item. It may have been cleared.",
            ),
            E::ProbeExpired => (
                "probe_expired",
                410,
                A::Retry,
                "The video's details are out of date. Paste the link again.",
            ),
            E::Private => (
                "private",
                422,
                A::PickAnother,
                "This video is private, so it can't be fetched.",
            ),
            E::AgeRestricted => (
                "age_restricted",
                422,
                A::PickAnother,
                "This video is age-restricted, so it can't be fetched.",
            ),
            E::MembersOnly => (
                "members_only",
                422,
                A::PickAnother,
                "This video is for the channel's members only, so it can't be fetched.",
            ),
            E::Unavailable => (
                "unavailable",
                422,
                A::PickAnother,
                "This video isn't available. It may have been removed.",
            ),
            E::GeoBlocked => (
                "geo_blocked",
                422,
                A::PickAnother,
                "This video isn't available in your country.",
            ),
            E::Drm => (
                "drm",
                422,
                A::PickAnother,
                "This video is copy-protected, so it can't be fetched.",
            ),
            E::Live => (
                "live",
                422,
                A::PickAnother,
                "This is a live stream. Try again once its recording is available.",
            ),
            E::Upcoming => (
                "upcoming",
                422,
                A::PickAnother,
                "This video hasn't started yet.",
            ),
            E::TooLongPickPart => (
                "too_long_pick_part",
                422,
                A::PickPart,
                "This video is too long. Pick the part you want.",
            ),
            E::NoSupportedFormat => (
                "no_supported_format",
                422,
                A::PickAnother,
                "This video isn't offered in a format Offcut can use.",
            ),
            E::CaptionsUnavailable => (
                "captions_unavailable",
                404,
                A::None,
                "This video has no captions in that language.",
            ),
            E::StillsUnavailable => (
                "stills_unavailable",
                404,
                A::None,
                "This video has no preview pictures.",
            ),
            E::NotSupported => (
                "not_supported",
                501,
                A::None,
                "This helper can't do that yet.",
            ),
            E::HelperBusy => (
                "helper_busy",
                409,
                A::Retry,
                "The helper is busy with another video.",
            ),
            E::NoNetwork => (
                "no_network",
                503,
                A::Retry,
                "YouTube can't be reached. Check the internet connection.",
            ),
            E::BotCheck => (
                "bot_check",
                503,
                A::Retry,
                "YouTube asked to check this connection. Try again in a few minutes.",
            ),
            E::RateLimited => (
                "rate_limited",
                503,
                A::Retry,
                "YouTube asked to slow down. Try again in a few minutes.",
            ),
            E::ExtractFailed => (
                "extract_failed",
                502,
                A::UpdateHelper,
                "YouTube changed something. The helper needs an update.",
            ),
            E::NeedsUpdate => (
                "needs_update",
                503,
                A::UpdateHelper,
                "The helper is updating its tools. Try again shortly.",
            ),
            E::HelperOutdated => (
                "helper_outdated",
                426,
                A::UpdateHelper,
                "This version of the helper is too old. Please update it.",
            ),
            E::ToolBlocked => (
                "tool_blocked",
                500,
                A::DropFile,
                "Windows or an antivirus stopped the helper's tools. Drop the video file instead.",
            ),
            E::MergeFailed => (
                "merge_failed",
                500,
                A::Retry,
                "Joining the video and its sound failed. Try again.",
            ),
            E::DiskFull => (
                "disk_full",
                507,
                A::FreeDisk,
                "There isn't enough free space on this computer for this video.",
            ),
            E::Cancelled => ("cancelled", 409, A::None, "Cancelled."),
            E::Internal => (
                "internal",
                500,
                A::Retry,
                "Something went wrong in the helper. Try again.",
            ),
        }
    }

    pub const fn as_str(self) -> &'static str {
        self.row().0
    }

    pub const fn status(self) -> u16 {
        self.row().1
    }

    pub const fn action(self) -> Action {
        self.row().2
    }

    pub const fn message(self) -> &'static str {
        self.row().3
    }

    /// The `error` object (§3), as a job's state carries it.
    pub fn object(self, detail: Option<Map<String, Value>>) -> Value {
        let mut o =
            json!({ "code": self.as_str(), "message": self.message(), "action": self.action() });
        if let (Some(d), Some(map)) = (detail, o.as_object_mut())
            && !d.is_empty()
        {
            map.insert("detail".into(), Value::Object(d));
        }
        o
    }

    /// The whole answer body: `{ "error": { … } }` (§3).
    pub fn body(self, detail: Option<Map<String, Value>>) -> Value {
        json!({ "error": self.object(detail) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn schema() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../contract/v1/schema.json");
        let text = std::fs::read_to_string(path).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    fn strings(v: &Value) -> BTreeSet<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(String::from))
            .collect()
    }

    #[test]
    fn codes_are_exactly_the_schemas() {
        let schema = schema();
        let want = strings(&schema["$defs"]["errorCode"]["enum"]);
        let have: BTreeSet<String> = ErrorCode::ALL
            .iter()
            .map(|c| c.as_str().to_string())
            .collect();
        assert_eq!(want.len(), 30);
        assert_eq!(have, want);
    }

    #[test]
    fn actions_are_exactly_the_schemas() {
        let schema = schema();
        let want = strings(&schema["$defs"]["errorAction"]["enum"]);
        let have: BTreeSet<String> = ErrorCode::ALL
            .iter()
            .filter_map(|c| serde_json::to_value(c.action()).ok())
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        assert!(have.is_subset(&want), "{have:?} not in {want:?}");
    }

    #[test]
    fn statuses_and_actions_follow_the_contracts_table() {
        assert_eq!(
            (E::HelperBusy.status(), E::HelperBusy.action()),
            (409, A::Retry)
        );
        assert_eq!(
            (E::DiskFull.status(), E::DiskFull.action()),
            (507, A::FreeDisk)
        );
        assert_eq!(
            (E::ToolBlocked.status(), E::ToolBlocked.action()),
            (500, A::DropFile)
        );
        assert_eq!(
            (E::HelperOutdated.status(), E::HelperOutdated.action()),
            (426, A::UpdateHelper)
        );
        assert_eq!(
            (E::TooLongPickPart.status(), E::TooLongPickPart.action()),
            (422, A::PickPart)
        );
        assert_eq!(E::ProbeExpired.status(), 410);
        for code in ErrorCode::ALL {
            assert!((400..600).contains(&code.status()), "{code:?}");
            assert!(!code.message().contains("http"), "{code:?}");
        }
    }

    #[test]
    fn body_has_the_contracts_shape() {
        let mut detail = Map::new();
        detail.insert("needed_bytes".into(), json!(10));
        let b = E::DiskFull.body(Some(detail));
        assert_eq!(b["error"]["code"], "disk_full");
        assert_eq!(b["error"]["action"], "free_disk");
        assert_eq!(b["error"]["detail"]["needed_bytes"], 10);
        let plain = E::Internal.body(None);
        assert!(plain["error"].get("detail").is_none());
    }
}
