//! The fakes of contract §10: the scripted videos, the details a fake
//! yt-dlp prints for them, and the fake YouTube that serves their media,
//! captions, stills and thumbnails. Used by the `fake-ytdlp` program, by
//! the helper's tests, and inside the helper in `--fake` mode (§11).

pub mod captions;
pub mod details;
pub mod media;
pub mod script;
pub mod youtube;

/// The yt-dlp version the fake claims to be.
pub const VERSION: &str = "2026.12.12";

/// What the fake yt-dlp's details mode (`-J`) gives for `id`: the details
/// as JSON text, or yt-dlp's own error line. `first_try` says whether this
/// is the first call for `id` (for `FAKEbot0002`).
pub fn details_for(
    id: &str,
    base: &str,
    generation: u32,
    first_try: bool,
) -> Result<String, String> {
    use script::{Outcome, outcome};
    let kind = match outcome(id) {
        Outcome::Details(kind) => kind,
        Outcome::Error(text) => return Err(format!("ERROR: [youtube] {id}: {text}")),
        Outcome::BotOnce if first_try => {
            return Err(format!("ERROR: [youtube] {id}: {}", script::BOT));
        }
        Outcome::BotOnce => script::Kind::Short,
    };
    Ok(details::details_at(id, kind, base, generation).to_string())
}
