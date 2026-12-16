//! The error map (contract §3, plan H6): what yt-dlp's error text means.
//! The texts are yt-dlp's own, as H1 recorded them (`docs/trials/h1-ytdlp.md`
//! §6) and as yt-dlp's YouTube code words them. Refusals that come as
//! fields of the details are read in `details.rs`.
//!
//! The order matters: a network failure can mention extraction, and a bot
//! check mentions signing in, so the specific texts are tried first. Any
//! text the map does not know is `unavailable` (H1 §6), never a guess.

use crate::ErrorCode;

/// The code for yt-dlp's error output (stderr). Only `ERROR:` lines count;
/// with none, the whole text is read.
pub fn from_ytdlp_error(stderr: &str) -> ErrorCode {
    let errors: Vec<&str> = stderr
        .lines()
        .filter(|l| l.trim_start().starts_with("ERROR:"))
        .collect();
    let text = if errors.is_empty() {
        stderr.to_lowercase()
    } else {
        errors.join("\n").to_lowercase()
    };
    for (code, signals) in MAP {
        if signals.iter().any(|s| text.contains(s)) {
            return *code;
        }
    }
    ErrorCode::Unavailable
}

/// Each code with the lower-case texts that mean it, in the order tried.
const MAP: &[(ErrorCode, &[&str])] = &[
    (
        ErrorCode::NoNetwork,
        &[
            "getaddrinfo failed",
            "errno 11001",
            "errno 11002",
            "failed to resolve",
            "name or service not known",
            "temporary failure in name resolution",
            "network is unreachable",
            "no route to host",
            "connection refused",
            "connection reset",
            "winerror 10051",
            "winerror 10054",
            "winerror 10060",
            "winerror 10061",
            "winerror 10065",
            "timed out",
            "unable to connect",
            "remote end closed connection",
        ],
    ),
    (
        ErrorCode::BotCheck,
        &[
            "not a bot",
            "confirm you\u{2019}re not a bot",
            "confirm you're not a bot",
        ],
    ),
    (
        ErrorCode::RateLimited,
        &["http error 429", "too many requests"],
    ),
    (
        ErrorCode::Private,
        &["private video", "this video is private"],
    ),
    (
        ErrorCode::AgeRestricted,
        &[
            "confirm your age",
            "age-restricted",
            "age restricted",
            "inappropriate for some users",
        ],
    ),
    (
        ErrorCode::MembersOnly,
        &[
            "members-only",
            "members only",
            "join this channel",
            "available to this channel's members",
            "requires payment",
            "youtube premium",
            "purchase this video",
        ],
    ),
    (
        ErrorCode::GeoBlocked,
        &[
            "in your country",
            "not available in your location",
            "geo restriction",
            "geo-restricted",
        ],
    ),
    (ErrorCode::Drm, &["drm protected", "drm-protected", " drm"]),
    (
        ErrorCode::Upcoming,
        &[
            "live event will begin",
            "premieres in",
            "this live event will",
            "is_upcoming",
            "will begin in",
        ],
    ),
    (
        ErrorCode::Live,
        &[
            "live stream recording is not available",
            "this live stream",
            "is live now",
        ],
    ),
    (
        ErrorCode::ExtractFailed,
        &[
            "unable to extract",
            "unable to download api page",
            "nsig extraction failed",
            "signature extraction failed",
            "please report this issue",
            "failed to parse json",
        ],
    ),
    (
        ErrorCode::Unavailable,
        &[
            "video unavailable",
            "this video is unavailable",
            "has been removed",
            "account associated with this video has been terminated",
            "no longer available",
            "does not exist",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> String {
        format!("[debug] something\nERROR: [youtube] abcdefghijk: {text}\n")
    }

    #[test]
    fn h1s_recorded_texts() {
        for (text, code) in [
            (
                "Private video. If the owner of this video has granted you access, please sign in.",
                ErrorCode::Private,
            ),
            (
                "Sign in to confirm your age. This video may be inappropriate for some users.",
                ErrorCode::AgeRestricted,
            ),
            (
                "This video has been removed for violating YouTube's policy on harassment and bullying.",
                ErrorCode::Unavailable,
            ),
            ("This video is unavailable", ErrorCode::Unavailable),
            (
                "This live stream recording is not available.",
                ErrorCode::Live,
            ),
        ] {
            assert_eq!(from_ytdlp_error(&line(text)), code, "{text}");
        }
    }

    #[test]
    fn the_scripted_texts_of_the_fake() {
        for (text, code) in [
            (
                "Join this channel to get access to members-only content like this video, and other exclusive perks.",
                ErrorCode::MembersOnly,
            ),
            (
                "The uploader has not made this video available in your country",
                ErrorCode::GeoBlocked,
            ),
            ("This video is DRM protected", ErrorCode::Drm),
            (
                "This live event will begin in 3 hours.",
                ErrorCode::Upcoming,
            ),
            (
                "Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser or --cookies for the authentication.",
                ErrorCode::BotCheck,
            ),
            (
                "Unable to extract initial player response; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues",
                ErrorCode::ExtractFailed,
            ),
            (
                "Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed> (caused by TransportError('<urlopen error [Errno 11001] getaddrinfo failed>'))",
                ErrorCode::NoNetwork,
            ),
            ("HTTP Error 429: Too Many Requests", ErrorCode::RateLimited),
        ] {
            assert_eq!(from_ytdlp_error(&line(text)), code, "{text}");
        }
    }

    #[test]
    fn unknown_text_is_unavailable_and_only_error_lines_count() {
        assert_eq!(
            from_ytdlp_error(&line("Something new happened")),
            ErrorCode::Unavailable
        );
        // A warning about a private playlist does not make the video private.
        let text = "WARNING: private video in playlist skipped\nERROR: [youtube] x: This video is unavailable";
        assert_eq!(from_ytdlp_error(text), ErrorCode::Unavailable);
        assert_eq!(from_ytdlp_error(""), ErrorCode::Unavailable);
    }
}
