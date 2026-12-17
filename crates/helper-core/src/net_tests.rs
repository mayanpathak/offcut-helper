//! Tests of `net.rs` against a scripted server on 127.0.0.1 (no Internet).

use std::io::{Read, Write};
use std::net::TcpListener;

use super::*;

/// Serves one scripted answer per connection; the answer is chosen by the
/// request's path and may echo the request's head.
fn server(answer: fn(&str) -> Vec<u8>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = vec![0u8; 8192];
            let mut head = Vec::new();
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
            }
            let text = String::from_utf8_lossy(&head).to_string();
            let _ = s.write_all(&answer(&text));
            let _ = s.flush();
        }
    });
    port
}

fn reply(status: &str, extra: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn scripted(head: &str) -> Vec<u8> {
    let path = head.split(' ').nth(1).unwrap_or("");
    match path {
        "/hello" => reply("200 OK", "", "hello"),
        "/echo" => {
            let range = head
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                .unwrap_or("none");
            let agent = head
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("user-agent:"))
                .unwrap_or("none");
            reply(
                "206 Partial Content",
                "Content-Range: bytes 10-19/5000\r\n",
                &format!("{range}|{agent}"),
            )
        }
        "/moved" => reply("302 Found", "Location: /hello\r\n", ""),
        "/away" => reply("302 Found", "Location: https://evil.example/x\r\n", ""),
        "/loop" => reply("302 Found", "Location: /loop\r\n", ""),
        "/broken" => {
            let mut r =
                b"HTTP/1.1 200 OK\r\nContent-Length: 100000\r\nConnection: close\r\n\r\n".to_vec();
            r.extend_from_slice(&[7u8; 5000]);
            r
        }
        "/big" => reply("200 OK", "", &"x".repeat(5000)),
        _ => reply("404 Not Found", "", "no"),
    }
}

fn client() -> Client {
    Client::new(Mode::Loopback)
}

#[test]
fn a_plain_get_reads_status_type_length_and_body() {
    let port = server(scripted);
    let (status, kind, body) = client()
        .get_bytes(&format!("http://127.0.0.1:{port}/hello"), &[], 1000)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (status, kind.as_deref(), body.as_slice()),
        (200, Some("text/plain"), &b"hello"[..])
    );
    let r = client()
        .get(&format!("http://127.0.0.1:{port}/hello"), None, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((r.content_length, r.range_total), (Some(5), None));
}

#[test]
fn the_range_and_extra_headers_are_sent() {
    let port = server(scripted);
    let url = format!("http://127.0.0.1:{port}/echo");
    let agent = vec![("User-Agent".to_string(), "Mozilla/5.0 test".to_string())];
    let mut r = client()
        .get(&url, Some((10, Some(19))), &agent)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut text = String::new();
    let _ = r.read_to_string(&mut text);
    assert_eq!(r.status, 206);
    assert_eq!(text, "Range: bytes=10-19|User-Agent: Mozilla/5.0 test");
    assert_eq!(r.range_total, Some(5000));
    let mut open = client()
        .get(&url, Some((7, None)), &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let mut text = String::new();
    let _ = open.read_to_string(&mut text);
    assert!(text.starts_with("Range: bytes=7-|"), "{text}");
}

#[test]
fn redirects_are_followed_only_to_allowed_hosts_and_not_for_ever() {
    let port = server(scripted);
    let c = client();
    let ok = c.get_bytes(&format!("http://127.0.0.1:{port}/moved"), &[], 100);
    assert_eq!(ok.map(|(s, _, b)| (s, b)), Ok((200, b"hello".to_vec())));
    let away = c.get(&format!("http://127.0.0.1:{port}/away"), None, &[]);
    assert_eq!(away.err(), Some(NetError::NotAllowed));
    let forever = c.get(&format!("http://127.0.0.1:{port}/loop"), None, &[]);
    assert_eq!(forever.err(), Some(NetError::NotAllowed));
}

#[test]
fn a_broken_body_is_an_error_not_a_quiet_end() {
    let port = server(scripted);
    let mut r = client()
        .get(&format!("http://127.0.0.1:{port}/broken"), None, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r.content_length, Some(100_000));
    let mut got = Vec::new();
    let result = r.read_to_end(&mut got);
    // Either WinHTTP reports the break, or the body is visibly short: the
    // fetcher checks the length too, so both are caught.
    assert!(result.is_err() || got.len() < 100_000, "{result:?}");
}

#[test]
fn nothing_listening_is_offline_and_limits_hold() {
    let closed = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(1);
    let r = client().get(&format!("http://127.0.0.1:{closed}/x"), None, &[]);
    assert_eq!(r.err(), Some(NetError::Offline));
    let port = server(scripted);
    let big = client().get_bytes(&format!("http://127.0.0.1:{port}/big"), &[], 100);
    assert_eq!(big.err(), Some(NetError::NotAllowed));
}

#[test]
fn each_mode_fetches_only_its_own_hosts() {
    let loopback = client();
    let internet = Client::new(Mode::Internet);
    for url in [
        "https://www.youtube.com/api/timedtext?x=1",
        "https://rr3---sn-abc.googlevideo.com/videoplayback?expire=1",
        "https://i.ytimg.com/sb/x/M0.webp",
        "https://yt3.ggpht.com/a.jpg",
    ] {
        assert!(internet.target(url).is_ok(), "{url}");
        assert_eq!(
            loopback.target(url).err(),
            Some(NetError::NotAllowed),
            "{url}"
        );
    }
    for url in [
        "http://www.youtube.com/x",
        "https://evil.example/x",
        "https://youtube.com.evil.example/x",
        "https://notyoutube.com/x",
        "https://user@www.youtube.com/x",
        "https://www.youtube.com:0/x",
        "ftp://www.youtube.com/x",
        "https://127.0.0.1/x",
    ] {
        assert_eq!(
            internet.target(url).err(),
            Some(NetError::NotAllowed),
            "{url}"
        );
    }
    assert!(loopback.target("http://127.0.0.1:5000/media/x").is_ok());
    assert!(loopback.target("http://localhost:5000/media/x").is_err());

    // The updater's client: the update hosts only, never YouTube; and the
    // YouTube client never the update hosts.
    let updates = Client::new(Mode::Updates);
    for url in [
        "https://pub-f3fc62bf02b24aa59053b79f34d13f56.r2.dev/helper/v1/manifest.json",
        "https://github.com/yt-dlp/yt-dlp/releases/latest",
        "https://release-assets.githubusercontent.com/github-production-release-asset/1?x=1",
        "https://objects.githubusercontent.com/x",
    ] {
        assert!(updates.target(url).is_ok(), "{url}");
        assert_eq!(
            internet.target(url).err(),
            Some(NetError::NotAllowed),
            "{url}"
        );
        assert_eq!(
            loopback.target(url).err(),
            Some(NetError::NotAllowed),
            "{url}"
        );
    }
    for url in [
        "http://github.com/yt-dlp/yt-dlp/releases/latest",
        "https://gist.github.com/x",
        "https://raw.githubusercontent.com/x",
        "https://github.com.evil.example/x",
        "https://pub-00000000000000000000000000000000.r2.dev/helper/v1/manifest.json",
        "https://www.youtube.com/watch?v=x",
        "https://127.0.0.1/x",
    ] {
        assert_eq!(
            updates.target(url).err(),
            Some(NetError::NotAllowed),
            "{url}"
        );
    }
}

#[test]
fn a_redirect_can_be_read_without_being_followed() {
    let port = server(scripted);
    let c = client();
    let to = c.redirect_of(&format!("http://127.0.0.1:{port}/moved"));
    assert_eq!(to, Ok(Some(format!("http://127.0.0.1:{port}/hello"))));
    let none = c.redirect_of(&format!("http://127.0.0.1:{port}/hello"));
    assert_eq!(none, Ok(None));
}

#[test]
fn only_plain_harmless_headers_go_out() {
    assert!(sendable("User-Agent", "Mozilla/5.0"));
    assert!(sendable("Sec-Fetch-Mode", "navigate"));
    for (k, v) in [
        ("Cookie", "a=b"),
        ("cookie", "a=b"),
        ("Authorization", "Bearer x"),
        ("Host", "evil"),
        ("Range", "bytes=0-"),
        ("X-A", "one\r\nX-B: two"),
        ("Bad Name", "x"),
        ("", "x"),
    ] {
        assert!(!sendable(k, v), "{k}");
    }
}

#[test]
fn a_content_range_gives_its_total() {
    assert_eq!(range_total("bytes 0-9/1183500286"), Some(1_183_500_286));
    assert_eq!(range_total("bytes */200"), Some(200));
    assert_eq!(range_total("bytes 0-9/*"), None);
    assert_eq!(range_total("items 0-9/10"), None);
}

#[test]
fn links_parse_into_their_parts() {
    assert_eq!(
        parse_url("https://I.YTIMG.com/sb/x/M0.webp?sqp=1#f"),
        Some(Target {
            secure: true,
            host: "i.ytimg.com".into(),
            port: 443,
            path: "/sb/x/M0.webp?sqp=1".into(),
        })
    );
    assert_eq!(
        parse_url("http://127.0.0.1:81?x").map(|t| (t.port, t.path)),
        Some((81, "/?x".into()))
    );
    assert_eq!(parse_url("https://www.youtube.com/a b"), None);
    let from = parse_url("https://a.googlevideo.com/x").unwrap_or_else(|| panic!("parse"));
    assert_eq!(resolve(&from, "/y?z"), "https://a.googlevideo.com:443/y?z");
    assert_eq!(
        resolve(&from, "//b.googlevideo.com/y"),
        "https://b.googlevideo.com/y"
    );
}
