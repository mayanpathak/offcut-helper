//! The scripted videos of contract §10: what each ID makes the helper meet.
//! Error texts are yt-dlp's own, as H1 recorded them where it could.

/// What `-J` does for an ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Prints details; the details' shape comes from `Kind`.
    Details(Kind),
    /// Prints `ERROR: [youtube] <id>: <text>` and exits 1.
    Error(&'static str),
    /// A bot check on the first try, details on the next (needs the state folder).
    BotOnce,
}

/// The kinds of details a scripted video has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 60 s; 1080p and 720p; automatic captions with punctuation; stills.
    Short,
    /// 20 min; chapters; automatic captions without punctuation, speaker marks, tags.
    Long,
    /// Creator captions only; 13 dubs; 60 fps.
    CreatorDubbed60,
    /// No captions and no stills.
    Bare,
    /// `age_limit` 18 and `needs_auth`, no error.
    AgeByField,
    /// Live now: `is_live`, no duration.
    LiveNow,
    /// Only VP9, AV1 and Opus.
    NoH264,
    /// 10 min, otherwise like `Short` (for slow, broken and resumed downloads).
    TenMinutes,
}

pub const BOT: &str = "Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser or --cookies for the authentication.";

/// The 22 IDs of contract §10, in its order.
pub const SCRIPT: [(&str, Outcome); 22] = [
    ("FAKEok00001", Outcome::Details(Kind::Short)),
    ("FAKEok00002", Outcome::Details(Kind::Long)),
    ("FAKEok00003", Outcome::Details(Kind::CreatorDubbed60)),
    ("FAKEnocaps1", Outcome::Details(Kind::Bare)),
    // The missing index is the fake YouTube's part; the details are ordinary.
    ("FAKEnoindx1", Outcome::Details(Kind::Short)),
    (
        "FAKEprivat1",
        Outcome::Error(
            "Private video. If the owner of this video has granted you access, please sign in. Use --cookies-from-browser or --cookies for the authentication.",
        ),
    ),
    (
        "FAKEage0001",
        Outcome::Error(
            "Sign in to confirm your age. This video may be inappropriate for some users. Use --cookies-from-browser or --cookies for the authentication.",
        ),
    ),
    ("FAKEage0002", Outcome::Details(Kind::AgeByField)),
    (
        "FAKEmember1",
        Outcome::Error(
            "Join this channel to get access to members-only content like this video, and other exclusive perks.",
        ),
    ),
    ("FAKEgone001", Outcome::Error("This video is unavailable")),
    (
        "FAKEgeo0001",
        Outcome::Error("The uploader has not made this video available in your country"),
    ),
    ("FAKEdrm0001", Outcome::Error("This video is DRM protected")),
    ("FAKElive001", Outcome::Details(Kind::LiveNow)),
    (
        "FAKEsoon001",
        Outcome::Error("This live event will begin in 3 hours."),
    ),
    ("FAKEnoh2641", Outcome::Details(Kind::NoH264)),
    ("FAKEbot0001", Outcome::Error(BOT)),
    ("FAKEbot0002", Outcome::BotOnce),
    // Too many requests is the fake YouTube's answer for captions; the details are ordinary.
    ("FAKErate001", Outcome::Details(Kind::Short)),
    (
        "FAKEbroken1",
        Outcome::Error(
            "Unable to extract initial player response; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues",
        ),
    ),
    ("FAKEslow001", Outcome::Details(Kind::TenMinutes)),
    ("FAKEdrop001", Outcome::Details(Kind::TenMinutes)),
    (
        "FAKEnonet01",
        Outcome::Error(
            "Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed> (caused by TransportError('<urlopen error [Errno 11001] getaddrinfo failed>'))",
        ),
    ),
];

/// The outcome for an ID; an unscripted ID is a video that does not exist.
pub fn outcome(id: &str) -> Outcome {
    SCRIPT
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, o)| *o)
        .unwrap_or(Outcome::Error("This video is unavailable"))
}

/// The kind of details an ID prints, or `None` for an ID that fails.
/// `FAKEbot0002` prints a short video's details once its bot check is past.
pub fn kind_of(id: &str) -> Option<Kind> {
    match outcome(id) {
        Outcome::Details(kind) => Some(kind),
        Outcome::BotOnce => Some(Kind::Short),
        Outcome::Error(_) => None,
    }
}
