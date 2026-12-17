//! Tests of `part.rs`: the index read over the network, the cuts, the
//! local cut, and (with ffmpeg) a whole part joined and checked.

use std::path::PathBuf;

use fake_ytdlp::youtube::FakeYouTube;

use super::*;
use crate::join::Joiner;
use crate::join::tests::{ffmpeg_exe, route_probe_accepts};
use crate::net::Mode;

fn folder(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("part-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn src(url: &str) -> Source<'_> {
    Source {
        url,
        headers: &[],
        total: None,
    }
}

fn fake(id: &str, format: &str) -> Vec<u8> {
    fake_ytdlp::media::file(id, format).unwrap_or_default()
}

/// The index straight from a fake file's bytes.
fn index_of(bytes: &[u8]) -> Index {
    let IndexAt::Found { at, size } = mp4::find_index(&bytes[..4096]) else {
        panic!("no index");
    };
    let frags = mp4::parse_sidx(&bytes[at as usize..(at + size) as usize], at).unwrap_or_default();
    Index {
        init: bytes[..at as usize].to_vec(),
        frags,
    }
}

#[test]
fn the_index_is_read_from_the_first_bytes_and_a_missing_one_is_none() {
    let yt = FakeYouTube::start().unwrap_or_else(|e| panic!("{e}"));
    let net = Client::new(Mode::Loopback);
    let link = |id: &str, f: &str| format!("{}/media/{id}/{f}?gen=0", yt.base());
    let url = link("FAKEok00002", "137");
    let got = read_index(&net, src(&url)).ok().flatten();
    assert_eq!(got, Some(index_of(&fake("FAKEok00002", "137"))));
    assert_eq!(got.map(|ix| ix.frags.len()), Some(240));
    let none = link("FAKEnoindx1", "136");
    assert_eq!(read_index(&net, src(&none)).ok(), Some(None));
    // One request: the index is inside the first 64 KB.
    assert_eq!(yt.hits("/media/FAKEok00002/137"), 1);
}

#[test]
fn a_cut_runs_from_the_fragment_at_or_before_its_start() {
    let ix = index_of(&fake("FAKEok00002", "137"));
    let c = cut_of(&ix.frags, 101_000, 160_000).unwrap_or_else(|| panic!("no cut"));
    assert_eq!((c.start_ms, c.end_ms), (100_000, 160_000));
    let first = ix.frags.iter().find(|f| f.start_ms == 100_000).copied();
    assert_eq!(first.map(|f| f.offset), Some(c.from));
    let last = ix.frags.iter().find(|f| f.start_ms == 155_000).copied();
    assert_eq!(last.map(|f| f.offset + f.bytes), Some(c.to));
    assert_eq!(cut_of(&[], 0, 1), None);
}

#[test]
fn a_local_cut_keeps_the_opening_bytes_and_the_window() {
    let d = folder("local");
    let whole = fake("FAKEnoindx1", "136");
    let (src, out) = (d.join("v.whole"), d.join("v.cut"));
    assert!(std::fs::write(&src, &whole).is_ok());
    let (init_len, frags) = mp4::scan_fragments(&src).ok().flatten().unwrap_or_default();
    let c = cut_of(&frags, 20_000, 30_000).unwrap_or_else(|| panic!("no cut"));
    assert!(cut_local(&src, init_len, c, &out).is_ok());
    let mut want = whole[..init_len as usize].to_vec();
    want.extend_from_slice(&whole[c.from as usize..c.to as usize]);
    assert_eq!(std::fs::read(&out).ok(), Some(want));
    // The cut file is itself a fragmented file with the same times.
    let (_, again) = mp4::scan_fragments(&out).ok().flatten().unwrap_or_default();
    assert_eq!(again.first().map(|f| f.start_ms), Some(20_000));
    let _ = std::fs::remove_dir_all(&d);
}

/// The streams' start times in a joined file, by ffprobe beside ffmpeg.
fn start_times(file: &std::path::Path) -> Vec<(String, f64)> {
    let probe = ffmpeg_exe().with_file_name("ffprobe");
    let ran = std::process::Command::new(probe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,start_time",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output();
    let text = ran
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (kind, t) = l.trim().split_once(',')?;
            Some((kind.to_string(), t.parse().ok()?))
        })
        .collect()
}

/// A minute from the middle of the 20-minute fake, cut as the job cuts it
/// and joined by ffmpeg: a normal file starting at 0 on a keyframe, the
/// sound within one frame of the picture, and Offcut's checker accepts it.
#[test]
#[ignore = "needs ffmpeg"]
fn a_part_joins_into_a_file_that_starts_at_zero_with_its_sound() {
    let d = folder("ffmpeg");
    let video = fake("FAKEok00002", "137");
    let audio = fake("FAKEok00002", "140");
    let (vi, ai) = (index_of(&video), index_of(&audio));
    let v = cut_of(&vi.frags, 101_000, 160_000).unwrap_or_else(|| panic!("no cut"));
    let a = cut_of(&ai.frags, v.start_ms, v.end_ms).unwrap_or_else(|| panic!("no cut"));
    // The sound's fragments are about 10 s long: it starts before the picture.
    assert!(a.start_ms < v.start_ms, "{a:?} {v:?}");
    let write = |path: &std::path::Path, ix: &Index, bytes: &[u8], c: Cut| {
        let mut out = ix.init.clone();
        out.extend_from_slice(&bytes[c.from as usize..c.to as usize]);
        assert!(std::fs::write(path, out).is_ok());
    };
    let (vp, ap, out) = (d.join("video.cut"), d.join("audio.cut"), d.join("0.mp4"));
    write(&vp, &vi, &video, v);
    write(&ap, &ai, &audio, a);
    let streams = Streams {
        video: &vp,
        audio: &ap,
        height: 1080,
        fps: 30.0,
        trim_ms: Some(v.start_ms - a.start_ms),
    };
    let ms = Joiner::Ffmpeg(ffmpeg_exe()).join(&streams, &out, &|| false);
    let ms = ms.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(ms.abs_diff(v.end_ms - v.start_ms) <= 100, "{ms}");
    let starts = start_times(&out);
    let at = |k: &str| starts.iter().find(|(kind, _)| kind == k).map(|(_, t)| *t);
    let (vt, at) = (at("video").unwrap_or(9.0), at("audio").unwrap_or(9.0));
    assert!(vt.abs() < 0.001, "{starts:?}");
    assert!((at - vt).abs() <= 0.024, "{starts:?}");
    route_probe_accepts(&out);
    assert!(!d.join("v0.mp4").exists() && !d.join("a0.m4a").exists());
    let _ = std::fs::remove_dir_all(&d);
}

/// Serves `body` on 127.0.0.1 with single byte ranges, one request a
/// connection, after refusing the first `refuse` requests with `403`;
/// counts the requests.
fn range_server(body: Vec<u8>, refuse: u32) -> (u16, std::sync::Arc<std::sync::atomic::AtomicU32>) {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU32, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let hits = std::sync::Arc::new(AtomicU32::new(0));
    let counted = std::sync::Arc::clone(&hits);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut head = Vec::new();
            let mut buf = [0u8; 4096];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
            }
            if counted.fetch_add(1, Ordering::SeqCst) < refuse {
                let _ = s.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            let text = String::from_utf8_lossy(&head).to_lowercase();
            let last = body.len() as u64 - 1;
            let (a, b) = text
                .lines()
                .find_map(|l| l.strip_prefix("range: bytes="))
                .and_then(|r| r.trim().split_once('-'))
                .map(|(a, b)| {
                    let a = a.parse().unwrap_or(0);
                    (a, b.parse().unwrap_or(last).min(last))
                })
                .unwrap_or((0, last));
            let part = &body[a as usize..=b as usize];
            let _ = write!(
                s,
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(part);
            let _ = s.flush();
        }
    });
    (port, hits)
}

#[test]
fn an_index_past_the_first_64_kb_is_found_by_a_second_read() {
    // YouTube's index sits inside the first 2 MB (H1 §4), not always in the
    // first 64 KB: a 200 KB `free` box before it pushes it past.
    let whole = fake("FAKEok00002", "137");
    let IndexAt::Found { at, .. } = mp4::find_index(&whole[..4096]) else {
        panic!("no index");
    };
    let pad = 200_000u32;
    let mut far = whole[..at as usize].to_vec();
    far.extend_from_slice(&pad.to_be_bytes());
    far.extend_from_slice(b"free");
    far.resize(far.len() + pad as usize - 8, 0);
    far.extend_from_slice(&whole[at as usize..]);
    let expected = index_of(&whole).frags.len();
    let (port, hits) = range_server(far, 0);
    let net = Client::new(Mode::Loopback);
    let url = format!("http://127.0.0.1:{port}/media");
    let got = read_index(&net, src(&url)).ok().flatten();
    assert_eq!(got.as_ref().map(|ix| ix.frags.len()), Some(expected));
    let first = got.and_then(|ix| ix.frags.first().copied());
    assert_eq!(
        first.map(|f| f.offset),
        index_of(&whole)
            .frags
            .first()
            .map(|f| f.offset + u64::from(pad))
    );
    // The first 64 KB, then the first 2 MB.
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn a_fresh_link_refused_at_first_is_read_again_after_a_pause() {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    let whole = fake("FAKEok00002", "137");
    let expected = index_of(&whole);
    let pauses = [Duration::from_millis(5), Duration::from_millis(10)];
    let net = Client::new(Mode::Loopback);
    // Refused once, then served: found after one pause.
    let (port, hits) = range_server(whole.clone(), 1);
    let url = format!("http://127.0.0.1:{port}/media");
    let got = read_index_patiently(&net, src(&url), &pauses)
        .ok()
        .flatten();
    assert_eq!(got, Some(expected));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    // Refused every time: three tries, then the refusal.
    let (port, hits) = range_server(whole, u32::MAX);
    let url = format!("http://127.0.0.1:{port}/media");
    let got = read_index_patiently(&net, src(&url), &pauses);
    assert!(matches!(got, Err(FetchError::Status(403))), "{got:?}");
    assert_eq!(hits.load(Ordering::SeqCst), 3);
}
