//! Music videos as moving pictures: YouTube's H.264 in fragmented MP4 (over 1080p its VP9,
//! where there's hardware for that), decoded by the Mac's
//! media engine (`hard`), elsewhere on the CPU (`soft`), and handed to the UI in time with
//! the audio.
//!
//! The audio engine stays the clock: a thread here decodes one fragment at a time from
//! where the song is, and keeps a few frames ready, while the fragments after it are fetched
//! ([`Ahead`]). The UI takes whichever frame is due. Nothing runs unless the listener turned
//! video on.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bytes::Bytes;

use crate::audio::AudioStatus;
use crate::innertube::{Storyboard, Taller, VideoStream};

#[cfg(target_os = "macos")]
mod hard;
#[cfg(target_os = "macos")]
pub mod screen;
#[cfg(any(not(target_os = "macos"), test))]
mod soft;

#[cfg(target_os = "macos")]
use hard::Decoder;
#[cfg(not(target_os = "macos"))]
use soft::Decoder;

/// Frames kept ready. (yt-rs: Aeri keeps 12. As many frames are shown late or not at all
/// with 3 as with 12.) At 1080p one is 3 MB from the media engine, 8 MB from the CPU.
const READY: usize = if cfg!(target_os = "macos") { 4 } else { 6 };
/// Decoded this far behind the clock, a frame isn't worth converting: it would never show.
const LATE: f64 = 0.05;
/// A picture due this soon is shown now: the clock goes in whole milliseconds, and the
/// frame drawn a moment short of it would have to be drawn again.
const EARLY: f64 = 0.004;
/// The clock this far before what's waiting to show is a seek back.
const SEEK_BACK: f64 = 0.5;
/// How much of the video is fetched before it's due: this long (s) or this many bytes of it,
/// whichever is less, but two fragments (or HLS segments, some 5 s each) of any size. And how
/// much from before is kept for a step back.
const AHEAD_SECS: f64 = 40.0;
const AHEAD_BYTES: usize = 32 << 20;
const AHEAD_LEAST: usize = 2;
const BEHIND_BYTES: usize = 8 << 20;

// ---------------------------------------------------------------------------- MP4

pub(crate) fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The complete boxes in `b`: type, contents.
pub(crate) fn boxes(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let size = be32(b, at)? as usize;
        let body = b.get(at + 8..at + size).filter(|_| size >= 8)?;
        let kind = &b[at + 4..at + 8];
        at += size;
        Some((kind, body))
    })
}

/// The first box along `path`.
pub(crate) fn find<'a>(b: &'a [u8], path: &[&str]) -> Option<&'a [u8]> {
    let (head, rest) = path.split_first()?;
    let body = boxes(b).find(|(kind, _)| *kind == head.as_bytes())?.1;
    if rest.is_empty() { Some(body) } else { find(body, rest) }
}

/// What the start of the file says about all of it.
#[derive(Debug, PartialEq)]
pub struct Track {
    /// The decoder's setup, as length-prefixed-free NAL units with start codes.
    params: Vec<u8>,
    /// Bytes in each NAL unit's length prefix.
    nal_len: usize,
    timescale: u32,
    default_duration: u32,
    /// Set for VP9, which has neither of the first two.
    vp9: Option<Vp9>,
    /// The presentation time of the first sample, in timescale units.
    start: i64,
    colors: Colors,
}

/// VP9 in MP4 (yt-rs): its `vpcC` box, and the picture's size.
#[derive(Clone, Debug, PartialEq)]
struct Vp9 {
    config: Vec<u8>,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    size: [u16; 2],
}

impl Vp9 {
    fn parse(stsd: &[u8]) -> Option<Self> {
        let entry = find(stsd.get(8..)?, &["vp09"])?;
        let n = |at: usize| Some(u16::from_be_bytes(entry.get(at..at + 2)?.try_into().ok()?));
        let config = find(entry.get(78..)?, &["vpcC"]).filter(|c| c.len() >= 12)?.to_vec();
        Some(Self { config, size: [n(24)?, n(26)?] })
    }

    /// As the box says, after its version, profile and level.
    fn colors(&self) -> Colors {
        Colors { full_range: self.config[6] & 1 == 1, bt601: matches!(self.config[9], 5 | 6) }
    }
}

/// Whether this computer decodes VP9 in hardware (yt-rs): macOS on Apple silicon does, and
/// on the CPU nothing here does.
pub fn plays_vp9() -> bool {
    #[cfg(target_os = "macos")]
    {
        static PLAYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *PLAYS.get_or_init(hard::plays_vp9)
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// How a picture's numbers turn into colours, as its stream's header says: the range black
/// and white are at, and the matrix. A stream that doesn't say gets YouTube's own: TV range
/// (black at 16, white at 235) and BT.709, which its H.264 is at every size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Colors {
    full_range: bool,
    /// BT.601's matrix, as SD broadcasts have, rather than BT.709's.
    bt601: bool,
}

/// [`Colors`] as sums, in 65536ths: light from `y` less `black`, red from v, green from both,
/// blue from u.
struct ToRgb {
    black: i32,
    y: i32,
    rv: i32,
    gu: i32,
    gv: i32,
    bu: i32,
}

impl Colors {
    fn to_rgb(self) -> ToRgb {
        let (kr, kb) = if self.bt601 { (0.299, 0.114) } else { (0.2126, 0.0722) };
        let kg = 1.0 - kr - kb;
        // TV range spreads 16..=235 (and colour's ±112) out over all of 0..=255.
        let (black, y, c) = if self.full_range { (0, 1.0, 1.0) } else { (16, 255.0 / 219.0, 255.0 / 224.0) };
        let f = |x: f64| (x * 65536.0).round() as i32;
        ToRgb { black, y: f(y), rv: f(2.0 * (1.0 - kr) * c), gu: f(2.0 * (1.0 - kb) * kb / kg * c), gv: f(2.0 * (1.0 - kr) * kr / kg * c), bu: f(2.0 * (1.0 - kb) * c) }
    }
}

impl ToRgb {
    #[inline]
    fn rgb(&self, y: i32, u: u8, v: u8) -> egui::Color32 {
        let l = (y - self.black) * self.y + 32768;
        let (u, v) = (u as i32 - 128, v as i32 - 128);
        let c = |x: i32| (x >> 16).clamp(0, 255) as u8;
        egui::Color32::from_rgb(c(l + self.rv * v), c(l - self.gu * u - self.gv * v), c(l + self.bu * u))
    }
}

/// What a sequence parameter set (an SPS NAL unit, header byte and all) says of colours, from
/// its video usability information; `None` if it's cut short.
fn sps_colors(nal: &[u8]) -> Option<Colors> {
    if nal.first()? & 0x1f != 7 {
        return None;
    }
    // Without the bytes that keep start codes out of it: a 3 after two zeros.
    let mut rbsp = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal.get(1..)? {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        rbsp.push(b);
    }
    let mut r = Bits { b: &rbsp, at: 0 };
    let profile = r.bits(8)?;
    r.bits(16)?; // constraint flags, level
    r.ue()?; // id
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        let chroma = r.ue()?;
        if chroma == 3 {
            r.bit()?;
        }
        r.ue()?; // bit depths
        r.ue()?;
        r.bit()?;
        if r.bit()? == 1 {
            // Scaling lists: read through for their length.
            for i in 0..if chroma == 3 { 12 } else { 8 } {
                if r.bit()? == 1 {
                    let (mut last, mut next) = (8, 8);
                    for _ in 0..if i < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = (last + r.se()? + 256) % 256;
                        }
                        if next != 0 {
                            last = next;
                        }
                    }
                }
            }
        }
    }
    r.ue()?; // frame number size
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.bit()?;
            r.se()?;
            r.se()?;
            for _ in 0..r.ue()? {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?; // reference frames
    r.bit()?;
    r.ue()?; // size in macroblocks
    r.ue()?;
    if r.bit()? == 0 {
        r.bit()?;
    }
    r.bit()?;
    if r.bit()? == 1 {
        // Cropping.
        for _ in 0..4 {
            r.ue()?;
        }
    }
    // No VUI, or no video signal type in it: nothing said.
    if r.bit()? == 0 {
        return Some(Colors::default());
    }
    if r.bit()? == 1 && r.bits(8)? == 255 {
        r.bits(32)?; // the pixels' own aspect ratio
    }
    if r.bit()? == 1 {
        r.bit()?; // overscan
    }
    if r.bit()? == 0 {
        return Some(Colors::default());
    }
    r.bits(3)?; // video format
    let full_range = r.bit()? == 1;
    // Primaries and transfer, then the matrix: 5 and 6 are BT.601's, 1 (and unsaid) BT.709's.
    let matrix = if r.bit()? == 1 { r.bits(24)? & 0xff } else { 2 };
    Some(Colors { full_range, bt601: matches!(matrix, 5 | 6) })
}

/// Reads an SPS bit by bit.
struct Bits<'a> {
    b: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.b.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit as u32)
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, _| Some(v << 1 | self.bit()?))
    }

    /// Exp-Golomb: as many zeros as bits to follow, a one, then those bits.
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + self.bits(zeros)? as u64).min(u32::MAX as u64) as u32)
    }

    fn se(&mut self) -> Option<i32> {
        let k = self.ue()? as i64;
        Some(if k & 1 == 1 { (k + 1) / 2 } else { -(k / 2) } as i32)
    }
}

fn parse_track(moov: &[u8]) -> Option<Track> {
    let mdia = ["trak", "mdia"];
    let mdhd = find(moov, &[mdia[0], mdia[1], "mdhd"])?;
    let timescale = if mdhd[0] == 1 { be32(mdhd, 20)? } else { be32(mdhd, 12)? };
    let stsd = find(moov, &["trak", "mdia", "minf", "stbl", "stsd"])?;
    let vp9 = Vp9::parse(stsd);
    let (params, nal_len, colors) = match &vp9 {
        Some(vp9) => (Vec::new(), 0, vp9.colors()),
        None => parse_avc(stsd)?,
    };
    let default_duration = find(moov, &["mvex", "trex"]).and_then(|t| be32(t, 12)).unwrap_or(0);
    // With B-frames the first frame shows late; the edit list takes that back out.
    let start = find(moov, &["trak", "edts", "elst"]).and_then(|e| if e[0] == 1 { be64(e, 16).map(|v| v as i64) } else { be32(e, 12).map(|v| v as i32 as i64) }).filter(|v| *v > 0).unwrap_or(0);
    Some(Track { params, nal_len, timescale, default_duration, vp9, start, colors })
}

/// H.264's setup, the bytes in a length prefix, and the colours, as `Track` has them.
fn parse_avc(stsd: &[u8]) -> Option<(Vec<u8>, usize, Colors)> {
    let at = stsd.windows(4).position(|w| w == b"avcC")? + 4;
    let c = stsd.get(at..)?;
    let nal_len = (*c.get(4)? & 3) as usize + 1;
    // The first SPS's: the one a stream starts with.
    let colors = c.get(6..8).and_then(|n| c.get(8..8 + u16::from_be_bytes([n[0], n[1]]) as usize)).and_then(sps_colors).unwrap_or_default();
    let mut params = Vec::new();
    let mut o = 6;
    let mut copy = |count: usize, o: &mut usize| -> Option<()> {
        for _ in 0..count {
            let n = u16::from_be_bytes([*c.get(*o)?, *c.get(*o + 1)?]) as usize;
            params.extend_from_slice(&[0, 0, 0, 1]);
            params.extend_from_slice(c.get(*o + 2..*o + 2 + n)?);
            *o += 2 + n;
        }
        Some(())
    };
    copy((*c.get(5)? & 31) as usize, &mut o)?;
    let pps = *c.get(o)? as usize;
    o += 1;
    copy(pps, &mut o)?;
    Some((params, nal_len, colors))
}

/// One piece of the file, from its index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fragment {
    offset: u64,
    size: u32,
    /// Seconds.
    start: f64,
}

/// The `sidx` box's fragments. `after`: the byte right after the box, where offsets count from.
fn parse_index(sidx: &[u8], after: u64) -> Option<Vec<Fragment>> {
    let v1 = *sidx.first()? == 1;
    let timescale = be32(sidx, 8)? as f64;
    let (mut time, first, mut at) = if v1 { (be64(sidx, 12)?, be64(sidx, 20)?, 28) } else { (be32(sidx, 12)? as u64, be32(sidx, 16)? as u64, 20) };
    let count = u16::from_be_bytes(sidx.get(at + 2..at + 4)?.try_into().ok()?) as usize;
    at += 4;
    let mut offset = after + first;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let size = be32(sidx, at)? & 0x7fff_ffff;
        out.push(Fragment { offset, size, start: time as f64 / timescale });
        offset += size as u64;
        time += be32(sidx, at + 4)? as u64;
        at += 12;
    }
    Some(out)
}

/// The fragment holding `secs`.
fn fragment_at(fragments: &[Fragment], secs: f64) -> usize {
    fragments.partition_point(|f| f.start <= secs).saturating_sub(1)
}

/// A frame's bytes in the fragment, and when it shows.
#[derive(Debug, PartialEq)]
struct Sample {
    at: usize,
    size: usize,
    /// Seconds.
    pts: f64,
}

/// The samples of a whole fragment (`moof` and `mdat` pairs), in decode order.
fn parse_fragment(b: &[u8], track: &Track) -> Vec<Sample> {
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(size) = be32(b, start).map(|s| s as usize) {
        if size < 8 || start + size > b.len() {
            break;
        }
        if &b[start + 4..start + 8] == b"moof" {
            parse_moof(&b[start + 8..start + size], start, track, &mut out);
        }
        start += size;
    }
    out
}

fn parse_moof(moof: &[u8], moof_at: usize, track: &Track, out: &mut Vec<Sample>) -> Option<()> {
    let traf = find(moof, &["traf"])?;
    let tfhd = find(traf, &["tfhd"])?;
    let flags = be32(tfhd, 0)? & 0xff_ffff;
    let mut o = 8;
    if flags & 0x1 != 0 {
        o += 8;
    }
    if flags & 0x2 != 0 {
        o += 4;
    }
    let default_duration = if flags & 0x8 != 0 {
        o += 4;
        be32(tfhd, o - 4)?
    } else {
        track.default_duration
    };
    let default_size = if flags & 0x10 != 0 { be32(tfhd, o)? } else { 0 };
    let tfdt = find(traf, &["tfdt"])?;
    let mut time = if tfdt[0] == 1 { be64(tfdt, 4)? as i64 } else { be32(tfdt, 4)? as i64 };
    let scale = track.timescale.max(1) as f64;
    // Counted from the start of the `moof`, as YouTube's and Apple's files say to.
    let mut at = moof_at;
    // Every run of samples: Apple's clips have two in each fragment, and a run without
    // an offset of its own carries on from the one before.
    for trun in boxes(traf).filter(|(kind, _)| *kind == b"trun").map(|(_, body)| body) {
        let flags = be32(trun, 0)? & 0xff_ffff;
        let count = be32(trun, 4)? as usize;
        let mut o = 8;
        if flags & 0x1 != 0 {
            at = (moof_at as i64 + be32(trun, o)? as i32 as i64) as usize;
            o += 4;
        }
        if flags & 0x4 != 0 {
            o += 4;
        }
        for _ in 0..count {
            let duration = if flags & 0x100 != 0 {
                o += 4;
                be32(trun, o - 4)?
            } else {
                default_duration
            };
            let size = if flags & 0x200 != 0 {
                o += 4;
                be32(trun, o - 4)?
            } else {
                default_size
            } as usize;
            if flags & 0x400 != 0 {
                o += 4;
            }
            let offset = if flags & 0x800 != 0 {
                o += 4;
                be32(trun, o - 4)? as i32 as i64
            } else {
                0
            };
            out.push(Sample { at, size, pts: (time + offset - track.start) as f64 / scale });
            at += size;
            time += duration as i64;
        }
    }
    Some(())
}

/// A sample's NAL units, each after its length in `nal_len` bytes. One cut short ends it.
fn nal_units(sample: &[u8], nal_len: usize) -> impl Iterator<Item = &[u8]> {
    let mut i = 0;
    std::iter::from_fn(move || {
        let len = sample.get(i..i + nal_len)?.iter().fold(0usize, |n, b| n << 8 | *b as usize);
        let nal = sample.get(i + nal_len..i + nal_len + len)?;
        i += nal_len + len;
        Some(nal)
    })
    .filter(|nal| !nal.is_empty())
}

/// The NAL units of Annex B bytes, as HLS segments have them: each after a start code
/// (3 bytes, or 4 with the zero before it), without it.
fn split_annex_b(b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(k, &s)| {
            let mut nal = &b[s..starts.get(k + 1).map_or(b.len(), |&n| n - 3)];
            // A unit never ends in a zero byte: those are the next start code's.
            while let [rest @ .., 0] = nal {
                nal = rest;
            }
            nal
        })
        .filter(|nal| !nal.is_empty())
        .collect()
}

/// An HLS segment's pictures as a fragment's samples: each NAL unit after its length in 4
/// bytes, as [`nal_units`] reads them. `offset` (s) comes off their times.
fn hls_samples(units: &[crate::hls::AccessUnit], offset: f64) -> (Vec<u8>, Vec<Sample>) {
    let mut bytes = Vec::with_capacity(units.iter().map(|u| u.data.len() + 16).sum());
    let samples = units
        .iter()
        .map(|unit| {
            let at = bytes.len();
            for nal in split_annex_b(&unit.data) {
                bytes.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                bytes.extend_from_slice(nal);
            }
            Sample { at, size: bytes.len() - at, pts: unit.pts - offset }
        })
        .collect();
    (bytes, samples)
}

// ---------------------------------------------------------------------------- player

pub struct Frame {
    pub pts: f64,
    pub image: Picture,
}

/// A decoded picture.
pub enum Picture {
    Pixels(egui::ColorImage),
    /// Still in the decoder's memory, which the GPU reads as it is ([`screen`]).
    #[cfg(target_os = "macos")]
    Surface(hard::Surface),
}

impl Picture {
    /// Its pixels, whole.
    pub fn into_image(self) -> egui::ColorImage {
        match self {
            Self::Pixels(image) => image,
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.image(1),
        }
    }

    /// See [`content_uv`].
    pub fn content_uv(&self) -> Option<egui::Rect> {
        match self {
            Self::Pixels(image) => content_uv(image.size, |x, y| image.pixels[y * image.size[0] + x]),
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.content_uv(),
        }
    }

    /// Enough of its pixels to tell its colours by: about 240 across, where fewer save work.
    pub fn glance(&self) -> std::borrow::Cow<'_, egui::ColorImage> {
        match self {
            Self::Pixels(image) => std::borrow::Cow::Borrowed(image),
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => std::borrow::Cow::Owned(surface.image((surface.size()[0] / 240).max(1))),
        }
    }
}

/// The glow's size: stretched across the window it's soft on its own.
pub const GLOW_SIZE: [usize; 2] = [32, 18];

/// The frame's colours at [`GLOW_SIZE`], as averages of a few pixels from each block.
pub fn glow_colors(frame: &egui::ColorImage) -> Vec<[f32; 3]> {
    let ([w, h], [gw, gh]) = (frame.size, GLOW_SIZE);
    let mut out = Vec::with_capacity(gw * gh);
    if w == 0 || h == 0 {
        return vec![[0.0; 3]; gw * gh];
    }
    for gy in 0..gh {
        for gx in 0..gw {
            let mut sum = [0.0f32; 3];
            for (ox, oy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
                let (x, y) = ((gx * 4 + ox) * w / (gw * 4), (gy * 4 + oy) * h / (gh * 4));
                let c = frame.pixels[y * w + x];
                sum[0] += c.r() as f32 / 4.0;
                sum[1] += c.g() as f32 / 4.0;
                sum[2] += c.b() as f32 / 4.0;
            }
            out.push(sum);
        }
    }
    out
}

/// The part of a frame inside black bars that came with the video (a 4:3 video sent as 16:9,
/// a film letterboxed in it), as a fraction of the frame. `None` when the frame is too dark
/// at its edges to tell. Bars count only as wide on both sides, so a dark scene at one edge
/// doesn't crop the picture. `pixel` (by column and row) is asked for the few it takes.
fn content_uv([w, h]: [usize; 2], pixel: impl Fn(usize, usize) -> egui::Color32) -> Option<egui::Rect> {
    if w < 32 || h < 32 {
        return None;
    }
    let dark = |x: usize, y: usize| {
        let c = pixel(x, y);
        c.r().max(c.g()).max(c.b()) < 28
    };
    let col = |x: usize| (0..h).step_by((h / 48).max(1)).all(|y| dark(x, y));
    let row = |y: usize| (0..w).step_by((w / 64).max(1)).all(|x| dark(x, y));
    let (cap_x, cap_y) = (w / 4, h / 4);
    let left = (0..cap_x).take_while(|&x| col(x)).count();
    let right = (0..cap_x).take_while(|&x| col(w - 1 - x)).count();
    let top = (0..cap_y).take_while(|&y| row(y)).count();
    let bottom = (0..cap_y).take_while(|&y| row(h - 1 - y)).count();
    // Dark right across: a dark scene, not bars.
    if (left == cap_x && right == cap_x) || (top == cap_y && bottom == cap_y) {
        return None;
    }
    // A bar under 1% is the encoder's edge, not a bar. Past one, 2 px more for its soft edge.
    let bar = |a: usize, b: usize, size: usize| match a.min(b) {
        n if n * 100 < size => 0,
        n => (n + 2).min(size / 4),
    };
    let (x, y) = (bar(left, right, w), bar(top, bottom, h));
    Some(egui::Rect::from_min_max(
        egui::pos2(x as f32 / w as f32, y as f32 / h as f32),
        egui::pos2(1.0 - x as f32 / w as f32, 1.0 - y as f32 / h as f32),
    ))
}

#[derive(Default)]
struct Shared {
    frames: Mutex<VecDeque<Frame>>,
    /// Told when the UI takes frames (it looks every frame it draws), and when it stops:
    /// the decoding thread waits on it instead of looking every few milliseconds.
    taken: Condvar,
    stop: AtomicBool,
    failed: AtomicBool,
    /// What YouTube names the quality it plays at: 1080 for 1080p.
    quality: AtomicU32,
}

/// Without a word from the UI, a paused video's thread looks this often whether the clock
/// jumped (a seek the UI didn't draw a frame for).
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The same for an animated cover, whose clock is the UI's alone: only in case.
const LOOP_LOOK_EVERY: Duration = Duration::from_secs(1);
/// While a fragment is waited for: how often it's looked whether it's still wanted.
const MOOT_EVERY: Duration = Duration::from_millis(50);

impl Shared {
    /// Waits while `wait` holds for the frames, until the UI takes one, it stops, or
    /// `most` passes. Once only: the caller looks again (the clock may have jumped).
    fn nap(&self, wait: impl FnOnce(&VecDeque<Frame>) -> bool, most: Duration) {
        let frames = self.frames.lock().unwrap();
        // Under the lock, as `stop` and `took` tell under it too: no word goes missing.
        if self.stop.load(Ordering::Relaxed) || !wait(&frames) {
            return;
        }
        drop(self.taken.wait_timeout(frames, most).unwrap());
    }

    /// The UI looked for a frame: the thread sees to the room, or to a jumped clock.
    fn took(&self) {
        self.taken.notify_all();
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        // Taken and let go, so a thread between looking at `stop` and waiting has waited.
        drop(self.frames.lock().unwrap());
        self.taken.notify_all();
    }
}

/// Asks for the video's stream afresh, with a new URL, on the app's runtime. The URL is tied
/// to the address that resolved it, so the client that did comes along (a proxy may have
/// switched exits since the video started). It's told the URL that was refused.
pub type Refresh = Box<dyn Fn(&str) -> tokio::task::JoinHandle<anyhow::Result<(reqwest::Client, VideoStream)>> + Send>;

/// A video being decoded along with the audio. Stops when dropped.
pub struct Player {
    shared: Arc<Shared>,
    status: Arc<AudioStatus>,
    /// The little pictures for its seek bar (yt-rs).
    pub storyboard: Option<Storyboard>,
    /// The tallest it was asked for at, of the qualities to pick from.
    pub most: u32,
    /// The same video at another quality, which takes over once it has a picture to show (yt-rs).
    next: Option<Box<Player>>,
    /// When `now` was last asked, and what it said.
    clock: Cell<Option<(std::time::Instant, f64)>>,
}

impl Player {
    /// `files_cut`: set when this finds that visionOS's file URLs are refused partway here.
    pub fn start(stream: VideoStream, most: u32, status: Arc<AudioStatus>, refresh: Refresh, files_cut: Arc<AtomicBool>) -> Self {
        let storyboard = stream.storyboard.clone();
        let shared = Arc::new(Shared { quality: stream.vp9.map_or(stream.quality, |t| t.quality).into(), ..Default::default() });
        let (s, clock) = (shared.clone(), status.clone());
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                // Stopped while asking for a fresh URL isn't a failure.
                if let Err(e) = run(&stream, crate::proxy::http_alone(), &clock, &s, &refresh, &files_cut)
                    && !s.stop.load(Ordering::Relaxed)
                {
                    log::warn!("video: {e:#}");
                    s.failed.store(true, Ordering::Relaxed);
                }
            })
            .expect("a thread for the video");
        Self { shared, status, storyboard, most, next: None, clock: Cell::new(None) }
    }

    /// Goes on as `next`, the same video at another quality, as soon as that has a picture for
    /// now: finding one can take seconds at 4K, and this one plays on meanwhile (yt-rs).
    pub fn go_on_as(&mut self, next: Player) {
        self.next = Some(Box::new(next));
    }

    /// Whether it's still to.
    pub fn changes(&self) -> bool {
        self.next.is_some()
    }

    /// Lets go of the other quality: another was picked. Whether that's what this one is.
    pub fn stays(&mut self, most: u32) -> bool {
        self.next = None;
        self.most == most && !self.failed()
    }

    /// The other quality can't play: this one stays, which was asked for at most this tall.
    pub fn gave_up(&mut self) -> Option<u32> {
        self.next.take_if(|next| next.shared.failed.load(Ordering::Relaxed)).map(|_| self.most)
    }

    fn go_on(&mut self) {
        let now = self.now();
        let due = |p: &Player| p.shared.frames.lock().unwrap().front().is_some_and(|f| f.pts <= now + EARLY);
        if let Some(next) = self.next.take_if(|next| self.shared.failed.load(Ordering::Relaxed) || due(next)) {
            *self = *next;
        }
    }

    /// The quality it plays at, as YouTube names it.
    pub fn quality(&self) -> u32 {
        self.shared.quality.load(Ordering::Relaxed)
    }

    /// Where the audio is, in seconds, without its small steps: the engine says ten times a
    /// second, a few milliseconds off either way, and at 60 fps each step was a frame drawn
    /// twice or never. It runs on by itself and is drawn towards what the engine says.
    fn now(&self) -> f64 {
        let (at, told) = (std::time::Instant::now(), self.status.position_smooth().as_secs_f64());
        let now = match self.clock.get().filter(|_| self.status.playing.load(Ordering::Relaxed)) {
            Some((then, was)) => {
                let on = was + at.duration_since(then).as_secs_f64() * f64::from(self.status.speed());
                // Further off it's a seek, or a song that waited for its bytes.
                if (told - on).abs() > 0.08 { told } else { on + (told - on) * 0.05 }
            }
            None => told,
        };
        self.clock.set(Some((at, now)));
        now
    }

    /// The frame to show now, if a newer one than the last is due.
    pub fn take_due(&mut self) -> Option<Frame> {
        self.go_on();
        let now = self.now();
        let mut frames = self.shared.frames.lock().unwrap();
        let mut due = None;
        while frames.front().is_some_and(|f| f.pts <= now + EARLY) {
            due = frames.pop_front();
        }
        drop(frames);
        // Taken or not: a frame drawn is also when a seek or a resume shows.
        self.shared.took();
        due
    }

    /// How long until the next picture waiting is due: nothing new to draw before that.
    pub fn next_due(&self) -> Option<Duration> {
        let next = self.shared.frames.lock().unwrap().front()?.pts;
        let left = next - EARLY / 2.0 - self.now();
        Some(Duration::from_secs_f64((left / f64::from(self.status.speed().max(0.1))).clamp(0.0, 1.0)))
    }

    /// It can't play: the picture stays.
    pub fn failed(&self) -> bool {
        self.next.is_none() && self.shared.failed.load(Ordering::Relaxed)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

/// A decoded picture's numbers: light for every pixel, and colour for every 2×2 of them,
/// `c_step` bytes apart (u and v apart, or side by side).
pub(crate) struct Planes<'a> {
    size: [usize; 2],
    y: &'a [u8],
    y_stride: usize,
    u: &'a [u8],
    v: &'a [u8],
    c_stride: usize,
    c_step: usize,
}

/// The picture in `colors`. Not openh264's own `write_rgba8`, which takes every stream for
/// full range and BT.601: on YouTube's that lifts black to grey.
fn to_image(p: &Planes, colors: Colors) -> egui::ColorImage {
    let [w, h] = p.size;
    let m = colors.to_rgb();
    let mut pixels = Vec::with_capacity(w * h);
    for row in 0..h {
        let (yr, ur, vr) = (&p.y[row * p.y_stride..], &p.u[row / 2 * p.c_stride..], &p.v[row / 2 * p.c_stride..]);
        pixels.extend((0..w).map(|x| m.rgb(yr[x] as i32, ur[x / 2 * p.c_step], vr[x / 2 * p.c_step])));
    }
    egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels }
}

/// What a video plays from: its setup, its fragments, and each one's URL where they're HLS
/// segments and not parts of the file.
type Source = (Track, Vec<Fragment>, Option<Vec<String>>);

/// The decoder's setup and the fragments, from the start of the file: its header, and the
/// index after it.
fn file_track(start: &[u8], stream: &VideoStream) -> anyhow::Result<(Track, Vec<Fragment>)> {
    let head = start.get(..=stream.init_end as usize).ok_or_else(|| anyhow::anyhow!("short header"))?;
    let index = start.get(stream.index.0 as usize..).ok_or_else(|| anyhow::anyhow!("short index"))?;
    let track = parse_track(find(head, &["moov"]).ok_or_else(|| anyhow::anyhow!("no moov"))?).ok_or_else(|| anyhow::anyhow!("not H.264 in MP4"))?;
    let fragments = find(index, &["sidx"]).and_then(|s| parse_index(s, stream.index.1 + 1)).filter(|f| !f.is_empty()).ok_or_else(|| anyhow::anyhow!("no index"))?;
    Ok((track, fragments))
}

fn run(stream: &VideoStream, http: reqwest::Client, status: &AudioStatus, shared: &Shared, refresh: &Refresh, files_cut: &AtomicBool) -> anyhow::Result<()> {
    // With a worker, so what's fetched ahead arrives while this thread decodes.
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build()?;
    // One for all of the video's requests: once on the second host, each goes there.
    let url = RefCell::new(stream.url.clone());
    let http = RefCell::new(http);
    let user_agent = RefCell::new(stream.user_agent.clone());
    let renewal = Renewal { stream, refresh, shared, count: Cell::new(0) };
    // The HLS master playlist of the latest URL the file came at: a refresh brings its own.
    let master = RefCell::new(stream.hls.clone());
    let download = |from: u64, to: u64| Download { rt: &rt, http: &http, url: &url, user_agent: &user_agent, master: &master, renewal: &renewal, from, to, resp: None, tries: 0 };
    // The video's HLS segments: its H.264, or with `vp9` its VP9, that tall.
    let load_hls = |vp9: Option<Taller>| -> anyhow::Result<Source> {
        let (http, user_agent, master) = (http.borrow(), user_agent.borrow(), master.borrow());
        let master = master.as_deref().ok_or_else(|| anyhow::anyhow!("no HLS for it"))?;
        let playlist = rt.block_on(crate::innertube::hls_video(&http, master, &user_agent, vp9.map_or(stream.height, |t| t.height), vp9.is_some()))?;
        let track = match &playlist.header {
            Some(header) => {
                let header = rt.block_on(async { http.get(header).header("User-Agent", user_agent.as_str()).timeout(Duration::from_secs(8)).send().await?.error_for_status()?.bytes().await }).map_err(reqwest::Error::without_url)?;
                find(&header, &["moov"]).and_then(parse_track).ok_or_else(|| anyhow::anyhow!("not video in MP4"))?
            }
            // The segments carry their own setup, before each picture everything after starts from.
            None => Track { params: Vec::new(), nal_len: 4, timescale: 90_000, default_duration: 0, vp9: None, start: 0, colors: Colors::default() },
        };
        // Their sizes aren't said, only what none goes over.
        let starts: Vec<f64> = playlist.segments.iter().map(|(start, _)| *start).collect();
        let size = |i: usize| starts.get(i + 1).map_or(0.0, |end| end - starts[i]) * f64::from(playlist.bandwidth) / 8.0;
        let fragments = starts.iter().enumerate().map(|(i, &start)| Fragment { offset: 0, size: size(i) as u32, start }).collect();
        let urls = playlist.segments.into_iter().map(|(_, url)| url).collect();
        shared.quality.store(vp9.map_or(stream.quality, |t| t.quality), Ordering::Relaxed);
        Ok((track, fragments, Some(urls)))
    };
    // The file's header and the index after it, in one request: its first bytes, which
    // even a network that refuses the rest of it gets.
    let load_file = || -> anyhow::Result<Source> {
        let (track, fragments) = download(0, stream.index.1).all().and_then(|start| file_track(&start, stream))?;
        log::info!("video: {}x{}, {} fragments", stream.width, stream.height, fragments.len());
        shared.quality.store(stream.quality, Ordering::Relaxed);
        Ok((track, fragments, None))
    };
    let started = |found: Source| anyhow::Ok((Decoder::new(&found.0, None)?, found));
    // (yt-rs) Its HLS first, which no network is known to cut off: the VP9 where that's wanted,
    // else the H.264. Then the file.
    let (mut decoder, (mut track, mut fragments, mut hls)) = 'found: {
        for vp9 in stream.vp9.map(Some).into_iter().chain([None]).filter(|_| stream.hls.is_some()) {
            let mut found = load_hls(vp9);
            // Turned down, it may be for an address this computer has left: once more, afresh.
            let refused = url.borrow().clone();
            if found.as_ref().is_err_and(crate::stream::is_forbidden)
                && let Some((fresh_http, fresh)) = renewal.renew(&rt, &refused)
            {
                *http.borrow_mut() = fresh_http;
                *user_agent.borrow_mut() = fresh.user_agent;
                *master.borrow_mut() = fresh.hls;
                url.replace(fresh.url);
                found = load_hls(vp9);
            }
            match found.and_then(started) {
                Ok(found) => break 'found found,
                Err(e) => log::warn!("video: HLS{}: {e:#}", if vp9.is_some() { " in VP9" } else { "" }),
            }
        }
        started(load_file()?)?
    };
    // The file was refused partway: no going back to it.
    let mut file_refused = false;
    // What's wrong with the HLS segments, and from where on (s).
    let mut broken: Option<(anyhow::Error, f64)> = None;
    // What comes off the times in H.264's segments to make them the file's: their pictures show a
    // frame later, where the file's edit list takes the delay B-frames make back out.
    let mut delay = hls.is_none().then(|| track.start as f64 / track.timescale.max(1) as f64);
    // And should their clock not start at 0 as the playlist's does, how far off it is.
    let mut shift = None;
    let mut colors_known = hls.is_none() || track.vp9.is_some();

    let mut ahead = Ahead::default();
    let mut next = fragment_at(&fragments, status.position_smooth().as_secs_f64());
    // The pictures a sample let out.
    let mut out = Vec::new();
    // The last frame out of the decoder: with none waiting to show, where the picture is.
    let mut last_out = fragments[next].start;
    // The last frame put up to show, and the frames up to which are shown already: going
    // over to HLS partway through a fragment, its start is decoded again.
    let (mut pushed, mut skip_to) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    // Where to start over, from deeper in.
    let mut restart = None;
    // Since starting or starting over, until there's a picture: for the log.
    let mut waiting_since = Some((std::time::Instant::now(), fragments[next].start));
    // Pictures left out since the last one put up, for coming too late: for the log.
    let mut late = 0;
    // The earliest frame still to show.
    let showing_from = |last_out: f64| shared.frames.lock().unwrap().front().map_or(last_out, |f| f.pts);
    'play: while !shared.stop.load(Ordering::Relaxed) {
        if let Some((e, at)) = broken.take() {
            // On from the same place in the file, which may do better (yt-rs).
            if hls.is_none() || file_refused {
                return Err(e);
            }
            log::warn!("video: HLS: {e:#}; playing the file from {at:.1} s");
            (decoder, (track, fragments, hls)) = load_file().and_then(started).map_err(|file_e| e.context(format!("and the file: {file_e:#}")))?;
            colors_known = true;
            next = fragment_at(&fragments, at + 0.05);
            ahead = Ahead::default();
            skip_to = pushed;
            waiting_since = Some((std::time::Instant::now(), at));
        }
        let clock = status.position_smooth().as_secs_f64();
        if let Some(at) = restart.take().or_else(|| seek_target(&fragments, next, clock, showing_from(last_out))) {
            next = at;
            last_out = fragments[at].start;
            waiting_since = Some((std::time::Instant::now(), clock));
            decoder.reset(&track)?;
            shared.frames.lock().unwrap().clear();
            (pushed, skip_to) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        }
        if next >= fragments.len() {
            // All decoded: only a seek back starts it again.
            shared.nap(|_| true, LOOK_EVERY);
            continue;
        }
        if shared.frames.lock().unwrap().len() >= READY {
            shared.nap(|f| f.len() >= READY, LOOK_EVERY);
            continue;
        }
        let f = fragments[next];
        next += 1;
        // Not worth waiting for any more: stopped, or the clock is elsewhere by now.
        let (current, shown) = (next - 1, last_out);
        let moot = || shared.stop.load(Ordering::Relaxed) || seek_target(&fragments, current, status.position_smooth().as_secs_f64(), showing_from(shown)).is_some();
        let Ok(mut here) = ahead.take(&rt, &fragments, next - 1, &moot) else {
            next -= 1;
            continue;
        };
        if here.is_some() {
            renewal.count.set(0);
        }
        // Not here yet, it's decoded as it arrives: each picture once its bytes are in, not
        // after all of them.
        let mut dl = (hls.is_none() && here.is_none()).then(|| download(f.offset, f.offset + f.size as u64 - 1));
        let mut asked = false;
        let (mut bytes, mut done) = (Vec::with_capacity(if dl.is_some() { f.size as usize } else { 0 }), 0);
        // Its bytes instead, where they came whole and are decoded as they are.
        let mut whole = Bytes::new();
        // An HLS segment's samples come whole, after their length in 4 bytes.
        let nal_len = if hls.is_some() { 4 } else { track.nal_len };
        loop {
            let (more, samples) = match (&mut dl, &mut hls) {
                (Some(dl), _) => match dl.more(&mut bytes) {
                    Ok(more) => (more, parse_fragment(&bytes, &track)),
                    // Refused even at fresh URLs: on from the same place in its segments.
                    Err(e) if crate::stream::is_forbidden(&e) && !shared.stop.load(Ordering::Relaxed) && master.borrow().is_some() => {
                        let (segments, urls) = match load_hls(None) {
                            Ok((_, segments, urls)) => (segments, urls),
                            Err(hls_e) => return Err(e.context(format!("and HLS: {hls_e:#}"))),
                        };
                        if !files_cut.swap(true, Ordering::Relaxed) {
                            log::warn!("visionOS file streams are refused here partway");
                        }
                        log::warn!("video: file refused at {:.1} s; playing HLS from there", f.start);
                        // Segment i is fragment i; should the two not line up, the one that has its start.
                        next = if segments.len() == fragments.len() { next - 1 } else { fragment_at(&segments, f.start + 0.05) };
                        (fragments, hls, file_refused) = (segments, urls, true);
                        // What was fetched ahead is the file's.
                        ahead = Ahead::default();
                        // From that segment's first picture, which needs nothing before it.
                        decoder.reset(&track)?;
                        skip_to = pushed;
                        waiting_since = Some((std::time::Instant::now(), f.start));
                        continue 'play;
                    }
                    Err(e) => return Err(e),
                },
                (None, Some(urls)) => {
                    let segment = match here.take() {
                        Some(segment) => segment,
                        None => match hls_segment(&rt, &http, &user_agent, &renewal, urls, track.vp9.is_some(), next - 1, &moot) {
                            Ok(Some(segment)) => segment,
                            Ok(None) => {
                                next -= 1;
                                continue 'play;
                            }
                            Err(e) => {
                                broken = Some((e, f.start));
                                continue 'play;
                            }
                        },
                    };
                    if track.vp9.is_some() {
                        whole = segment.clone();
                        ahead.keep(next - 1, segment);
                        let samples = parse_fragment(&whole, &track);
                        if samples.is_empty() {
                            broken = Some((anyhow::anyhow!("no pictures in a VP9 segment"), f.start));
                            continue 'play;
                        }
                        (false, samples)
                    } else {
                        let units = match crate::hls::unpack_video(&segment) {
                            Ok(units) => units,
                            Err(e) => {
                                broken = Some((e, f.start));
                                continue 'play;
                            }
                        };
                        ahead.keep(next - 1, segment);
                        let delay = *delay.get_or_insert(units[0].pts - units[0].dts);
                        let shift = *shift.get_or_insert_with(|| {
                            let off = units[0].dts - f.start;
                            if off.abs() <= 1.0 {
                                return 0.0;
                            }
                            log::info!("video: HLS times run {off:.3} s from the playlist's; taken off");
                            off
                        });
                        if !colors_known && let Some(colors) = units.iter().flat_map(|u| split_annex_b(&u.data)).find_map(sps_colors) {
                            (track.colors, colors_known) = (colors, true);
                        }
                        let (segment, samples) = hls_samples(&units, delay + shift);
                        bytes = segment;
                        (false, samples)
                    }
                }
                (None, None) => {
                    let fragment = here.take().expect("what isn't downloaded is here");
                    whole = fragment.clone();
                    ahead.keep(next - 1, fragment);
                    (false, parse_fragment(&whole, &track))
                }
            };
            // The ones after it: not before it has its first picture, which they'd hold up.
            if !asked && (dl.is_none() || !more || waiting_since.is_none()) {
                asked = true;
                ahead.fetch(&rt, &fragments, next - 1, |i| match &hls {
                    Some(urls) => http.borrow().get(&urls[i]).header("User-Agent", user_agent.borrow().as_str()),
                    None => {
                        let f = fragments[i];
                        let url = format!("{}&range={}-{}", url.borrow(), f.offset, f.offset + f.size as u64 - 1);
                        http.borrow().get(url).header("User-Agent", user_agent.borrow().as_str())
                    }
                });
            }
            let bytes_in = if whole.is_empty() { &bytes[..] } else { &whole };
            while let Some(sample) = samples.get(done).filter(|s| s.at + s.size <= bytes_in.len()) {
                done += 1;
                let data = &bytes_in[sample.at..sample.at + sample.size];
                let clock = status.position_smooth().as_secs_f64();
                // Skipped through: on from the fragment the clock is in.
                if let Some(at) = seek_target(&fragments, next - 1, clock, showing_from(last_out)) {
                    restart = Some(at);
                    continue 'play;
                }
                // Catching up (starting, or after a seek): a picture nothing else is made
                // from needn't be decoded to get to the ones that show. About half the work.
                if (sample.pts < clock - LATE || sample.pts <= skip_to) && track.vp9.is_none() && disposable(data, nal_len) {
                    late += 1;
                    continue;
                }
                let later = samples[done..].iter().map(|s| s.pts).fold(f64::INFINITY, f64::min);
                if let Err(e) = decoder.decode(data, nal_len, sample.pts, later, track.colors, |pts| pts >= clock - LATE && pts > skip_to, &mut out) {
                    broken = Some((e, f.start));
                    continue 'play;
                }
                for (pts, image) in out.drain(..) {
                    last_out = pts;
                    let Some(image) = image else {
                        late += 1;
                        continue;
                    };
                    // Paused, or decoding ahead: wait with this frame for room.
                    loop {
                        if shared.stop.load(Ordering::Relaxed) {
                            break 'play;
                        }
                        let now = status.position_smooth().as_secs_f64();
                        if let Some(at) = seek_target(&fragments, next - 1, now, showing_from(pts).min(pts)) {
                            restart = Some(at);
                            continue 'play;
                        }
                        if shared.frames.lock().unwrap().len() < READY {
                            break;
                        }
                        shared.nap(|f| f.len() >= READY, LOOK_EVERY);
                    }
                    shared.frames.lock().unwrap().push_back(Frame { pts, image });
                    if waiting_since.is_none() && late > 0 && pts - pushed > 0.1 {
                        log::info!("video: the picture stood still for {:.0} ms at {pushed:.1} s", (pts - pushed) * 1000.0);
                    }
                    (pushed, late) = (pts, 0);
                    if let Some((since, from)) = waiting_since.take() {
                        log::info!("video: picture {:.0} ms after starting at {from:.1} s", since.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
            if !more {
                if dl.is_some() {
                    ahead.keep(next - 1, bytes.into());
                }
                break;
            }
        }
    }
    Ok(())
}

/// The fragments around the one being decoded, as they were sent (yt-rs): the ones after it
/// are fetched while it plays, so the next is here when it's due, and a short seek finds its
/// own. Only a head start: one that didn't come is asked for again when it's due, by what
/// sees to refused URLs and hosts that don't answer.
struct Ahead {
    fragments: BTreeMap<usize, Fetched>,
    /// They come one at a time, the soonest due first.
    turn: Arc<tokio::sync::Semaphore>,
}

enum Fetched {
    Coming(tokio::task::JoinHandle<Option<Bytes>>),
    Here(Bytes),
}

impl Default for Ahead {
    fn default() -> Self {
        Self { fragments: BTreeMap::new(), turn: Arc::new(tokio::sync::Semaphore::new(1)) }
    }
}

impl Ahead {
    /// The fragments to have around `i`, from what they weigh: the ones that are here, or as the
    /// index says (of HLS segments, the most they may).
    fn span(&self, fragments: &[Fragment], i: usize) -> RangeInclusive<usize> {
        let here = |k: usize| if let Some(Fetched::Here(bytes)) = self.fragments.get(&k) { Some(bytes.len()) } else { None };
        let mut bytes = 0;
        let first = (0..i).rev().take_while(|&k| here(k).is_some_and(|n| {
            bytes += n;
            bytes <= BEHIND_BYTES
        })).last().unwrap_or(i);
        let mut bytes = 0;
        let last = (i + 1..fragments.len()).take_while(|&k| {
            bytes += here(k).unwrap_or(fragments[k].size as usize);
            k <= i + AHEAD_LEAST || bytes <= AHEAD_BYTES && fragments[k].start - fragments[i].start <= AHEAD_SECS
        }).last().unwrap_or(i);
        first..=last
    }

    /// Fragment `i`, waited for if it's on its way, unless that's `moot` meanwhile. `None`: it's
    /// still to be asked for.
    fn take(&mut self, rt: &tokio::runtime::Runtime, fragments: &[Fragment], i: usize, moot: &dyn Fn() -> bool) -> Result<Option<Bytes>, Moot> {
        let span = self.span(fragments, i);
        // It's next: the ones on their way before it only hold it up now.
        self.fragments.retain(|k, f| {
            let wanted = span.contains(k);
            if let (false, Fetched::Coming(task)) = (wanted, f) {
                task.abort();
            }
            wanted
        });
        Ok(match self.fragments.remove(&i) {
            None => None,
            Some(Fetched::Here(bytes)) => Some(bytes),
            Some(Fetched::Coming(mut task)) => match unless_moot(rt, &mut task, moot) {
                Ok(got) => got.ok().flatten(),
                // It may be wanted yet: what's kept from here on says.
                Err(Moot) => {
                    self.fragments.insert(i, Fetched::Coming(task));
                    return Err(Moot);
                }
            },
        })
    }

    fn keep(&mut self, i: usize, bytes: Bytes) {
        self.fragments.insert(i, Fetched::Here(bytes));
    }

    /// Has the ones after `i` come, each by its `request`.
    fn fetch(&mut self, rt: &tokio::runtime::Runtime, fragments: &[Fragment], i: usize, request: impl Fn(usize) -> reqwest::RequestBuilder) {
        // Those that have come: what they weigh is known now. One that didn't is asked for again.
        self.fragments.retain(|_, f| {
            if let Fetched::Coming(task) = f
                && task.is_finished()
            {
                let Some(bytes) = rt.block_on(task).ok().flatten() else { return false };
                *f = Fetched::Here(bytes);
            }
            true
        });
        // One that's only asked for now is due before those further on: they get in line after it.
        let mut late = false;
        for k in i + 1..=*self.span(fragments, i).end() {
            match self.fragments.get(&k) {
                Some(Fetched::Here(_)) => continue,
                Some(Fetched::Coming(_)) if !late => continue,
                Some(Fetched::Coming(task)) => task.abort(),
                None => late = true,
            }
            let (turn, request) = (self.turn.clone(), request(k).timeout(Duration::from_secs(30)));
            let task = rt.spawn(async move {
                let _turn = turn.acquire().await.ok()?;
                request.send().await.ok()?.error_for_status().ok()?.bytes().await.ok()
            });
            self.fragments.insert(k, Fetched::Coming(task));
        }
    }
}

/// What was waited for isn't wanted any more.
#[derive(Debug, PartialEq)]
struct Moot;

/// What `coming` comes to, unless it's `moot` before.
fn unless_moot<T>(rt: &tokio::runtime::Runtime, coming: impl Future<Output = T>, moot: &dyn Fn() -> bool) -> Result<T, Moot> {
    rt.block_on(async {
        tokio::pin!(coming);
        loop {
            if let Ok(done) = tokio::time::timeout(MOOT_EVERY, &mut coming).await {
                return Ok(done);
            }
            if moot() {
                return Err(Moot);
            }
        }
    })
}

impl Drop for Ahead {
    fn drop(&mut self) {
        for f in self.fragments.values() {
            if let Fetched::Coming(task) = f {
                task.abort();
            }
        }
    }
}

/// Segment `i` of the video's HLS, whole. As [`Download`] does: the second host for one
/// that doesn't answer, three tries, and fresh URLs (the segments of a fresh playlist) for
/// refused ones. `None` once it's `moot`.
#[allow(clippy::too_many_arguments)]
fn hls_segment(rt: &tokio::runtime::Runtime, http: &RefCell<reqwest::Client>, user_agent: &RefCell<String>, renewal: &Renewal<'_>, urls: &mut Vec<String>, vp9: bool, i: usize, moot: &dyn Fn() -> bool) -> anyhow::Result<Option<Bytes>> {
    let mut tries = 0;
    loop {
        let request = http.borrow().get(&urls[i]).header("User-Agent", user_agent.borrow().as_str()).timeout(Duration::from_secs(30));
        let Ok(got) = unless_moot(rt, async { request.send().await?.error_for_status()?.bytes().await }, moot) else { return Ok(None) };
        // Errors leave the URL out: it carries the client's IP address and signatures (logs).
        let e = match got.map_err(|e: reqwest::Error| anyhow::Error::from(e.without_url())) {
            Ok(segment) => {
                renewal.count.set(0);
                return Ok(Some(segment));
            }
            Err(e) => e,
        };
        // Not a try lost: the first host was never going to answer. Each segment goes there.
        if unresponsive(&e) && crate::stream::second_host(&urls[i]).is_some() {
            log::warn!("video host unreachable or not answering, trying the other one YouTube named");
            for url in urls.iter_mut() {
                if let Some(next) = crate::stream::second_host(url) {
                    *url = next;
                }
            }
            continue;
        }
        if crate::stream::is_forbidden(&e) {
            let Some((fresh_http, fresh)) = renewal.renew(rt, &urls[i]) else { return Err(e) };
            let Some(master) = fresh.hls.as_deref() else { return Err(e) };
            let height = fresh.vp9.filter(|_| vp9).map_or(fresh.height, |t| t.height);
            let segments = match rt.block_on(crate::innertube::hls_video(&fresh_http, master, &fresh.user_agent, height, vp9)) {
                Ok(playlist) => playlist.segments,
                Err(hls_e) => return Err(e.context(format!("and HLS: {hls_e:#}"))),
            };
            // What's decoded so far, and where each segment starts, are the first one's.
            if segments.len() != urls.len() {
                return Err(e.context("and the HLS video changed segments"));
            }
            *urls = segments.into_iter().map(|(_, url)| url).collect();
            *http.borrow_mut() = fresh_http;
            *user_agent.borrow_mut() = fresh.user_agent;
            continue;
        }
        tries += 1;
        if tries >= 3 {
            return Err(e);
        }
        if crate::stream::hurried(&e) {
            rt.block_on(tokio::time::sleep(crate::stream::HURRIED_WAIT));
        }
    }
}

/// Where to start decoding over when the clock has jumped: back before what's waiting to
/// show, or on past the fragment being decoded, `current` (decoding the rest of it would
/// only make pictures too late to show, and each fragment starts with one of its own).
fn seek_target(fragments: &[Fragment], current: usize, clock: f64, showing_from: f64) -> Option<usize> {
    let at = fragment_at(fragments, clock);
    (clock < showing_from - SEEK_BACK || (at > current && current < fragments.len())).then_some(at)
}

/// Whether nothing is decoded from this sample's picture (`nal_ref_idc` 0 on all of its
/// slices): it can be left out when it wouldn't show anyway.
fn disposable(sample: &[u8], nal_len: usize) -> bool {
    // Coded slices: 1, and 5 for the pictures everything after starts from.
    let mut slices = nal_units(sample, nal_len).map(|nal| nal[0]).filter(|header| matches!(header & 0x1f, 1 | 5)).peekable();
    slices.peek().is_some() && slices.all(|header| header >> 5 & 3 == 0)
}

/// Fresh URLs for a video whose URL is refused partway, as the audio gets them.
struct Renewal<'a> {
    stream: &'a VideoStream,
    refresh: &'a Refresh,
    shared: &'a Shared,
    /// Fresh URLs since any bytes came: past `MAX_REFRESHES` another won't help either.
    count: Cell<u32>,
}

impl Renewal<'_> {
    /// The very same file at a fresh URL, for the `refused` one, and the client to fetch it with; `None` when there's none to be had, or once stopped.
    fn renew(&self, rt: &tokio::runtime::Runtime, refused: &str) -> Option<(reqwest::Client, VideoStream)> {
        // `same_file` would turn any down.
        if self.stream.size.is_none() {
            log::warn!("video URL refused, and not refreshed: the file's size isn't known");
            return None;
        }
        if self.count.get() >= crate::stream::MAX_REFRESHES {
            log::warn!("video URL still refused after {} refreshes", self.count.get());
            return None;
        }
        let stopped = || self.shared.stop.load(Ordering::Relaxed);
        if stopped() {
            return None;
        }
        self.count.set(self.count.get() + 1);
        let mut task = (self.refresh)(refused);
        let fresh = rt.block_on(async {
            loop {
                if let Ok(done) = tokio::time::timeout(LOOK_EVERY, &mut task).await {
                    return Some(done.unwrap_or_else(|e| Err(e.into())));
                }
                if stopped() {
                    task.abort();
                    return None;
                }
            }
        })?;
        match fresh {
            // What's fetched so far, and the index, are the first one's.
            Ok((_, fresh)) if !same_file(self.stream, &fresh) => {
                log::warn!("video URL refresh: it's another file now");
                None
            }
            Ok((http, fresh)) => {
                log::info!("video URL refreshed after 403");
                Some((http, fresh))
            }
            Err(e) => {
                log::warn!("video URL refresh failed: {e:#}");
                None
            }
        }
    }
}

/// Whether two streams are the same bytes. One of unknown size can't be told.
fn same_file(a: &VideoStream, b: &VideoStream) -> bool {
    let file = |s: &VideoStream| (s.itag, s.size, s.init_end, s.index);
    a.size.is_some() && file(a) == file(b)
}

/// A range of the video, read as it arrives. One that breaks off goes on from where it got
/// to, three times. A host that can't be reached or answers nothing passes it to the
/// second host the URL names, as the audio does (#372). A URL that's refused is replaced
/// with a fresh one (#935).
struct Download<'a> {
    rt: &'a tokio::runtime::Runtime,
    http: &'a RefCell<reqwest::Client>,
    url: &'a RefCell<String>,
    /// The one `url` was made for.
    user_agent: &'a RefCell<String>,
    /// The HLS master playlist that came with `url`.
    master: &'a RefCell<Option<String>>,
    renewal: &'a Renewal<'a>,
    from: u64,
    to: u64,
    resp: Option<reqwest::Response>,
    tries: u32,
}

impl Download<'_> {
    /// Add what has arrived since to `buf`: false once all of it has.
    fn more(&mut self, buf: &mut Vec<u8>) -> anyhow::Result<bool> {
        loop {
            let at = self.from + buf.len() as u64;
            if at > self.to {
                return Ok(false);
            }
            let got = self.rt.block_on(async {
                if self.resp.is_none() {
                    let url = format!("{}&range={at}-{}", self.url.borrow(), self.to);
                    let request = self.http.borrow().get(&url).header("User-Agent", self.user_agent.borrow().as_str());
                    self.resp = Some(request.timeout(Duration::from_secs(30)).send().await?.error_for_status()?);
                }
                self.resp.as_mut().expect("just set").chunk().await
            });
            // Errors leave the URL out: it carries the client's IP address and signatures (logs).
            let got = got.map_err(|e: reqwest::Error| anyhow::Error::from(e.without_url()));
            match got {
                Ok(Some(chunk)) => {
                    self.renewal.count.set(0);
                    buf.extend_from_slice(&chunk);
                    return Ok(true);
                }
                // Ended short: ask for the rest.
                Ok(None) => self.resp = None,
                Err(e) => {
                    self.resp = None;
                    // Not a try lost: the first host was never going to answer.
                    let next = unresponsive(&e).then(|| crate::stream::second_host(&self.url.borrow())).flatten();
                    if let Some(next) = next {
                        log::warn!("video host unreachable or not answering, trying the other one YouTube named");
                        *self.url.borrow_mut() = next;
                        continue;
                    }
                    if crate::stream::is_forbidden(&e) {
                        let Some((http, fresh)) = self.renewal.renew(self.rt, &self.url.borrow()) else { return Err(e) };
                        *self.http.borrow_mut() = http;
                        *self.url.borrow_mut() = fresh.url;
                        *self.user_agent.borrow_mut() = fresh.user_agent;
                        if fresh.hls.is_some() {
                            *self.master.borrow_mut() = fresh.hls;
                        }
                        continue;
                    }
                    self.tries += 1;
                    if self.tries >= 3 {
                        return Err(e);
                    }
                    if crate::stream::hurried(&e) {
                        self.rt.block_on(tokio::time::sleep(crate::stream::HURRIED_WAIT));
                    }
                }
            }
        }
    }

    fn all(mut self) -> anyhow::Result<Vec<u8>> {
        let mut buf = Vec::new();
        while self.more(&mut buf)? {}
        Ok(buf)
    }
}

/// Refused, or nothing in the request's 30 s: worth the second host. A status (a 403 for
/// an expired URL) isn't the host's doing.
fn unresponsive(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_connect() || e.is_timeout())
}

// ---------------------------------------------------------------------------- looping clips

/// Frames of an animated cover kept ready: it needn't keep time with anything, and each is
/// a few MB.
const LOOP_READY: usize = 3;

/// The picture at 1/`step` of its size, as [`to_image`] has its colours. Smaller in the
/// conversion itself: it costs as much as decoding at full size, and the cover shows no
/// more than its own size. Each pixel's light is the average of the 2×2 it starts.
fn scaled_image(p: &Planes, step: usize, colors: Colors) -> egui::ColorImage {
    let [w, h] = p.size;
    let step = step.max(1);
    let m = colors.to_rgb();
    let (ow, oh) = (w / step, h / step);
    let mut pixels = Vec::with_capacity(ow * oh);
    for oy in 0..oh {
        let sy = oy * step;
        let (row, below) = (&p.y[sy * p.y_stride..], &p.y[(sy + (step > 1) as usize) * p.y_stride..]);
        let (ur, vr) = (&p.u[sy / 2 * p.c_stride..], &p.v[sy / 2 * p.c_stride..]);
        for ox in 0..ow {
            let sx = ox * step;
            let l = if step > 1 { (row[sx] as i32 + row[sx + 1] as i32 + below[sx] as i32 + below[sx + 1] as i32 + 2) >> 2 } else { row[sx] as i32 };
            pixels.push(m.rgb(l, ur[sx / 2 * p.c_step], vr[sx / 2 * p.c_step]));
        }
    }
    egui::ColorImage { size: [ow, oh], source_size: egui::vec2(ow as f32, oh as f32), pixels }
}

/// An animated cover: a clip looping on its own clock, which only runs while the music
/// plays. Stops when dropped.
pub struct Loop {
    shared: Arc<Shared>,
    /// Seconds of the clip shown, all laps together.
    clock: f64,
    last: Option<f64>,
    started: bool,
}

impl Loop {
    /// `side`: the cover's size in px, which picks the rendition and the frames' size.
    pub fn start(url: String, http: reqwest::Client, side: u32) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        std::thread::Builder::new()
            .name("cover clip".into())
            .spawn(move || {
                if let Err(e) = run_loop(&url, &http, side.max(64), &s) {
                    log::warn!("animated cover: {e:#}");
                    s.failed.store(true, Ordering::Relaxed);
                }
            })
            .expect("a thread for the cover clip");
        Self { shared, clock: 0.0, last: None, started: false }
    }

    /// The frame to show at `now` (s), if a newer one is due. Paused, the clip holds.
    pub fn take_due(&mut self, now: f64, playing: bool) -> Option<Frame> {
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1));
        self.last = Some(now);
        let mut frames = self.shared.frames.lock().unwrap();
        // The first frame starts the clock, so a slow start doesn't skip the clip's opening.
        if playing && self.started {
            self.clock += dt;
        }
        let mut due = None;
        while frames.front().is_some_and(|f| f.pts <= self.clock || !self.started) {
            due = frames.pop_front();
            self.started = true;
        }
        // Decoding fell behind: carry on from where it is rather than racing to catch up.
        if let Some(f) = frames.front().filter(|f| self.clock - f.pts > 0.25) {
            self.clock = f.pts;
        }
        let took = due.is_some();
        drop(frames);
        if took {
            self.shared.took();
        }
        due
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

}

impl Drop for Loop {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

/// A clip's frame times from its first frame, and how long one lap lasts: up to the last
/// frame's end, a frame's usual step after it.
fn loop_times(pts: &[f64]) -> (Vec<f64>, f64) {
    let mut sorted = pts.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (Some(first), Some(last)) = (sorted.first().copied(), sorted.last().copied()) else { return (Vec::new(), 0.0) };
    // The step most frames are apart, counted by whole milliseconds and averaged.
    let mut counts: std::collections::HashMap<i64, (usize, f64)> = std::collections::HashMap::new();
    for w in sorted.windows(2) {
        let d = w[1] - w[0];
        let ms = (d * 1000.0).round() as i64;
        if ms > 0 {
            let c = counts.entry(ms).or_default();
            *c = (c.0 + 1, c.1 + d);
        }
    }
    let step = counts.into_values().max_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1))).map_or(1.0 / 30.0, |(n, sum)| sum / n as f64);
    (pts.iter().map(|p| p - first).collect(), last - first + step)
}

/// Waits for room for a frame (fewer than `ready` waiting); false once stopped.
fn room(shared: &Shared, ready: usize, most: Duration) -> bool {
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return false;
        }
        if shared.frames.lock().unwrap().len() < ready {
            return true;
        }
        shared.nap(|f| f.len() >= ready, most);
    }
}

fn run_loop(url: &str, http: &reqwest::Client, side: u32, shared: &Shared) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let clip = rt.block_on(crate::canvas::load(http, url, side))?;
    let track = parse_track(find(&clip.init, &["moov"]).ok_or_else(|| anyhow::anyhow!("no moov"))?).ok_or_else(|| anyhow::anyhow!("not H.264 in MP4"))?;
    // Every frame of the clip: a cover's clip is short, and this is a few MB at most.
    let samples: Vec<(&[u8], f64)> = clip.segments.iter().flat_map(|seg| parse_fragment(seg, &track).into_iter().filter_map(move |s| Some((seg.get(s.at..s.at + s.size)?, s.pts)))).collect();
    if samples.is_empty() {
        anyhow::bail!("no frames");
    }
    let (times, length) = loop_times(&samples.iter().map(|s| s.1).collect::<Vec<_>>());
    let samples: Vec<(&[u8], f64)> = samples.into_iter().zip(times).map(|((data, _), t)| (data, t)).collect();
    log::info!("animated cover: {} frames, {length:.1} s", samples.len());
    let room = || room(shared, LOOP_READY, LOOP_LOOK_EVERY);
    let mut decoder = Decoder::new(&track, Some(side as usize))?;
    let mut out = Vec::new();
    for lap in 0u64.. {
        // Afresh each lap: the clip starts on a key frame, with nothing held over.
        decoder.reset(&track)?;
        for i in 0..=samples.len() {
            match samples.get(i) {
                Some(&(data, pts)) => {
                    let later = samples[i + 1..].iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
                    decoder.decode(data, track.nal_len, pts, later, track.colors, |_| true, &mut out)?;
                }
                None => decoder.finish(track.colors, &mut out),
            }
            for (pts, image) in out.drain(..) {
                let Some(image) = image else { continue };
                if !room() {
                    return Ok(());
                }
                shared.frames.lock().unwrap().push_back(Frame { pts: lap as f64 * length + pts, image });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    fn u32s(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn blank(pts: f64) -> Frame {
        Frame { pts, image: Picture::Pixels(egui::ColorImage::filled([1, 1], egui::Color32::BLACK)) }
    }

    /// A thread waiting for room with a long timeout, as the decoder does, reporting each
    /// frame it puts in, and when it ends.
    fn waiting_thread(shared: Arc<Shared>, ready: usize) -> std::sync::mpsc::Receiver<bool> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while room(&shared, ready, Duration::from_secs(60)) {
                shared.frames.lock().unwrap().push_back(blank(0.0));
                tx.send(true).unwrap();
            }
            tx.send(false).unwrap();
        });
        rx
    }

    #[test]
    fn a_frame_taken_wakes_the_decoder_at_once() {
        let shared = Arc::new(Shared::default());
        let rx = waiting_thread(shared.clone(), 2);
        let wait = Duration::from_secs(5);
        assert!(rx.recv_timeout(wait).unwrap());
        assert!(rx.recv_timeout(wait).unwrap());
        // Full: it waits.
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        // Taken as the UI does: room again, well before its minute is up.
        let mut clip = Loop { shared: shared.clone(), clock: 0.0, last: None, started: false };
        assert!(clip.take_due(0.0, true).is_some());
        // Both were due (and taken): room for two.
        assert!(rx.recv_timeout(wait).unwrap());
        assert!(rx.recv_timeout(wait).unwrap());
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        // Dropped while it waits: it ends, again without waiting its minute out.
        drop(clip);
        assert!(!rx.recv_timeout(wait).unwrap());
    }

    #[test]
    fn a_player_dropped_while_its_thread_waits_ends_it() {
        let shared = Arc::new(Shared::default());
        shared.frames.lock().unwrap().extend([blank(10.0), blank(11.0)]);
        let rx = waiting_thread(shared.clone(), 2);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        let status = Arc::new(AudioStatus::default());
        let mut player = Player { shared: shared.clone(), status, storyboard: None, most: 1080, next: None, clock: Cell::new(None) };
        // Nothing due yet (the clock is at 0), but the thread is told to look again.
        assert!(player.take_due().is_none());
        drop(player);
        assert!(!rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(shared.stop.load(Ordering::Relaxed));
    }

    /// A video host that refuses the connection: the range comes from the URL's second
    /// host (#372), and so do the requests after it. Retried on the first, it never would.
    #[test]
    fn an_unreachable_host_falls_back_to_the_second_one() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let Ok(mut socket) = socket else { return };
                let _ = socket.read(&mut [0; 4096]);
                let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc");
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // The first host's address listens on nothing; the second's is the server.
        let http = reqwest::Client::builder()
            .no_proxy()
            .resolve("rr4---sn-first.googlevideo.com", "[::1]:0".parse().unwrap())
            .resolve("rr2---sn-second.googlevideo.com", "127.0.0.1:0".parse().unwrap())
            .build()
            .unwrap();
        let http = RefCell::new(http);
        let url = RefCell::new(format!("http://rr4---sn-first.googlevideo.com:{port}/videoplayback?mn=sn-first,sn-second&fvip=2"));
        let refresh: Refresh = Box::new(|_| unreachable!("nothing was refused"));
        let renewal = Renewal { stream: &file_at(String::new(), 3), refresh: &refresh, shared: &Shared::default(), count: Cell::new(0) };
        let user_agent = RefCell::default();
        let master = RefCell::new(None);
        let download = || Download { rt: &rt, http: &http, url: &url, user_agent: &user_agent, master: &master, renewal: &renewal, from: 0, to: 2, resp: None, tries: 0 };
        assert_eq!(download().all().unwrap(), b"abc");
        assert!(url.borrow().contains("//rr2---sn-second.googlevideo.com:"));
        assert_eq!(download().all().unwrap(), b"abc");
    }

    /// The next fragments come while one plays, in order; one that failed is left to be asked
    /// for again, and a jump drops the ones it leaves behind.
    #[test]
    fn the_next_fragments_are_fetched_ahead() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let Ok(mut socket) = socket else { return };
                let mut request = [0; 4096];
                let n = socket.read(&mut request).unwrap_or(0);
                let i: usize = String::from_utf8_lossy(&request[..n]).split(['/', ' ']).nth(2).and_then(|i| i.parse().ok()).unwrap();
                log.lock().unwrap().push(i);
                let status = if i == 2 { "403 Forbidden" } else { "200 OK" };
                let _ = write!(socket, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{i:02}");
            }
        });
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let request = |i: usize| http.get(format!("http://127.0.0.1:{port}/{i}"));
        // Of 15 s each: two of them are as much as is fetched.
        let all: Vec<Fragment> = (0..6).map(|i| Fragment { offset: 0, size: 0, start: f64::from(i) * 15.0 }).collect();
        let mut ahead = Ahead::default();
        assert_eq!(ahead.take(&rt, &all, 0, &|| false).unwrap(), None);
        ahead.keep(0, Bytes::from_static(b"00"));
        ahead.fetch(&rt, &all, 0, request);
        assert_eq!(ahead.take(&rt, &all, 1, &|| false).unwrap().as_deref(), Some(&b"01"[..]));
        ahead.keep(1, Bytes::from_static(b"01"));
        ahead.fetch(&rt, &all, 1, request);
        assert_eq!(ahead.take(&rt, &all, 2, &|| false).unwrap(), None);
        assert_eq!(ahead.take(&rt, &all, 3, &|| false).unwrap().as_deref(), Some(&b"03"[..]));
        // (The refused one again too, if it was back by then.)
        let mut asked = asked.lock().unwrap().clone();
        asked.dedup();
        assert_eq!(asked, [1, 2, 3]);
        // From there no further than the last one there is.
        ahead.keep(3, Bytes::from_static(b"03"));
        ahead.fetch(&rt, &all, 3, request);
        assert_eq!(ahead.fragments.keys().copied().collect::<Vec<_>>(), [3, 4, 5]);
        // A step back finds what was just shown, a long one nothing.
        assert_eq!(ahead.take(&rt, &all, 4, &|| false).unwrap().as_deref(), Some(&b"04"[..]));
        assert_eq!(ahead.take(&rt, &all, 3, &|| false).unwrap().as_deref(), Some(&b"03"[..]));
        assert_eq!(ahead.take(&rt, &all, 0, &|| false).unwrap(), None);
        assert!(ahead.fragments.is_empty());
    }

    /// A server that answers each request with what `answer` makes of its path, and the paths it
    /// was asked for, in order.
    fn server(answer: impl Fn(&str) -> (&'static str, Vec<u8>) + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (log, answer) = (asked.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let (Ok(mut socket), log, answer) = (socket, log.clone(), answer.clone()) else { return };
                std::thread::spawn(move || {
                    let mut request = [0; 4096];
                    let n = socket.read(&mut request).unwrap_or(0);
                    let path = String::from_utf8_lossy(&request[..n]).split(' ').nth(1).unwrap_or_default().to_owned();
                    log.lock().unwrap().push(path.clone());
                    let (status, body) = answer(&path);
                    let _ = write!(socket, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                    let _ = socket.write_all(&body);
                });
            }
        });
        (base, asked)
    }

    /// After a step back, the fragment due next comes before those that were on their way.
    #[test]
    fn a_step_back_puts_the_next_fragment_first() {
        let (base, asked) = server(|path| {
            std::thread::sleep(Duration::from_millis(30));
            ("200 OK", path.as_bytes().to_vec())
        });
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let request = |i: usize| http.get(format!("{base}/{i}"));
        let all: Vec<Fragment> = (0..20).map(|i| Fragment { offset: 0, size: 0, start: f64::from(i) * 5.0 }).collect();
        let mut ahead = Ahead::default();
        ahead.keep(10, Bytes::from_static(b"/10"));
        ahead.fetch(&rt, &all, 10, request);
        assert_eq!(ahead.take(&rt, &all, 8, &|| false), Ok(None));
        ahead.keep(8, Bytes::from_static(b"/8"));
        ahead.fetch(&rt, &all, 8, request);
        assert_eq!(ahead.take(&rt, &all, 9, &|| false).unwrap().as_deref(), Some(&b"/9"[..]));
        // (The first of the others may have been asked for already.)
        let asked: Vec<String> = asked.lock().unwrap().iter().filter(|path| *path != "/11").cloned().collect();
        assert_eq!(asked, ["/9"]);
        assert_eq!(ahead.take(&rt, &all, 11, &|| false).unwrap().as_deref(), Some(&b"/11"[..]));
    }

    /// A fragment that doesn't come is let go of once the clock is elsewhere, on its way
    /// ahead or asked for when it's due.
    #[test]
    fn waiting_for_a_fragment_ends_with_a_seek() {
        let (base, _) = server(|_| {
            std::thread::sleep(Duration::from_secs(20));
            ("200 OK", Vec::new())
        });
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let all: Vec<Fragment> = (0..4).map(|i| Fragment { offset: 0, size: 0, start: f64::from(i) * 5.0 }).collect();
        let mut ahead = Ahead::default();
        ahead.fetch(&rt, &all, 0, |i| http.get(format!("{base}/{i}")));
        let since = std::time::Instant::now();
        let sought = || since.elapsed() > Duration::from_millis(200);
        assert_eq!(ahead.take(&rt, &all, 1, &sought), Err(Moot));
        // It's still on its way, should it be wanted after all.
        assert!(matches!(ahead.fragments.get(&1), Some(Fetched::Coming(_))));
        let refresh: Refresh = Box::new(|_| unreachable!("nothing was refused"));
        let renewal = Renewal { stream: &file_at(String::new(), 3), refresh: &refresh, shared: &Shared::default(), count: Cell::new(0) };
        let got = hls_segment(&rt, &RefCell::new(http.clone()), &RefCell::default(), &renewal, &mut vec![format!("{base}/0")], false, 0, &sought);
        assert_eq!(got.unwrap(), None);
        assert!(since.elapsed() < Duration::from_secs(5));
    }

    /// Runs a video whose HLS and file are at `base` until it ends, for why it did.
    fn why_it_ends(base: &str, vp9: Option<Taller>, refresh: Refresh) -> String {
        let stream = VideoStream { hls: Some(format!("{base}/master")), vp9, ..file_at(format!("{base}/file?a=1"), 1000) };
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        format!("{:#}", run(&stream, http, &AudioStatus::default(), &Shared::default(), &refresh, &AtomicBool::default()).unwrap_err())
    }

    /// The master playlist of a video 720p in H.264, and 1440p in VP9 where `vp9`.
    fn master(vp9: bool) -> (&'static str, Vec<u8>) {
        let mut text = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000,CODECS=\"avc1.4D401F\",RESOLUTION=1280x720\n/avc\n".to_owned();
        if vp9 {
            text += "#EXT-X-STREAM-INF:BANDWIDTH=1000,CODECS=\"vp09.00.50.08\",RESOLUTION=2560x1440\n/vp9\n";
        }
        ("200 OK", text.into())
    }

    /// Segments that come but can't be read send it on to the file, as ones that don't come do.
    #[test]
    fn hls_that_cant_be_read_goes_over_to_the_file() {
        for segment in [("200 OK", b"not a transport stream".to_vec()), ("404 Not Found", Vec::new())] {
            let (base, asked) = server(move |path| match path {
                "/master" => master(false),
                "/avc" => ("200 OK", b"#EXTM3U\n#EXTINF:5,\n/segment\n".to_vec()),
                "/segment" => segment.clone(),
                _ => ("404 Not Found", Vec::new()),
            });
            let why = why_it_ends(&base, None, Box::new(|_| unreachable!("nothing was refused")));
            assert!(why.contains("and the file"), "{why}");
            assert!(asked.lock().unwrap().iter().any(|path| path.starts_with("/file")), "{asked:?}");
        }
    }

    /// The VP9's playlist turned down, a fresh one is asked for before making do with H.264.
    #[test]
    fn a_playlist_turned_down_is_asked_for_afresh() {
        let (base, asked) = server(|path| match path {
            "/again" => master(true),
            "/avc" | "/vp9" => ("200 OK", b"#EXTM3U\n#EXTINF:5,\n/segment\n".to_vec()),
            "/master" => ("403 Forbidden", Vec::new()),
            _ => ("404 Not Found", Vec::new()),
        });
        let app = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let fresh = VideoStream { hls: Some(format!("{base}/again")), ..file_at(format!("{base}/file?a=2"), 1000) };
        let refresh: Refresh = Box::new(move |_| {
            let fresh = fresh.clone();
            app.spawn(async move { Ok((reqwest::Client::builder().no_proxy().build().unwrap(), fresh)) })
        });
        why_it_ends(&base, Some(Taller { height: 1440, quality: 1440 }), refresh);
        assert_eq!(asked.lock().unwrap()[..3], ["/master", "/again", "/vp9"]);
    }

    /// As far ahead as the time or the memory for it goes, but two fragments of any size; and
    /// behind as many as there's memory for.
    #[test]
    fn how_much_is_fetched_ahead_goes_by_its_size() {
        const MB: usize = 1 << 20;
        let of = |size: usize| (0..40).map(|i| Fragment { offset: 0, size: size as u32, start: f64::from(i) * 5.0 }).collect::<Vec<_>>();
        let mut ahead = Ahead::default();
        // Small ones: 40 s. Those of 5 MB: 6 in 32 MB. Huge ones: two.
        assert_eq!([MB, 5 * MB, 20 * MB].map(|size| *ahead.span(&of(size), 10).end()), [18, 16, 12]);
        // Those that are here count as they are.
        for i in 5..=13 {
            ahead.keep(i, Bytes::from(vec![0; 3 * MB]));
        }
        assert_eq!(ahead.span(&of(5 * MB), 10), 8..=17);
        assert_eq!(ahead.span(&of(5 * MB), 39), 39..=39);
    }

    fn file_at(url: String, size: u64) -> VideoStream {
        VideoStream { url, itag: 136, size: Some(size), width: 1280, height: 720, init_end: 99, index: (100, 199), user_agent: "agent 0".into(), hls: None, quality: 720, vp9: None, storyboard: None }
    }

    /// Downloads a file of 1000 bytes whose `n`th URL (0: the first) is refused from byte
    /// `serves(n)` on, with `change` made to each fresh stream. Fresh ones are refused
    /// altogether to any client but the one that came with them, and each is to any user
    /// agent but its own. What came of it, and how many fresh URLs were asked for.
    fn download_refused(serves: fn(usize) -> usize, change: fn(&mut VideoStream)) -> (anyhow::Result<Vec<u8>>, usize) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let Ok(mut socket) = socket else { return };
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut chunk = [0; 1024];
                    match socket.read(&mut chunk) {
                        Ok(n) if n > 0 => request.extend_from_slice(&chunk[..n]),
                        _ => break,
                    }
                }
                let request = String::from_utf8_lossy(&request);
                let line = request.lines().next().unwrap_or_default().to_owned();
                let number = |after: &str| line.split_once(after).unwrap().1.split(|c: char| !c.is_ascii_digit()).next().unwrap().parse::<usize>().unwrap();
                let (from, until) = (number("range="), serves(number("/file")).min(number("-") + 1));
                let has = |header: &str| request.to_ascii_lowercase().contains(&format!("\r\n{header} {}\r\n", number("/file")));
                let own = has("user-agent: agent") && (number("/file") == 0 || has("x-resolved:"));
                let (status, body) = if own && from < until { ("200 OK", test_file()[from..until].to_vec()) } else { ("403 Forbidden", Vec::new()) };
                let _ = socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = socket.write_all(&body);
            }
        });
        // As the app's: another runtime than the one the download waits on.
        let app = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let refresh: Refresh = Box::new({
            let (base, asked, app) = (base.clone(), asked.clone(), app.handle().clone());
            move |refused| {
                let n = asked.fetch_add(1, Ordering::Relaxed) + 1;
                assert_eq!(refused, format!("{base}/file{}?ip=192.0.2.1", n - 1));
                let mut fresh = file_at(format!("{base}/file{n}?ip=192.0.2.1"), 1000);
                fresh.user_agent = format!("agent {n}");
                change(&mut fresh);
                let headers = reqwest::header::HeaderMap::from_iter([(reqwest::header::HeaderName::from_static("x-resolved"), n.into())]);
                let http = reqwest::Client::builder().no_proxy().default_headers(headers).build().unwrap();
                app.spawn(async move { Ok((http, fresh)) })
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = RefCell::new(reqwest::Client::builder().no_proxy().build().unwrap());
        let stream = file_at(format!("{base}/file0?ip=192.0.2.1"), 1000);
        let (url, user_agent) = (RefCell::new(stream.url.clone()), RefCell::new(stream.user_agent.clone()));
        let renewal = Renewal { stream: &stream, refresh: &refresh, shared: &Shared::default(), count: Cell::new(0) };
        // In two requests, as a video's fragments are: the second goes on with what the first got.
        let master = RefCell::new(None);
        let part = |from, to| Download { rt: &rt, http: &http, url: &url, user_agent: &user_agent, master: &master, renewal: &renewal, from, to, resp: None, tries: 0 }.all();
        let got = part(0, 499).and_then(|start| Ok([start, part(500, 999)?].concat()));
        (got, asked.load(Ordering::Relaxed))
    }

    fn test_file() -> Vec<u8> {
        (0..1000).map(|i| (i % 251) as u8).collect()
    }

    /// Neither the URL nor the address in it.
    fn assert_no_url(e: &anyhow::Error) {
        for text in [format!("{e:#}"), format!("{e:?}")] {
            assert!(!text.contains("http://") && !text.contains("192.0.2.1") && !text.contains("/file"), "{text}");
        }
    }

    #[test]
    fn a_url_refused_partway_goes_on_from_a_fresh_one() {
        let (got, asked) = download_refused(|n| [400, 1000][n], |_| {});
        assert!(got.unwrap() == test_file(), "it has other bytes than the file's");
        assert_eq!(asked, 1);
        // Refused from the first byte, as the header would be.
        let (got, asked) = download_refused(|n| [0, 1000][n], |_| {});
        assert!(got.unwrap() == test_file(), "it has other bytes than the file's");
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_video_refused_on_every_fresh_url_stops() {
        let (got, asked) = download_refused(|_| 400, |_| {});
        let e = got.unwrap_err();
        assert!(crate::stream::is_forbidden(&e), "{e:#}");
        assert_no_url(&e);
        assert_eq!(asked, crate::stream::MAX_REFRESHES as usize);
    }

    #[test]
    fn bytes_from_a_fresh_url_make_room_for_more_of_them() {
        // Every other URL gets 200 bytes further, so each time it takes as many as are allowed.
        let (got, asked) = download_refused(|n| (n / 2 + 1) * 200, |_| {});
        assert!(got.unwrap() == test_file(), "it has other bytes than the file's");
        assert_eq!(asked, 8);
    }

    #[test]
    fn a_fresh_url_of_another_file_is_turned_down() {
        let changes: [fn(&mut VideoStream); 5] = [|s| s.itag = 298, |s| s.size = Some(1001), |s| s.size = None, |s| s.init_end = 98, |s| s.index = (100, 200)];
        for change in changes {
            let (got, asked) = download_refused(|n| [400, 1000][n], change);
            assert!(crate::stream::is_forbidden(&got.unwrap_err()));
            assert_eq!(asked, 1);
        }
    }

    #[test]
    fn a_file_of_unknown_size_isnt_asked_for_again() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let refresh: Refresh = Box::new(|_| unreachable!("no answer would do"));
        let stream = VideoStream { size: None, ..file_at(String::new(), 0) };
        assert!(Renewal { stream: &stream, refresh: &refresh, shared: &Shared::default(), count: Cell::new(0) }.renew(&rt, "").is_none());
    }

    /// The player's thread leaves its connections alone while it naps. A song's request to
    /// the same host mustn't go out on one of them: it would wait for the nap to end.
    #[test]
    fn a_resting_player_doesnt_hold_up_the_audio() {
        use std::io::{Read, Write};
        const PART: usize = 100_000;
        const PARTS: usize = 6;
        let track = [boxed(b"mdhd", &u32s(&[0, 0, 0, 1000, 0, 0])), boxed(b"minf", &boxed(b"stbl", &boxed(b"stsd", b"avcC\x01\0\0\0\x03\0\0")))].concat();
        let head = boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &track)));
        let entries: Vec<u32> = (0..PARTS).flat_map(|_| [PART as u32, 1000, 0]).collect();
        let index = boxed(b"sidx", &[u32s(&[0, 1, 1000, 0, 0, PARTS as u32]), u32s(&entries)].concat());
        let (init_end, index_end) = (head.len() as u64 - 1, (head.len() + index.len()) as u64 - 1);
        let file = [head, index, boxed(b"mdat", &[0; PART - 8]).repeat(PARTS)].concat();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file?a=1", listener.local_addr().unwrap());
        let size = file.len() as u64;
        let (tx, served) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let (Ok(mut socket), file, tx) = (socket, file.clone(), tx.clone()) else { return };
                // Kept open for further requests, as a video host does.
                std::thread::spawn(move || {
                    let mut request = [0; 4096];
                    while let Ok(n @ 1..) = socket.read(&mut request) {
                        let request = String::from_utf8_lossy(&request[..n]);
                        let (from, to) = request.split_once("range=").unwrap().1.split_once(' ').unwrap().0.split_once('-').unwrap();
                        let body = &file[from.parse().unwrap()..=to.parse().unwrap()];
                        std::thread::sleep(Duration::from_millis(20));
                        let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes());
                        let _ = socket.write_all(body);
                        let _ = tx.send(());
                    }
                });
            }
        });

        let stream = VideoStream { init_end, index: (init_end + 1, index_end), ..file_at(url.clone(), size) };
        let player = Player::start(stream, 1080, Arc::default(), Box::new(|_| unreachable!("nothing was refused")), Arc::default());
        for _ in 0..=PARTS {
            served.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        // It has all of the file: once it has read the last of it, it rests.
        std::thread::sleep(Duration::from_millis(100));
        let app = tokio::runtime::Runtime::new().unwrap();
        let audio = async { tokio::time::timeout(Duration::from_secs(5), crate::proxy::http().get(format!("{url}&range=0-9")).send()).await };
        assert!(app.block_on(audio).expect("the song's request got no answer").is_ok());
        assert!(!player.failed());
    }

    #[test]
    fn an_unreachable_video_hosts_error_has_no_url() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = RefCell::new(reqwest::Client::builder().no_proxy().build().unwrap());
        // Nothing listens there once it's let go.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let url = RefCell::new(format!("http://{closed}/file0?ip=192.0.2.1"));
        let refresh: Refresh = Box::new(|_| unreachable!("nothing was refused"));
        let renewal = Renewal { stream: &file_at(String::new(), 3), refresh: &refresh, shared: &Shared::default(), count: Cell::new(0) };
        let e = Download { rt: &rt, http: &http, url: &url, user_agent: &RefCell::default(), master: &RefCell::new(None), renewal: &renewal, from: 0, to: 2, resp: None, tries: 0 }.all().unwrap_err();
        assert_no_url(&e);
    }

    #[test]
    fn stopping_ends_the_wait_for_a_fresh_url() {
        let app = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Shared::default());
        // A player that never answers. What it holds goes when it's called off.
        let held = Arc::new(());
        let waiting = std::thread::spawn({
            let (shared, held, app) = (shared.clone(), held.clone(), app.handle().clone());
            move || {
                let refresh: Refresh = Box::new(move |_| {
                    let held = held.clone();
                    tx.send(()).unwrap();
                    app.spawn(async move {
                        let _held = held;
                        std::future::pending().await
                    })
                });
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                Renewal { stream: &file_at(String::new(), 3), refresh: &refresh, shared: &shared, count: Cell::new(0) }.renew(&rt, "")
            }
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let since = std::time::Instant::now();
        shared.stop();
        assert!(waiting.join().unwrap().is_none());
        assert!(since.elapsed() < Duration::from_secs(5), "{:?}", since.elapsed());
        while Arc::strong_count(&held) > 1 {
            assert!(since.elapsed() < Duration::from_secs(5), "the request goes on");
            std::thread::yield_now();
        }
    }

    fn track() -> Track {
        Track { params: vec![], nal_len: 4, timescale: 1000, default_duration: 40, vp9: None, start: 80, colors: Colors::default() }
    }

    #[test]
    fn the_glow_follows_the_colours_where_they_are() {
        let (w, h) = (64, 36);
        let pixels = (0..w * h).map(|i| if i % w < w / 2 { egui::Color32::from_rgb(200, 0, 0) } else { egui::Color32::from_rgb(0, 0, 200) }).collect();
        let glow = glow_colors(&egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels });
        assert_eq!(glow.len(), GLOW_SIZE[0] * GLOW_SIZE[1]);
        assert_eq!(glow[0], [200.0, 0.0, 0.0]);
        assert_eq!(glow[GLOW_SIZE[0] - 1], [0.0, 0.0, 200.0]);
    }

    /// `YTM_CLIP=<HLS URL> cargo test --release -- --ignored clip_timing_live --nocapture`:
    /// a clip's frame times, fragment by fragment.
    #[tokio::test]
    #[ignore]
    async fn clip_timing_live() {
        let url = std::env::var("YTM_CLIP").expect("YTM_CLIP");
        let clip = crate::canvas::load(&reqwest::Client::new(), &url, 400).await.unwrap();
        if let Ok(out) = std::env::var("YTM_CLIP_OUT") {
            std::fs::write(out, clip.segments.concat()).unwrap();
        }
        let track = parse_track(find(&clip.init, &["moov"]).unwrap()).unwrap();
        println!("timescale {} default_duration {} start {}", track.timescale, track.default_duration, track.start);
        let mvhd = find(&clip.init, &["moov", "mvhd"]).unwrap();
        println!("mvhd v{} timescale {} duration {}", mvhd[0], be32(mvhd, 12).unwrap(), be32(mvhd, 16).unwrap());
        if let Some(e) = find(&clip.init, &["moov", "trak", "edts", "elst"]) {
            println!("elst {:?}", &e[..e.len().min(40)]);
        }
        let mut all = Vec::new();
        for seg in &clip.segments {
            let mut start = 0;
            while let Some(size) = be32(seg, start).map(|s| s as usize) {
                if size < 8 || start + size > seg.len() {
                    break;
                }
                let kind = std::str::from_utf8(&seg[start + 4..start + 8]).unwrap_or("?").to_owned();
                if kind == "moof" {
                    let mut s = Vec::new();
                    parse_moof(&seg[start + 8..start + size], start, &track, &mut s);
                    let traf = find(&seg[start + 8..start + size], &["traf"]).unwrap();
                    let tfhd = find(traf, &["tfhd"]).unwrap();
                    let trun = find(traf, &["trun"]).unwrap();
                    let tfdt = find(traf, &["tfdt"]).unwrap();
                    let mut pts: Vec<f64> = s.iter().map(|x| x.pts).collect();
                    pts.sort_by(f64::total_cmp);
                    println!("moof: tfhd flags {:#x} trun flags {:#x} tfdt v{} {:?}  {} samples, pts {:.3}..{:.3}", be32(tfhd, 0).unwrap() & 0xffffff, be32(trun, 0).unwrap() & 0xffffff, tfdt[0], &tfdt[4..], s.len(), pts.first().unwrap_or(&0.0), pts.last().unwrap_or(&0.0));
                    all.extend(s);
                } else {
                    println!("box {kind} {size}");
                }
                start += size;
            }
        }
        let mut pts: Vec<f64> = all.iter().map(|s| s.pts).collect();
        pts.sort_by(f64::total_cmp);
        let gaps: Vec<f64> = pts.windows(2).map(|w| w[1] - w[0]).collect();
        let big: Vec<(usize, f64)> = gaps.iter().copied().enumerate().filter(|(_, g)| *g > 0.06).collect();
        let (times, length) = loop_times(&pts);
        println!("played: {:.3}..{:.3}, loops every {length:.3} s", times.iter().cloned().fold(f64::MAX, f64::min), times.iter().cloned().fold(0.0, f64::max));
        println!("{} frames, pts {:.3}..{:.3}; step min {:.4} max {:.4}; big steps {:?}", pts.len(), pts[0], pts[pts.len() - 1], gaps.iter().cloned().fold(f64::MAX, f64::min), gaps.iter().cloned().fold(0.0, f64::max), big);
    }

    #[test]
    fn a_clip_keeps_its_own_times_and_loops_after_its_last_frame() {
        // Decode order, B-frames shown out of it, starting late as Apple's do.
        let frame = 1.0 / 30.0;
        let pts = [10.0, 13.0, 11.0, 12.0].map(|n| n * frame);
        let (times, length) = loop_times(&pts);
        for (t, w) in times.iter().zip([0.0, 3.0, 1.0, 2.0].map(|n| n * frame)) {
            assert!((t - w).abs() < 1e-9, "{times:?}");
        }
        assert!((length - 4.0 * frame).abs() < 1e-9);
        assert_eq!(loop_times(&[]).0, Vec::<f64>::new());
    }

    #[test]
    fn every_run_of_a_fragment_is_read() {
        // Two runs in one track fragment, as in Apple's clips: the second has no data
        // offset of its own and carries on in time and in the file from the first.
        let tfhd = boxed(b"tfhd", &u32s(&[0x8 | 0x10, 1, 1, 10]));
        let tfdt = boxed(b"tfdt", &u32s(&[0, 0]));
        let first = boxed(b"trun", &u32s(&[0x1, 2, 200]));
        let second = boxed(b"trun", &u32s(&[0, 3]));
        let traf = boxed(b"traf", &[tfhd, tfdt, first, second].concat());
        let moof = boxed(b"moof", &traf);
        let track = Track { params: vec![], nal_len: 4, timescale: 30, default_duration: 0, vp9: None, start: 0, colors: Colors::default() };
        let samples = parse_fragment(&moof, &track);
        assert_eq!(samples.len(), 5);
        assert_eq!(samples.iter().map(|s| s.at).collect::<Vec<_>>(), [200, 210, 220, 230, 240]);
        assert!((samples[4].pts - 4.0 / 30.0).abs() < 1e-9);
    }

    // SPS NAL units from YouTube's H.264 (a 360p Main and a 1080p High stream), which say
    // TV range and BT.709.
    const SPS_360: [u8; 29] = [0x67, 0x4d, 0x40, 0x1e, 0xe8, 0x80, 0x50, 0x17, 0xfc, 0xb8, 0x0b, 0x50, 0x10, 0x10, 0x14, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x58, 0xb4, 0x48];
    const SPS_1080: [u8; 30] = [0x67, 0x64, 0x00, 0x28, 0xac, 0xd1, 0x00, 0x78, 0x02, 0x27, 0xe5, 0xc0, 0x5a, 0x80, 0x80, 0x80, 0xa0, 0x00, 0x00, 0x03, 0x00, 0x20, 0x00, 0x00, 0x06, 0x41, 0xe3, 0x06, 0x22, 0x40];

    #[test]
    fn a_streams_header_says_what_range_and_matrix_its_colours_are_in() {
        let tv_709 = Colors { full_range: false, bt601: false };
        assert_eq!(sps_colors(&SPS_360), Some(tv_709));
        assert_eq!(sps_colors(&SPS_1080), Some(tv_709));
        // The same header with its full-range bit set.
        let mut full = SPS_360;
        full[11] |= 0x20;
        assert_eq!(sps_colors(&full), Some(Colors { full_range: true, bt601: false }));
        // Cut off before it gets there; not an SPS at all.
        assert_eq!(sps_colors(&SPS_360[..8]), None);
        assert_eq!(sps_colors(&[0x68, 0xee, 0x3c, 0x80]), None);
    }

    #[test]
    fn tv_range_black_and_white_are_black_and_white() {
        let tv = Colors::default().to_rgb();
        assert_eq!(tv.rgb(16, 128, 128), egui::Color32::BLACK);
        assert_eq!(tv.rgb(235, 128, 128), egui::Color32::WHITE);
        assert_eq!(tv.rgb(126, 128, 128), egui::Color32::from_gray(128));
        // BT.709's pure red: Y 63, U 102, V 240.
        let [r, g, b, _] = tv.rgb(63, 102, 240).to_array();
        assert!(r >= 253 && g <= 2 && b <= 2, "{r} {g} {b}");
        // Full range is as it was.
        let full = Colors { full_range: true, bt601: true }.to_rgb();
        assert_eq!(full.rgb(0, 128, 128), egui::Color32::BLACK);
        assert_eq!(full.rgb(255, 128, 128), egui::Color32::WHITE);
    }

    /// A short clip of openh264's own: a red block going across blue. Its setup, and each
    /// picture's NAL units after their lengths in 4 bytes.
    fn encoded(size: (usize, usize), count: usize) -> (Track, Vec<Vec<u8>>) {
        use openh264::encoder::{Encoder, EncoderConfig};
        let (w, h) = size;
        let mut encoder = Encoder::with_api_config(openh264::OpenH264API::from_source(), EncoderConfig::new()).unwrap();
        let (mut params, mut samples) = (Vec::new(), Vec::new());
        for n in 0..count {
            let block = n * 8..n * 8 + w / 3;
            let rgb: Vec<u8> = (0..w * h).flat_map(|i| if block.contains(&(i % w)) { [220u8, 40, 30] } else { [30, 60, 200] }).collect();
            let stream = encoder.encode(&openh264::formats::YUVBuffer::from_rgb_source(openh264::formats::RgbSliceU8::new(&rgb, (w, h)))).unwrap().to_vec();
            let mut sample = Vec::new();
            for nal in split_annex_b(&stream) {
                if matches!(nal[0] & 0x1f, 7 | 8) && n == 0 {
                    params.extend([&[0, 0, 0, 1], nal].concat());
                } else if !matches!(nal[0] & 0x1f, 7 | 8) {
                    sample.extend([&(nal.len() as u32).to_be_bytes()[..], nal].concat());
                }
            }
            samples.push(sample);
        }
        (Track { params, nal_len: 4, timescale: 1000, default_duration: 40, vp9: None, start: 0, colors: Colors::default() }, samples)
    }

    fn near(a: &egui::ColorImage, b: &egui::ColorImage, most: i32) -> bool {
        a.size == b.size && a.pixels.iter().zip(&b.pixels).all(|(a, b)| a.to_array().iter().zip(b.to_array()).all(|(x, y)| (*x as i32 - y as i32).abs() <= most))
    }

    #[test]
    fn a_clip_frame_shrinks_with_the_colours_of_the_full_one() {
        let (w, h) = (128, 64);
        let (track, samples) = encoded((w, h), 1);
        let picture = |width| {
            let (mut decoder, mut out) = (soft::Decoder::new(&track, width).unwrap(), Vec::new());
            decoder.reset(&track).unwrap();
            decoder.decode(&samples[0], 4, 0.0, f64::INFINITY, Colors::default(), |_| true, &mut out).unwrap();
            decoder.finish(Colors::default(), &mut out);
            out.remove(0).1.unwrap().into_image()
        };
        let (full, half) = (picture(None), picture(Some(w / 2)));
        assert_eq!((full.size, half.size, picture(Some(w)).size), ([w, h], [w / 2, h / 2], [w, h]));
        // Away from where the two colours meet.
        for (x, y) in [(8, 4), (30, 10), (80, 12), (120, 60)] {
            let (a, b) = (half.pixels[(y / 2) * (w / 2) + x / 2].to_array(), full.pixels[y * w + x].to_array());
            assert!(a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= 4), "at {x},{y}: {a:?} {b:?}");
        }
    }

    /// The media engine's pictures are the ones OpenH264 makes: H.264 leaves no room for
    /// others. (Skipped on a Mac without one it can use, as in a virtual machine.)
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_decodes_the_same_pictures_as_openh264() {
        let (track, samples) = encoded((192, 128), 6);
        let (mut hard, mut soft) = (hard::Decoder::new(&track, None).unwrap(), soft::Decoder::new(&track, None).unwrap());
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for (i, sample) in samples.iter().enumerate() {
            let (pts, later) = (i as f64, if i + 1 < samples.len() { i as f64 + 1.0 } else { f64::INFINITY });
            // The third is too late to show: it's told, and not made.
            hard.decode(sample, 4, pts, later, Colors::default(), |t| t != 2.0, &mut a).unwrap();
            soft.decode(sample, 4, pts, later, Colors::default(), |t| t != 2.0, &mut b).unwrap();
        }
        soft.finish(Colors::default(), &mut b);
        assert_eq!(a.iter().map(|(t, p)| (*t, p.is_some())).collect::<Vec<_>>(), (0..6).map(|i| (i as f64, i != 2)).collect::<Vec<_>>());
        assert_eq!(a.len(), b.len());
        for ((t, a), (_, b)) in a.into_iter().zip(b) {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let (glance, bars) = (a.glance().into_owned(), a.content_uv());
            let (a, b) = (a.into_image(), b.into_image());
            assert!(near(&a, &b, 1), "at {t}");
            assert_eq!(glance.size, a.size);
            assert_eq!(bars, Picture::Pixels(a).content_uv());
        }
    }

    /// Pictures come out in the order they show, however they were decoded, and none before
    /// one still to come.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_pictures_wait_for_the_ones_before_them() {
        let (track, samples) = encoded((128, 96), 4);
        let mut decoder = hard::Decoder::new(&track, None).unwrap();
        let mut out = Vec::new();
        // Decoded as B-frames are: the fourth picture before the two it's made of.
        let mut told = Vec::new();
        let times = [0.0, 3.0, 1.0, 2.0];
        for (i, sample) in samples.iter().enumerate() {
            let later = times[i + 1..].iter().copied().fold(f64::INFINITY, f64::min);
            decoder.decode(sample, 4, times[i], later, Colors::default(), |_| true, &mut out).unwrap();
            told.push(out.drain(..).map(|(t, _)| t).collect::<Vec<_>>());
        }
        assert_eq!(told, [vec![0.0], vec![], vec![1.0], vec![2.0, 3.0]]);
        // A seek forgets the ones waiting.
        decoder.decode(&samples[0], 4, 5.0, 4.0, Colors::default(), |_| true, &mut out).unwrap();
        decoder.reset(&track).unwrap();
        decoder.finish(Colors::default(), &mut out);
        assert!(out.is_empty());
    }

    /// `cargo test --release -- --ignored hard_and_soft_live --nocapture`: a real 1080p60
    /// video's first fragments, B-frames and all, through both decoders.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore]
    async fn hard_and_soft_live() {
        let dir = std::env::temp_dir().join("ytm-rs-video-live");
        std::fs::create_dir_all(&dir).unwrap();
        let visitor = crate::ytmapi::Api::new(&dir).visitor_data(false).await.unwrap();
        let http = crate::proxy::http();
        let stream = crate::innertube::video_stream(&http, "aqz-KE-bpKQ", &visitor, 1080).await.unwrap();
        let get = async |from: u64, to: u64| http.get(format!("{}&range={from}-{to}", stream.url)).header("User-Agent", &stream.user_agent).send().await.unwrap().error_for_status().unwrap().bytes().await.unwrap();
        let start = get(0, stream.index.1).await;
        let (track, fragments) = file_track(&start, &stream).unwrap();
        println!("{}x{}, {} fragments", stream.width, stream.height, fragments.len());
        let (mut hard, mut soft) = (hard::Decoder::new(&track, None).unwrap(), soft::Decoder::new(&track, None).unwrap());
        let (mut hard_took, mut soft_took, mut made) = (Duration::ZERO, Duration::ZERO, 0);
        let mut left = (VecDeque::new(), VecDeque::new());
        for f in &fragments[1..3] {
            let bytes = get(f.offset, f.offset + f.size as u64 - 1).await;
            let samples = parse_fragment(&bytes, &track);
            assert!(samples.windows(2).any(|w| w[1].pts < w[0].pts), "no B-frames in it");
            for (i, s) in samples.iter().enumerate() {
                let data = &bytes[s.at..s.at + s.size];
                let later = samples[i + 1..].iter().map(|s| s.pts).fold(f64::INFINITY, f64::min);
                let (mut a, mut b) = (Vec::new(), Vec::new());
                let since = std::time::Instant::now();
                hard.decode(data, track.nal_len, s.pts, later, track.colors, |_| true, &mut a).unwrap();
                hard_took += since.elapsed();
                let since = std::time::Instant::now();
                soft.decode(data, track.nal_len, s.pts, later, track.colors, |_| true, &mut b).unwrap();
                soft_took += since.elapsed();
                left.0.extend(a);
                left.1.extend(b);
                while !left.0.is_empty() && !left.1.is_empty() {
                    let (Some((t, a)), Some((u, b))) = (left.0.pop_front(), left.1.pop_front()) else { break };
                    assert_eq!(t, u);
                    made += 1;
                    if made % 60 == 1 {
                        // To the eye the same: some B-frames differ by a rounding here and there.
                        let (a, b) = (a.unwrap().into_image(), b.unwrap().into_image());
                        assert_eq!(a.size, b.size);
                        let off: u64 = a.pixels.iter().zip(&b.pixels).map(|(a, b)| u64::from(a.g().abs_diff(b.g()))).sum();
                        assert!(off < a.pixels.len() as u64 / 4, "at {t:.2} s: {off} over {} pixels", a.pixels.len());
                    }
                }
            }
        }
        println!("{made} pictures: {:.1} ms each from macOS, {:.1} ms from OpenH264", hard_took.as_secs_f64() * 1000.0 / made as f64, soft_took.as_secs_f64() * 1000.0 / made as f64);
        assert!(made > 200);
    }

    /// `cargo test --release -- --ignored vp9_live --nocapture`: a 1440p video's segments
    /// through the media engine, every picture of them, in order.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore]
    async fn vp9_live() {
        assert!(plays_vp9(), "this Mac has no VP9 decoder");
        let dir = std::env::temp_dir().join("ytm-rs-video-live");
        std::fs::create_dir_all(&dir).unwrap();
        let visitor = crate::ytmapi::Api::new(&dir).visitor_data(false).await.unwrap();
        let http = crate::proxy::http();
        let stream = crate::innertube::video_stream(&http, "aqz-KE-bpKQ", &visitor, 1440).await.unwrap();
        assert_eq!((stream.quality, stream.vp9), (1080, Some(Taller { height: 1440, quality: 1440 })));
        let playlist = crate::innertube::hls_video(&http, stream.hls.as_deref().unwrap(), &stream.user_agent, 1440, true).await.unwrap();
        let get = async |url: &str| http.get(url).header("User-Agent", &stream.user_agent).send().await.unwrap().error_for_status().unwrap().bytes().await.unwrap();
        let track = parse_track(find(&get(playlist.header.as_deref().unwrap()).await, &["moov"]).unwrap()).unwrap();
        let mut decoder = Decoder::new(&track, None).unwrap();
        let (mut out, mut asked) = (Vec::new(), 0);
        for (start, url) in &playlist.segments[8..10] {
            let bytes = get(url).await;
            let samples = parse_fragment(&bytes, &track);
            assert!((samples[0].pts - start).abs() < 0.1, "{} s in a segment at {start} s", samples[0].pts);
            for (i, s) in samples.iter().enumerate() {
                let later = samples.get(i + 1).map_or(f64::INFINITY, |s| s.pts);
                decoder.decode(&bytes[s.at..s.at + s.size], track.nal_len, s.pts, later, track.colors, |_| true, &mut out).unwrap();
            }
            asked += samples.len();
        }
        assert_eq!(out.len(), asked);
        assert!(out.windows(2).all(|w| w[0].0 < w[1].0));
        let picture = out.pop().unwrap().1.unwrap().into_image();
        assert_eq!(picture.size, [2560, 1440]);
    }

    /// Another quality takes over with its first picture that's due, not before.
    #[test]
    fn a_change_of_quality_waits_for_a_picture() {
        let status = Arc::new(AudioStatus::default());
        let player = |quality: u32| Player { shared: Arc::new(Shared { quality: quality.into(), ..Default::default() }), status: status.clone(), storyboard: None, most: quality, next: None, clock: Cell::new(None) };
        let (mut playing, new) = (player(1080), player(2160));
        let (was, next) = (playing.shared.clone(), new.shared.clone());
        was.frames.lock().unwrap().extend([blank(0.0), blank(1.0)]);
        playing.go_on_as(new);
        assert_eq!(playing.take_due().map(|f| f.pts), Some(0.0));
        next.frames.lock().unwrap().extend([blank(2.0), blank(3.0)]);
        status.position_ms.store(1_000, Ordering::Relaxed);
        assert_eq!((playing.take_due().map(|f| f.pts), playing.quality()), (Some(1.0), 1080));
        status.position_ms.store(2_000, Ordering::Relaxed);
        assert_eq!((playing.take_due().map(|f| f.pts), playing.quality()), (Some(2.0), 2160));
        assert!(was.stop.load(Ordering::Relaxed) && !next.stop.load(Ordering::Relaxed));
        // One that can't play is given up, picture or not, and this one plays on.
        let new = player(1440);
        new.shared.frames.lock().unwrap().push_back(blank(0.0));
        new.shared.failed.store(true, Ordering::Relaxed);
        playing.go_on_as(new);
        assert_eq!((playing.gave_up(), playing.gave_up(), playing.changes()), (Some(2160), None, false));
        // Nor does one that's no longer the one picked.
        playing.go_on_as(player(1440));
        assert!(!playing.stays(720) && !playing.changes() && playing.stays(2160));
        // It plays on if it can't itself, for the next to come.
        next.failed.store(true, Ordering::Relaxed);
        playing.go_on_as(player(720));
        assert!(!playing.failed() && playing.take_due().is_none());
        assert_eq!(playing.quality(), 720);
    }

    /// The engine's small steps don't show in the clock pictures go by; a seek does at once,
    /// and paused it says just what the engine does.
    #[test]
    fn the_pictures_clock_runs_evenly_and_follows_a_seek() {
        let status = Arc::new(AudioStatus::default());
        let player = Player { shared: Arc::default(), status: status.clone(), storyboard: None, most: 1080, next: None, clock: Cell::new(None) };
        status.position_ms.store(5_000, Ordering::Relaxed);
        assert_eq!(player.now(), 5.0);
        status.position_ms.store(5_010, Ordering::Relaxed);
        assert_eq!(player.now(), 5.01);
        status.playing.store(true, Ordering::Relaxed);
        let was = player.now();
        // The engine says 20 ms on from one look to the next.
        let told = status.position_smooth().as_secs_f64();
        status.position_ms.fetch_add(20, Ordering::Relaxed);
        let on = player.now() - was;
        assert!((0.0..0.015).contains(&on), "a step of {on} s, the engine from {told}");
        status.position_ms.store(60_000, Ordering::Relaxed);
        assert!((player.now() - 60.0).abs() < 0.3);
    }

    /// A header as YouTube's HLS has it for VP9: its setup, size and colours; one cut short is none.
    #[test]
    fn a_vp9_header_is_read() {
        let config = [1, 0, 0, 0, 0, 50, 0x82, 1, 1, 1, 0, 0];
        let mut entry = [0; 78];
        entry[24..28].copy_from_slice(&[10, 0, 5, 160]);
        let moov = |config: &[u8]| {
            let entry = [&entry[..], &boxed(b"vpcC", config)].concat();
            let stsd = [&u32s(&[0, 1])[..], &boxed(b"vp09", &entry)].concat();
            let minf = boxed(b"minf", &boxed(b"stbl", &boxed(b"stsd", &stsd)));
            boxed(b"trak", &boxed(b"mdia", &[boxed(b"mdhd", &u32s(&[0, 0, 0, 1000, 0, 0])), minf].concat()))
        };
        let track = parse_track(&moov(&config)).unwrap();
        assert_eq!((track.timescale, track.start, track.colors), (1000, 0, Colors::default()));
        assert_eq!(track.vp9, Some(Vp9 { config: config.to_vec(), size: [2560, 1440] }));
        let mut sd = config;
        (sd[6], sd[9]) = (0x83, 6);
        assert_eq!(parse_track(&moov(&sd)).unwrap().colors, Colors { full_range: true, bt601: true });
        assert!(parse_track(&moov(&config[..8])).is_none());
    }

    #[test]
    fn nal_units_get_start_codes() {
        let sample = [0, 0, 0, 2, 9, 9, 0, 0, 0, 1, 7];
        assert_eq!(soft::annex_b(&sample, 4), [0, 0, 0, 1, 9, 9, 0, 0, 0, 1, 7]);
        // Cut off: what's whole stays.
        assert_eq!(soft::annex_b(&sample[..9], 4), [0, 0, 0, 1, 9, 9]);
    }

    #[test]
    fn hls_pictures_become_samples_as_the_file_has_them() {
        // An access unit delimiter, an SPS after a 4-byte start code, a slice after a 3-byte one.
        let idr = [0, 0, 0, 1, 9, 0xf0, 0, 0, 0, 1, 0x67, 0x4d, 0, 0, 1, 0x65, 0x88, 0];
        let p = [0, 0, 1, 0x01, 0x9a];
        assert_eq!(split_annex_b(&idr), [&[9, 0xf0][..], &[0x67, 0x4d], &[0x65, 0x88]]);
        let units = [crate::hls::AccessUnit { pts: 0.5, dts: 0.45, data: idr.to_vec() }, crate::hls::AccessUnit { pts: 0.55, dts: 0.5, data: p.to_vec() }];
        let (bytes, samples) = hls_samples(&units, 0.05);
        assert_eq!(bytes, [0, 0, 0, 2, 9, 0xf0, 0, 0, 0, 2, 0x67, 0x4d, 0, 0, 0, 2, 0x65, 0x88, 0, 0, 0, 2, 0x01, 0x9a]);
        assert_eq!(samples, [Sample { at: 0, size: 18, pts: 0.45 }, Sample { at: 18, size: 6, pts: 0.55 - 0.05 }]);
        // Back to start codes for the decoder; a slice nothing refers to can be left out.
        assert_eq!(soft::annex_b(&bytes[18..], 4), [0, 0, 0, 1, 0x01, 0x9a]);
        assert!(disposable(&bytes[18..], 4) && !disposable(&bytes[..18], 4));
    }

    #[test]
    fn any_jump_outside_whats_decoded_starts_over_where_the_clock_is() {
        let fragments: Vec<Fragment> = (0..5).map(|i| Fragment { offset: i * 100, size: 100, start: i as f64 * 6.0 }).collect();
        // Playing along in fragment 1, frames ready from 7 s.
        assert_eq!(seek_target(&fragments, 1, 7.0, 7.0), None);
        // A skip of a few seconds on, into the next fragment: from there, not decoding
        // the rest of this one first.
        assert_eq!(seek_target(&fragments, 1, 12.5, 7.0), Some(2));
        // A few seconds back, inside what was decoded: over from that fragment.
        assert_eq!(seek_target(&fragments, 1, 4.0, 7.0), Some(0));
        // Just behind what's ready is no seek.
        assert_eq!(seek_target(&fragments, 1, 6.8, 7.0), None);
        // Past the last fragment, there's nothing further to go to.
        assert_eq!(seek_target(&fragments, 5, 29.0, 28.0), None);
    }

    #[test]
    fn only_pictures_nothing_is_made_from_can_be_left_out() {
        // Length-prefixed NAL units: a header byte each (ref_idc in bits 5-6, type below).
        let sample = |headers: &[u8]| headers.iter().flat_map(|&h| [0, 0, 0, 2, h, 0xAA]).collect::<Vec<u8>>();
        assert!(disposable(&sample(&[0x01]), 4)); // a B slice nothing refers to
        assert!(!disposable(&sample(&[0x21]), 4)); // a slice that's referred to
        assert!(!disposable(&sample(&[0x65]), 4)); // the picture a fragment starts from
        assert!(!disposable(&sample(&[0x06, 0x09]), 4)); // no picture at all
        assert!(!disposable(&sample(&[0x01, 0x41]), 4)); // one slice referred to
    }

    #[test]
    fn the_index_lists_fragments_from_after_itself() {
        // Version 0: id, timescale 1000, first pts 0, first offset 10, reserved, 2 references.
        let mut sidx = u32s(&[0, 1, 1000, 0, 10]);
        sidx.extend_from_slice(&[0, 0, 0, 2]);
        sidx.extend(u32s(&[500, 5000, 0, 700, 4000, 0]));
        let f = parse_index(&sidx, 100).unwrap();
        assert_eq!(f, [Fragment { offset: 110, size: 500, start: 0.0 }, Fragment { offset: 610, size: 700, start: 5.0 }]);
        assert_eq!(fragment_at(&f, 0.0), 0);
        assert_eq!(fragment_at(&f, 4.9), 0);
        assert_eq!(fragment_at(&f, 5.0), 1);
        assert_eq!(fragment_at(&f, 99.0), 1);
    }

    #[test]
    fn samples_show_in_display_order_with_the_first_at_zero() {
        // tfhd: no defaults. tfdt v0: base 0. trun: data offset, size and composition offset per sample.
        let tfhd = boxed(b"tfhd", &u32s(&[0, 1]));
        let tfdt = boxed(b"tfdt", &u32s(&[0, 0]));
        let flags = 0x1 | 0x200 | 0x800;
        let trun = boxed(b"trun", &u32s(&[flags, 2, 500, 10, 80, 20, 120]));
        let traf = boxed(b"traf", &[tfhd, tfdt, trun].concat());
        let moof = boxed(b"moof", &traf);
        let samples = parse_fragment(&moof, &track());
        // First: decode time 0 + 80 - start 80. Second: decode time 40 + 120 - 80.
        assert_eq!(samples, [Sample { at: 500, size: 10, pts: 0.0 }, Sample { at: 510, size: 20, pts: 0.08 }]);
    }

    #[test]
    fn a_fragment_cut_short_has_no_made_up_samples() {
        let moof = boxed(b"moof", &[0; 40]);
        assert!(parse_fragment(&moof[..20], &track()).is_empty());
        assert!(parse_fragment(&moof, &track()).is_empty());
    }

    /// A 160×90 frame, grey inside `inner` (in pixels) and black around it.
    fn framed(inner: egui::Rect) -> Picture {
        let (w, h) = (160, 90);
        let pixels = (0..w * h).map(|i| if inner.contains(egui::pos2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5)) { egui::Color32::from_gray(120) } else { egui::Color32::BLACK }).collect();
        Picture::Pixels(egui::ColorImage { size: [w, h], source_size: egui::vec2(w as f32, h as f32), pixels })
    }

    #[test]
    fn a_4_3_video_sent_as_16_9_has_its_side_bars_found() {
        // 120 of 160 wide: 20 px bars each side, plus 2 for their edge.
        let uv = framed(egui::Rect::from_min_max(egui::pos2(20.0, 0.0), egui::pos2(140.0, 90.0))).content_uv().unwrap();
        assert!((uv.left() - 22.0 / 160.0).abs() < 1e-4 && (uv.right() - 138.0 / 160.0).abs() < 1e-4, "{uv:?}");
        assert_eq!((uv.top(), uv.bottom()), (0.0, 1.0));
    }

    #[test]
    fn darkness_at_one_edge_or_all_over_isnt_bars() {
        // Dark down the left only: a dark scene, so nothing is cut.
        let uv = framed(egui::Rect::from_min_max(egui::pos2(30.0, 0.0), egui::pos2(160.0, 90.0))).content_uv().unwrap();
        assert_eq!(uv, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)));
        // All black: can't tell.
        assert_eq!(framed(egui::Rect::NOTHING).content_uv(), None);
    }
}
