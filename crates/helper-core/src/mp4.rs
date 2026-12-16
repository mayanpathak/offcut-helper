//! Just enough of MP4 for YouTube's files (H1 §4): the top-level boxes, the
//! index (`sidx`), and the fragments' times when a file has no index.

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
    fn broken_boxes_stop_the_walk() {
        assert!(top_boxes(&[0, 0, 0, 4, b'f', b'r', b'e', b'e'], 0).is_empty());
        assert!(parse_sidx(b"\0\0\0\x08moov", 0).is_none());
    }
}
