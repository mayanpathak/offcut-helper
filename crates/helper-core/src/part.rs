//! A part of a video (D-7, H9a), by H1's method (ii): each stream's index
//! (`sidx`, in its first bytes) names every fragment's time and place; the
//! helper fetches the stream's opening bytes plus only the fragments that
//! cover the part, in ranged pieces, at the chosen height. The sound is
//! cut to cover the picture's fragments. A stream without an index is
//! fetched whole (the video at 720p at most, chosen at the start) and cut
//! locally by a scan of its fragments. The join trims the sound to the
//! picture's first frame (`join.rs`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::ErrorCode;
use crate::engine::Engine;
use crate::fetch::{self, FetchError, Meter, Source, Window};
use crate::job::{Delivered, Job, Phase, Range, Refused};
use crate::join::{Streams, delivered};
use crate::mp4::{self, Fragment, IndexAt};
use crate::net::Client;
use crate::worker::{Links, SPEED_WINDOW, Tries, Trouble, join_step, share, stream};

/// The first read for an index; YouTube's sits in the first 2 MB (H1).
const HEAD_BYTES: u64 = 64 * 1024;
const HEAD_MAX: u64 = 2 * 1024 * 1024;

/// A stream's opening bytes (everything before its index) and fragments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub init: Vec<u8>,
    pub frags: Vec<Fragment>,
}

/// Reads a source's index; `None` if it has none (or none that can be read).
pub fn read_index(net: &Client, src: Source<'_>) -> Result<Option<Index>, FetchError> {
    let mut head = fetch::head(net, src, HEAD_BYTES)?;
    let mut found = mp4::find_index(&head);
    if found == IndexAt::NeedMore && head.len() as u64 == HEAD_BYTES {
        head = fetch::head(net, src, HEAD_MAX)?;
        found = mp4::find_index(&head);
    }
    let IndexAt::Found { at, size } = found else {
        return Ok(None);
    };
    let (start, end) = (at as usize, (at + size) as usize);
    let sidx = match head.get(start..end) {
        Some(s) => s.to_vec(),
        None => fetch::bytes_at(net, src, at, size)?,
    };
    let Some(frags) = mp4::parse_sidx(&sidx, at).filter(|f| !f.is_empty()) else {
        return Ok(None);
    };
    head.truncate(start);
    Ok(Some(Index { init: head, frags }))
}

/// Where a cut lies in a stream: its bytes `[from, to)` and its times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    pub from: u64,
    pub to: u64,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The fragments covering `[from_ms, to_ms)`, as one cut.
pub fn cut_of(frags: &[Fragment], from_ms: u64, to_ms: u64) -> Option<Cut> {
    let w = mp4::covering(frags, from_ms, to_ms);
    let (first, last) = (w.first()?, w.last()?);
    Some(Cut {
        from: first.offset,
        to: last.offset + last.bytes,
        start_ms: first.start_ms,
        end_ms: last.start_ms + last.length_ms,
    })
}

/// Copies a whole local file's opening bytes and one cut into `out`.
pub fn cut_local(whole: &Path, init_len: u64, cut: Cut, out: &Path) -> std::io::Result<()> {
    let mut src = File::open(whole)?;
    let mut dst = File::create(out)?;
    std::io::copy(&mut (&mut src).take(init_len), &mut dst)?;
    src.seek(SeekFrom::Start(cut.from))?;
    let copied = std::io::copy(&mut src.take(cut.to - cut.from), &mut dst)?;
    if copied != cut.to - cut.from {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    dst.flush()
}

/// Writes a part file's opening bytes, unless an earlier try did.
fn begin_file(path: &Path, init: &[u8]) -> std::io::Result<()> {
    let len = std::fs::metadata(path).map_or(0, |m| m.len());
    if len >= init.len() as u64 {
        return Ok(());
    }
    std::fs::write(path, init)
}

fn disk(e: &std::io::Error) -> Refused {
    if fetch::is_disk_full(e) {
        ErrorCode::DiskFull.into()
    } else {
        ErrorCode::Internal.into()
    }
}

fn source(l: &Links, video: bool) -> Source<'_> {
    if video { l.video() } else { l.audio() }
}

/// The job's shared parts while it fetches one stream.
struct Fetching<'a, 'b> {
    engine: &'a Engine,
    job: &'a Job,
    tries: &'a mut Tries<'b>,
    links: &'a mut Links,
    meter: &'a mut Meter,
}

impl Fetching<'_, '_> {
    /// One stream of the part into `cut_path`: its cut, and the bytes
    /// fetched. `(before, after)` as for `worker::stream`.
    fn one(
        &mut self,
        video: bool,
        (from_ms, to_ms): (u64, u64),
        cut_path: &Path,
        (before, after): (u64, u64),
    ) -> Result<(Cut, u64), Refused> {
        let (engine, job) = (self.engine, self.job);
        let index = self.tries.run(self.links, |l| {
            read_index(&engine.net, source(l, video)).map_err(Trouble::from)
        })?;
        let meter = &mut *self.meter;
        if let Some(ix) = index {
            let cut = cut_of(&ix.frags, from_ms, to_ms).ok_or(ErrorCode::Unavailable)?;
            begin_file(cut_path, &ix.init).map_err(|e| disk(&e))?;
            let w = Window {
                base: ix.init.len() as u64,
                from: cut.from,
                to: Some(cut.to),
            };
            let got = self.tries.run(self.links, |l| {
                stream(
                    engine,
                    job,
                    meter,
                    (source(l, video), w),
                    cut_path,
                    (before, after),
                )
            })?;
            return Ok((cut, got));
        }
        let whole_path = cut_path.with_extension("whole");
        let got = self.tries.run(self.links, |l| {
            let src = source(l, video);
            let w = Window {
                base: 0,
                from: 0,
                to: src.total,
            };
            stream(engine, job, meter, (src, w), &whole_path, (before, after))
        })?;
        // Not fragmented: nothing to cut by (contract §3, `not_supported`).
        let (init_len, frags) = mp4::scan_fragments(&whole_path)
            .map_err(|e| disk(&e))?
            .ok_or(ErrorCode::NotSupported)?;
        let cut = cut_of(&frags, from_ms, to_ms).ok_or(ErrorCode::NotSupported)?;
        cut_local(&whole_path, init_len, cut, cut_path).map_err(|e| disk(&e))?;
        let _ = std::fs::remove_file(&whole_path);
        Ok((cut, got))
    }
}

/// The part `r`: the picture's fragments, the sound's around them, the join.
pub(crate) fn part(
    engine: &Engine,
    job: &Job,
    tries: &mut Tries<'_>,
    links: &mut Links,
    r: Range,
) -> Result<Vec<Delivered>, Refused> {
    let video_path = job.dir.join("video.cut");
    let audio_path = job.dir.join("audio.cut");
    let mut meter = Meter::new(SPEED_WINDOW);
    let audio_hint = share(
        job.audio.bytes.unwrap_or(0),
        r.end_ms - r.start_ms,
        job.duration_ms,
    );
    let mut f = Fetching {
        engine,
        job,
        tries,
        links,
        meter: &mut meter,
    };
    let (v, video_bytes) = f.one(true, (r.start_ms, r.end_ms), &video_path, (0, audio_hint))?;
    job.update(|p| p.phase = Some(Phase::Audio));
    let (a, _) = f.one(false, (v.start_ms, v.end_ms), &audio_path, (video_bytes, 0))?;
    let out = job.dir.join("0.mp4");
    let streams = Streams {
        video: &video_path,
        audio: &audio_path,
        height: job.video.height,
        fps: job.video.fps,
        trim_ms: Some(v.start_ms.saturating_sub(a.start_ms)),
    };
    let ms = join_step(engine, job, f.tries, f.links, &streams, &out)?;
    let _ = std::fs::remove_file(&video_path);
    let _ = std::fs::remove_file(&audio_path);
    Ok(vec![delivered(0, &out, ms, v.start_ms)?])
}

#[cfg(test)]
#[path = "part_tests.rs"]
mod tests;
