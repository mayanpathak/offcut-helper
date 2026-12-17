//! Just enough of MP4 for YouTube's files (H1 §4): the top-level boxes, the
//! index (`sidx`), and the fragments' times when a file has no index; and
//! the length of a joined file, from its `moov`.

/// A top-level box: its type, where it starts, its whole size and its
/// header's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxAt {
    pub kind: [u8; 4],
    pub at: u64,
    pub size: u64,
    pub head: u64,
}

/// The boxes that lie wholly or partly inside `buf` (which starts at file
/// offset `base`). The last one may run past the buffer's end.
pub fn top_boxes(buf: &[u8], base: u64) -> Vec<BoxAt> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= buf.len() {
        let size32 = be32(buf, at);
        let kind = [buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]];
        let (size, head) = match size32 {
            1 if at + 16 <= buf.len() => (be64(buf, at + 8), 16),
            1 => break,
            0 => break,
            s => (u64::from(s), 8),
        };
        if size < head {
            break;
        }
        out.push(BoxAt {
            kind,
            at: base + at as u64,
            size,
            head,
        });
        let Some(next) = at.checked_add(usize::try_from(size).unwrap_or(usize::MAX)) else {
            break;
        };
        at = next;
    }
    out
}

/// What the start of a media file says about its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexAt {
    /// `sidx` at this offset with this size; the init part is everything before it.
    Found { at: u64, size: u64 },
    /// The fragments (or the data) begin before any index: there is none.
    None,
    /// The buffer ends before either was seen: read more.
    NeedMore,
}

/// Where the index is, from the file's first bytes.
pub fn find_index(head: &[u8]) -> IndexAt {
    for b in top_boxes(head, 0) {
        match &b.kind {
            b"sidx" => {
                return IndexAt::Found {
                    at: b.at,
                    size: b.size,
                };
            }
            b"moof" | b"mdat" => return IndexAt::None,
            _ => {}
        }
    }
    IndexAt::NeedMore
}

/// One fragment, as the index (or a scan of the file) names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fragment {
    /// Start and length in milliseconds (rounded down / to the nearest).
    pub start_ms: u64,
    pub length_ms: u64,
    /// Where its bytes are in the file, and how many.
    pub offset: u64,
    pub bytes: u64,
}

/// The fragments the `sidx` box names. `sidx` is the box's whole bytes and
/// `at` its file offset.
pub fn parse_sidx(sidx: &[u8], at: u64) -> Option<Vec<Fragment>> {
    let size = u64::from(be32(sidx, 0));
    if sidx.get(4..8)? != b"sidx" || (sidx.len() as u64) < size {
        return None;
    }
    let body = sidx.get(8..)?;
    let version = *body.first()?;
    let timescale = u64::from(be32(body, 8));
    if timescale == 0 {
        return None;
    }
    let (earliest, first_offset, mut p) = if version == 0 {
        (u64::from(be32(body, 12)), u64::from(be32(body, 16)), 20)
    } else {
        (be64(body, 12), be64(body, 20), 28)
    };
    let count = usize::from(u16::from_be_bytes([*body.get(p + 2)?, *body.get(p + 3)?]));
    p += 4;
    let mut offset = at + size + first_offset;
    let mut when = earliest;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let reference = be32(body, p);
        let duration = u64::from(be32(body, p + 4));
        if body.len() < p + 12 || reference & 0x8000_0000 != 0 {
            // A reference to another index: not YouTube's layout.
            return None;
        }
        let bytes = u64::from(reference & 0x7FFF_FFFF);
        out.push(Fragment {
            start_ms: when * 1000 / timescale,
            length_ms: (duration * 1000 + timescale / 2) / timescale,
            offset,
            bytes,
        });
        offset += bytes;
        when += duration;
        p += 12;
    }
    Some(out)
}

/// The fragments that cover `[from_ms, to_ms)`: the first one starting at
/// or before `from_ms`, to the last one starting before `to_ms`.
pub fn covering(frags: &[Fragment], from_ms: u64, to_ms: u64) -> &[Fragment] {
    let first = frags
        .iter()
        .rposition(|f| f.start_ms <= from_ms)
        .unwrap_or(0);
    let last = frags
        .iter()
        .rposition(|f| f.start_ms < to_ms)
        .unwrap_or(first)
        .max(first);
    frags.get(first..=last).unwrap_or(&[])
}

/// A box's children by their types, `path` deep (`moov/trak/mdia/mdhd`):
/// the first match's body (after its header).
fn child<'a>(buf: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let (first, rest) = path.split_first()?;
    let b = top_boxes(buf, 0).into_iter().find(|b| &b.kind == *first)?;
    let start = usize::try_from(b.at + b.head).ok()?;
    let end = usize::try_from(b.at + b.size).ok()?;
    let body = buf.get(start..end)?;
    if rest.is_empty() {
        Some(body)
    } else {
        child(body, rest)
    }
}

/// The media timescale in a fragmented file's `moov` (its first track).
fn track_timescale(moov_body: &[u8]) -> Option<u64> {
    let mdhd = child(moov_body, &[b"trak", b"mdia", b"mdhd"])?;
    let at = if *mdhd.first()? == 1 { 20 } else { 12 };
    (mdhd.len() >= at + 4).then(|| u64::from(be32(mdhd, at)))
}

/// A fragment's start in its track's ticks (`moof/traf/tfdt`).
fn fragment_start(moof_body: &[u8]) -> Option<u64> {
    let tfdt = child(moof_body, &[b"traf", b"tfdt"])?;
    match tfdt.first()? {
        1 if tfdt.len() >= 12 => Some(be64(tfdt, 4)),
        0 if tfdt.len() >= 8 => Some(u64::from(be32(tfdt, 4))),
        _ => None,
    }
}

/// A fragmented file read without an index (D-7's fallback): the length
/// of its opening bytes (everything before the first `moof`) and its
/// fragments (`moof` and the `mdat` after it). `None` if the file is not
/// fragmented. The last fragment's length is taken as the one before it.
pub fn scan_fragments(path: &std::path::Path) -> std::io::Result<Option<(u64, Vec<Fragment>)>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut at = 0u64;
    let mut init_len = None;
    let mut scale = None;
    let mut starts: Vec<(u64, u64)> = Vec::new();
    while at + 8 <= len {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at))?;
        let n = f.read(&mut head)?;
        let Some(b) = top_boxes(&head[..n], at).into_iter().next() else {
            break;
        };
        if at + b.size > len {
            break;
        }
        let small = b.size <= MOOV_LIMIT;
        if (&b.kind == b"moov" || &b.kind == b"moof") && small {
            let mut whole = vec![0u8; usize::try_from(b.size).unwrap_or(0)];
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut whole)?;
            let body = &whole[b.head as usize..];
            if &b.kind == b"moov" {
                scale = track_timescale(body);
            } else {
                init_len.get_or_insert(at);
                if let Some(t) = fragment_start(body) {
                    starts.push((at, t));
                }
            }
        }
        at += b.size;
    }
    let (Some(init_len), Some(scale)) = (init_len, scale.filter(|s| *s > 0)) else {
        return Ok(None);
    };
    let mut frags: Vec<Fragment> = Vec::with_capacity(starts.len());
    for (i, (offset, ticks)) in starts.iter().enumerate() {
        let next_offset = starts.get(i + 1).map_or(at, |n| n.0);
        let length_ms = match starts.get(i + 1) {
            Some((_, next)) => next.saturating_sub(*ticks) * 1000 / scale,
            None => frags.last().map_or(0, |f| f.length_ms),
        };
        frags.push(Fragment {
            start_ms: ticks * 1000 / scale,
            length_ms,
            offset: *offset,
            bytes: next_offset - offset,
        });
    }
    Ok(Some((init_len, frags)))
}

/// The largest `moov` read (a 3-hour file's is a few MB).
const MOOV_LIMIT: u64 = 64 * 1024 * 1024;

/// The length of a normal MP4 file in milliseconds, from `moov/mvhd`,
/// walking the top-level boxes with seeks (the data is never read).
/// `None` if the file has no readable `moov`.
pub fn movie_duration_ms(path: &std::path::Path) -> std::io::Result<Option<u64>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut at = 0u64;
    while at + 8 <= len {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at))?;
        let n = f.read(&mut head)?;
        let Some(b) = top_boxes(&head[..n], at).into_iter().next() else {
            return Ok(None);
        };
        if &b.kind == b"moov" {
            if b.size > MOOV_LIMIT || at + b.size > len {
                return Ok(None);
            }
            let mut moov = vec![0u8; usize::try_from(b.size).unwrap_or(0)];
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut moov)?;
            return Ok(mvhd_ms(&moov[b.head as usize..]));
        }
        at += b.size;
    }
    Ok(None)
}

/// The duration in `mvhd` (a child of `moov`), in milliseconds.
fn mvhd_ms(children: &[u8]) -> Option<u64> {
    let b = top_boxes(children, 0)
        .into_iter()
        .find(|b| &b.kind == b"mvhd")?;
    let start = usize::try_from(b.at + b.head).ok()?;
    let body = children.get(start..usize::try_from(b.at + b.size).ok()?)?;
    let (scale, duration) = match body.first()? {
        0 if body.len() >= 20 => (be32(body, 12), u64::from(be32(body, 16))),
        1 if body.len() >= 32 => (be32(body, 20), be64(body, 24)),
        _ => return None,
    };
    (scale > 0).then(|| duration * 1000 / u64::from(scale))
}

pub fn be32(buf: &[u8], at: usize) -> u32 {
    buf.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .unwrap_or(0)
}

pub fn be64(buf: &[u8], at: usize) -> u64 {
    buf.get(at..at + 8)
        .map(|b| u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(id: &str, format: &str) -> Vec<u8> {
        fake_ytdlp::media::file(id, format).unwrap_or_default()
    }

    #[test]
    fn the_index_of_a_fake_file_names_every_fragment() {
        let f = fake("FAKEok00001", "137");
        let IndexAt::Found { at, size } = find_index(&f[..4096]) else {
            panic!("no index");
        };
        let frags = parse_sidx(&f[at as usize..(at + size) as usize], at).unwrap_or_default();
        assert_eq!(frags.len(), 12);
        assert_eq!((frags[0].start_ms, frags[0].length_ms), (0, 5000));
        assert_eq!(frags[11].start_ms, 55_000);
        let end = frags[11].offset + frags[11].bytes;
        assert_eq!(end, f.len() as u64);
        // Each fragment begins with its `moof`.
        for fr in &frags {
            assert_eq!(&f[fr.offset as usize + 4..fr.offset as usize + 8], b"moof");
        }
    }

    #[test]
    fn a_file_without_an_index_says_so_and_short_heads_ask_for_more() {
        let f = fake("FAKEnoindx1", "136");
        assert_eq!(find_index(&f[..4096]), IndexAt::None);
        assert_eq!(find_index(&f[..100]), IndexAt::NeedMore);
        assert_eq!(find_index(&[]), IndexAt::NeedMore);
    }

    #[test]
    fn covering_takes_the_fragment_edges_around_a_range() {
        let frags: Vec<Fragment> = (0..10)
            .map(|i| Fragment {
                start_ms: i * 5000,
                length_ms: 5000,
                offset: i * 100,
                bytes: 100,
            })
            .collect();
        let c = covering(&frags, 12_000, 21_000);
        assert_eq!((c[0].start_ms, c[c.len() - 1].start_ms), (10_000, 20_000));
        let edge = covering(&frags, 10_000, 15_000);
        assert_eq!(edge.len(), 1);
        let all = covering(&frags, 0, 50_000);
        assert_eq!(all.len(), 10);
    }

    #[test]
    fn a_joined_file_tells_its_length_and_a_fragmented_one_none() {
        let dir = std::env::temp_dir();
        let joined = dir.join(format!("mp4-joined-{}.mp4", std::process::id()));
        let frag = dir.join(format!("mp4-frag-{}.mp4", std::process::id()));
        let stand_in = fake_ytdlp::media::joined_stand_in(720, 30);
        assert!(std::fs::write(&joined, stand_in).is_ok());
        assert!(std::fs::write(&frag, fake("FAKEnoindx1", "136")).is_ok());
        let ms = movie_duration_ms(&joined).ok().flatten().unwrap_or(0);
        assert!((9_900..=10_100).contains(&ms), "{ms}");
        // The fragmented file's `moov` holds no length (its `mvhd` says 0 or
        // nothing): the join never hands such a file on.
        assert!(movie_duration_ms(&frag).ok().flatten().unwrap_or(0) < 1000);
        assert!(movie_duration_ms(&dir.join("no-such-file.mp4")).is_err());
        let _ = std::fs::remove_file(&joined);
        let _ = std::fs::remove_file(&frag);
    }

    #[test]
    fn a_scan_finds_the_same_fragments_as_the_index() {
        let with = fake("FAKEok00001", "136");
        let IndexAt::Found { at, size } = find_index(&with[..4096]) else {
            panic!("no index");
        };
        let indexed = parse_sidx(&with[at as usize..(at + size) as usize], at).unwrap_or_default();
        let without = fake("FAKEnoindx1", "136");
        let path = std::env::temp_dir().join(format!("mp4-scan-{}.mp4", std::process::id()));
        assert!(std::fs::write(&path, &without).is_ok());
        let (init, scanned) = scan_fragments(&path).ok().flatten().unwrap_or_default();
        // The same fragments at the same times, shifted by the missing index.
        assert_eq!(init, at);
        assert_eq!(scanned.len(), indexed.len());
        for (s, i) in scanned.iter().zip(&indexed) {
            assert_eq!(
                (s.start_ms, s.length_ms, s.bytes),
                (i.start_ms, i.length_ms, i.bytes)
            );
            assert_eq!(s.offset + size, i.offset);
        }
        let end = scanned.last().map_or(0, |f| f.offset + f.bytes);
        assert_eq!(end, without.len() as u64);
        // A joined (normal) file is not fragmented: nothing to cut by.
        assert!(std::fs::write(&path, fake_ytdlp::media::joined_stand_in(720, 30)).is_ok());
        assert_eq!(scan_fragments(&path).ok(), Some(None));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn broken_boxes_stop_the_walk() {
        assert!(top_boxes(&[0, 0, 0, 4, b'f', b'r', b'e', b'e'], 0).is_empty());
        assert!(parse_sidx(b"\0\0\0\x08moov", 0).is_none());
    }
}
