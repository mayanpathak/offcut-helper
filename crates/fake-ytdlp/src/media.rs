//! The fake YouTube's media files (contract §10), in YouTube's own layout:
//! the init part (`ftyp` + `moov`), the index (`sidx`), then fragments
//! (`moof` + `mdat`). Each file is made from a small checked-in template
//! (`samples/*.tpl`, from `tools/make-samples.sh`) whose one fragment is
//! repeated, with its decode time (`tfdt`) and number (`mfhd`) patched.

use crate::script::{Kind, kind_of};

const V1080P30: &[u8] = include_bytes!("../samples/v1080p30.tpl");
const V720P30: &[u8] = include_bytes!("../samples/v720p30.tpl");
const V1080P60: &[u8] = include_bytes!("../samples/v1080p60.tpl");
const V720P60: &[u8] = include_bytes!("../samples/v720p60.tpl");
const AUDIO: &[u8] = include_bytes!("../samples/a.tpl");

/// What `--fake` hands back as a joined file: 10 s of the same picture and
/// sound, since the fake helper runs without ffmpeg (contract §11).
pub fn joined_stand_in(height: u32, fps: u32) -> &'static [u8] {
    match (height >= 1080, fps > 30) {
        (true, false) => include_bytes!("../samples/joined1080p30.standin"),
        (false, false) => include_bytes!("../samples/joined720p30.standin"),
        (true, true) => include_bytes!("../samples/joined1080p60.standin"),
        (false, true) => include_bytes!("../samples/joined720p60.standin"),
    }
}

/// The length of a stand-in, in milliseconds.
pub const JOINED_STAND_IN_MS: u64 = 10_000;

pub const THUMBNAIL: &[u8] = include_bytes!("../samples/thumb.jpg");
pub const STILL_SHEET: &[u8] = include_bytes!("../samples/sheet.webp");

/// A template split into its parts, with what is needed to repeat it.
#[derive(Debug, Clone, Copy)]
struct Template {
    init: &'static [u8],
    fragment: &'static [u8],
    timescale: u32,
    /// The fragment's length in `timescale` units.
    ticks: u64,
    /// Where the fragment's `tfdt` time (64 bits) and `mfhd` number (32 bits) sit.
    tfdt_at: usize,
    mfhd_at: usize,
}

/// The template for a format ID, or `None` for a format the fake never serves.
fn template_for(format_id: &str) -> Option<&'static [u8]> {
    match format_id {
        "137" => Some(V1080P30),
        "136" => Some(V720P30),
        "299" => Some(V1080P60),
        "298" => Some(V720P60),
        f if f == "140" || f.starts_with("140-") => Some(AUDIO),
        _ => None,
    }
}

/// The length of the scripted video, in seconds; `None` for live.
pub fn duration_s(kind: Kind) -> Option<u64> {
    match kind {
        Kind::Short | Kind::Bare | Kind::AgeByField | Kind::NoH264 => Some(60),
        Kind::Long => Some(1200),
        Kind::CreatorDubbed60 => Some(90),
        Kind::TenMinutes => Some(600),
        Kind::LiveNow => None,
    }
}

/// The whole media file for `id` and `format_id`, or `None` if the fake does
/// not serve it. `FAKEnoindx1` has no index.
pub fn file(id: &str, format_id: &str) -> Option<Vec<u8>> {
    let kind = kind_of(id)?;
    let secs = duration_s(kind)?;
    let t = parse(template_for(format_id)?)?;
    let total_ticks = secs * u64::from(t.timescale);
    let count = total_ticks.div_ceil(t.ticks).max(1);
    let with_index = id != "FAKEnoindx1";
    let mut out = Vec::with_capacity(t.init.len() + 64 + t.fragment.len() * count as usize);
    out.extend_from_slice(t.init);
    if with_index {
        out.extend_from_slice(&sidx(&t, count));
    }
    for i in 0..count {
        let start = out.len();
        out.extend_from_slice(t.fragment);
        let base = i * t.ticks;
        out[start + t.tfdt_at..start + t.tfdt_at + 8].copy_from_slice(&base.to_be_bytes());
        let seq = u32::try_from(i + 1).unwrap_or(u32::MAX);
        out[start + t.mfhd_at..start + t.mfhd_at + 4].copy_from_slice(&seq.to_be_bytes());
    }
    Some(out)
}

/// The file's size in bytes, without making it.
pub fn length(id: &str, format_id: &str) -> Option<u64> {
    let kind = kind_of(id)?;
    let secs = duration_s(kind)?;
    let t = parse(template_for(format_id)?)?;
    let count = (secs * u64::from(t.timescale)).div_ceil(t.ticks).max(1);
    let index = if id == "FAKEnoindx1" {
        0
    } else {
        sidx_len(count)
    };
    Some(t.init.len() as u64 + index + t.fragment.len() as u64 * count)
}

fn sidx_len(count: u64) -> u64 {
    32 + 12 * count
}

/// A version-0 `sidx` box naming every fragment (each starts with a keyframe).
fn sidx(t: &Template, count: u64) -> Vec<u8> {
    let size = u32::try_from(sidx_len(count)).unwrap_or(u32::MAX);
    let mut b = Vec::with_capacity(size as usize);
    b.extend_from_slice(&size.to_be_bytes());
    b.extend_from_slice(b"sidx");
    b.extend_from_slice(&[0, 0, 0, 0]); // version 0, flags 0
    b.extend_from_slice(&1u32.to_be_bytes()); // reference_ID
    b.extend_from_slice(&t.timescale.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes()); // earliest_presentation_time
    b.extend_from_slice(&0u32.to_be_bytes()); // first_offset
    b.extend_from_slice(&0u16.to_be_bytes()); // reserved
    b.extend_from_slice(&u16::try_from(count).unwrap_or(u16::MAX).to_be_bytes());
    let frag = u32::try_from(t.fragment.len()).unwrap_or(u32::MAX);
    let ticks = u32::try_from(t.ticks).unwrap_or(u32::MAX);
    for _ in 0..count {
        b.extend_from_slice(&(frag & 0x7FFF_FFFF).to_be_bytes());
        b.extend_from_slice(&ticks.to_be_bytes());
        b.extend_from_slice(&0x9000_0000u32.to_be_bytes()); // starts with SAP, type 1
    }
    b
}

/// Top-level boxes: (type, offset, size, header size).
fn boxes(buf: &[u8], from: usize, to: usize) -> Vec<([u8; 4], usize, usize, usize)> {
    let mut out = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let size = be32(buf, at) as usize;
        let kind = [buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]];
        if size < 8 || at + size > to {
            break;
        }
        out.push((kind, at, size, 8));
        at += size;
    }
    out
}

fn be32(buf: &[u8], at: usize) -> u32 {
    buf.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .unwrap_or(0)
}

fn find(buf: &[u8], from: usize, to: usize, kind: &[u8; 4]) -> Option<(usize, usize)> {
    boxes(buf, from, to)
        .into_iter()
        .find(|(k, ..)| k == kind)
        .map(|(_, at, size, _)| (at, size))
}

fn parse(tpl: &'static [u8]) -> Option<Template> {
    let (moof, moof_size) = find(tpl, 0, tpl.len(), b"moof")?;
    let (mdat, mdat_size) = find(tpl, moof, tpl.len(), b"mdat")?;
    let fragment = tpl.get(moof..mdat + mdat_size)?;
    let init = tpl.get(..moof)?;
    // moov / trak / mdia / mdhd: the timescale.
    let (moov, moov_size) = find(tpl, 0, moof, b"moov")?;
    let (trak, trak_size) = find(tpl, moov + 8, moov + moov_size, b"trak")?;
    let (mdia, mdia_size) = find(tpl, trak + 8, trak + trak_size, b"mdia")?;
    let (mdhd, _) = find(tpl, mdia + 8, mdia + mdia_size, b"mdhd")?;
    let timescale = if tpl[mdhd + 8] == 1 {
        be32(tpl, mdhd + 8 + 20)
    } else {
        be32(tpl, mdhd + 8 + 12)
    };
    let (mfhd, _) = find(tpl, moof + 8, moof + moof_size, b"mfhd")?;
    let (traf, traf_size) = find(tpl, moof + 8, moof + moof_size, b"traf")?;
    let (tfhd, _) = find(tpl, traf + 8, traf + traf_size, b"tfhd")?;
    let (tfdt, _) = find(tpl, traf + 8, traf + traf_size, b"tfdt")?;
    let (trun, _) = find(tpl, traf + 8, traf + traf_size, b"trun")?;
    if tpl[tfdt + 8] != 1 {
        return None;
    }
    let ticks = fragment_ticks(tpl, tfhd, trun)?;
    Some(Template {
        init,
        fragment,
        timescale,
        ticks,
        tfdt_at: tfdt + 12 - moof,
        mfhd_at: mfhd + 12 - moof,
    })
}

/// The fragment's length: the samples' durations, from `trun` or `tfhd`'s default.
fn fragment_ticks(tpl: &[u8], tfhd: usize, trun: usize) -> Option<u64> {
    let tf_flags = be32(tpl, tfhd + 8) & 0x00FF_FFFF;
    let mut at = tfhd + 16;
    if tf_flags & 0x1 != 0 {
        at += 8;
    }
    if tf_flags & 0x2 != 0 {
        at += 4;
    }
    let default_duration = (tf_flags & 0x8 != 0).then(|| be32(tpl, at));
    let tr_flags = be32(tpl, trun + 8) & 0x00FF_FFFF;
    let count = be32(tpl, trun + 12);
    if tr_flags & 0x100 == 0 {
        return Some(u64::from(default_duration?) * u64::from(count));
    }
    let mut p = trun + 16;
    if tr_flags & 0x1 != 0 {
        p += 4;
    }
    if tr_flags & 0x4 != 0 {
        p += 4;
    }
    let per = 4 * [0x100, 0x200, 0x400, 0x800]
        .iter()
        .filter(|f| tr_flags & **f != 0)
        .count();
    let mut sum = 0u64;
    for i in 0..count as usize {
        sum += u64::from(be32(tpl, p + i * per));
    }
    Some(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_parse_with_the_expected_lengths() {
        let v = parse(V1080P30).map(|t| (t.timescale, t.ticks));
        assert_eq!(v, Some((15360, 5 * 15360)));
        let v60 = parse(V720P60).map(|t| t.ticks / u64::from(t.timescale));
        assert_eq!(v60, Some(5));
        let a = parse(AUDIO).map(|t| (t.timescale, t.ticks));
        assert_eq!(a, Some((44100, 431 * 1024)));
    }

    #[test]
    fn a_file_is_init_index_and_repeated_fragments() {
        let f = file("FAKEok00001", "137").unwrap_or_default();
        assert_eq!(Some(f.len() as u64), length("FAKEok00001", "137"));
        let kinds: Vec<[u8; 4]> = boxes(&f, 0, f.len()).iter().map(|b| b.0).collect();
        assert_eq!(&kinds[..3], &[*b"ftyp", *b"moov", *b"sidx"]);
        assert_eq!(kinds.iter().filter(|k| *k == b"moof").count(), 12);
        // The last fragment's decode time is 11 fragments in.
        let t = parse(V1080P30).unwrap_or_else(|| panic!("template"));
        let last = f.len() - t.fragment.len();
        let base = u64::from_be_bytes(
            f[last + t.tfdt_at..last + t.tfdt_at + 8]
                .try_into()
                .unwrap_or([0; 8]),
        );
        assert_eq!(base, 11 * t.ticks);
    }

    #[test]
    fn no_index_for_the_scripted_video_without_one() {
        let f = file("FAKEnoindx1", "136").unwrap_or_default();
        assert!(!boxes(&f, 0, f.len()).iter().any(|b| &b.0 == b"sidx"));
        assert_eq!(Some(f.len() as u64), length("FAKEnoindx1", "136"));
    }

    #[test]
    fn unserved_formats_and_ids_have_no_file() {
        assert!(file("FAKEok00001", "248").is_none());
        assert!(file("FAKEprivat1", "137").is_none());
        assert!(file("FAKElive001", "137").is_none());
    }
}
