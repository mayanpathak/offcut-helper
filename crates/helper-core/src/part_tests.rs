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
