//! The link rule (contract §5, plan B-3): the user's text never reaches
//! yt-dlp. The helper takes the 11-character video ID out of a YouTube link
//! and builds the watch link itself.

use crate::ErrorCode;

/// At most this many characters are read (contract §5).
pub const MAX_LINK: usize = 2000;

/// The video ID from what the user pasted, or why it is refused:
/// `playlist` for a playlist link without a video, else `link_not_supported`.
pub fn video_id(text: &str) -> Result<String, ErrorCode> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_LINK {
        return Err(ErrorCode::LinkNotSupported);
    }
    let rest = strip_scheme(text);
    let (host, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = host.to_ascii_lowercase();
    let (path, query) = split_path(path_and_query);
    let id = match host.as_str() {
        "youtu.be" => first_segment(path),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" => from_youtube_path(path, query)?,
        _ => None,
    };
    match id {
        Some(id) if is_id(id) => Ok(id.to_string()),
        _ => Err(ErrorCode::LinkNotSupported),
    }
}

/// `https://www.youtube.com/watch?v=<ID>`: the only link the helper passes on.
pub fn watch_link(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// Exactly 11 characters of `A–Z a–z 0–9 _ -`.
pub fn is_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn strip_scheme(text: &str) -> &str {
    for scheme in ["https://", "http://"] {
        if text.len() >= scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme) {
            return &text[scheme.len()..];
        }
    }
    text
}

/// The path and the query, without a fragment.
fn split_path(s: &str) -> (&str, &str) {
    let s = s.split('#').next().unwrap_or("");
    match s.split_once('?') {
        Some((p, q)) => (p, q),
        None => (s, ""),
    }
}

fn first_segment(path: &str) -> Option<&str> {
    let p = path.strip_prefix('/')?;
    let seg = p.split('/').next()?;
    // `youtu.be/<ID>` and nothing deeper.
    (p == seg || p == format!("{seg}/")).then_some(seg)
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| {
        kv.split_once('=')
            .filter(|(k, _)| *k == name)
            .map(|(_, v)| v)
    })
}

fn from_youtube_path<'a>(path: &'a str, query: &'a str) -> Result<Option<&'a str>, ErrorCode> {
    let path = path.trim_end_matches('/');
    if path == "/watch" {
        return Ok(param(query, "v"));
    }
    if path == "/playlist" {
        return Err(if param(query, "list").is_some() {
            ErrorCode::Playlist
        } else {
            ErrorCode::LinkNotSupported
        });
    }
    for shape in ["/shorts/", "/live/", "/embed/"] {
        if let Some(rest) = path.strip_prefix(shape) {
            return Ok((!rest.contains('/')).then_some(rest));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "abcDEF12_-z";

    #[test]
    fn accepted_shapes_give_the_id() {
        for link in [
            "https://www.youtube.com/watch?v=abcDEF12_-z",
            "http://youtube.com/watch?v=abcDEF12_-z",
            "www.youtube.com/watch?v=abcDEF12_-z",
            "m.youtube.com/watch?feature=share&v=abcDEF12_-z&t=42s",
            "https://www.youtube.com/watch?v=abcDEF12_-z&list=PL123&index=3",
            "HTTPS://WWW.YOUTUBE.COM/watch?v=abcDEF12_-z",
            "https://youtu.be/abcDEF12_-z",
            "youtu.be/abcDEF12_-z?t=42",
            "https://youtu.be/abcDEF12_-z?si=xyz#frag",
            "https://www.youtube.com/shorts/abcDEF12_-z",
            "https://www.youtube.com/live/abcDEF12_-z?feature=share",
            "https://www.youtube.com/embed/abcDEF12_-z",
            "  https://youtu.be/abcDEF12_-z  ",
        ] {
            assert_eq!(video_id(link), Ok(ID.to_string()), "{link}");
        }
        assert_eq!(
            watch_link(ID),
            "https://www.youtube.com/watch?v=abcDEF12_-z"
        );
    }

    #[test]
    fn a_playlist_without_a_video_is_its_own_refusal() {
        assert_eq!(
            video_id("https://www.youtube.com/playlist?list=PL123"),
            Err(ErrorCode::Playlist)
        );
    }

    #[test]
    fn everything_else_is_not_supported() {
        let long = format!("https://youtu.be/{ID}?x={}", "a".repeat(MAX_LINK));
        for link in [
            "",
            "hello there",
            "https://vimeo.com/123456789",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=abcDEF12_-zX",
            "https://www.youtube.com/watch?v=abcDEF12_-!",
            "https://www.youtube.com/watch",
            "https://www.youtube.com/channel/UC1234567890",
            "https://www.youtube.com/@someone",
            "https://www.youtube.com/playlist",
            "https://evil.example/watch?v=abcDEF12_-z",
            "https://youtube.com.evil.example/watch?v=abcDEF12_-z",
            "https://www.youtube.com@evil.example/watch?v=abcDEF12_-z",
            "ftp://youtu.be/abcDEF12_-z",
            "https://music.youtube.com/watch?v=abcDEF12_-z",
            "https://youtu.be/abcDEF12_-z/more",
            "https://www.youtube.com/shorts/abcDEF12_-z/x",
            "javascript:alert(1)",
            long.as_str(),
        ] {
            assert_eq!(video_id(link), Err(ErrorCode::LinkNotSupported), "{link}");
        }
    }
}
