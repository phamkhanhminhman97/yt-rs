//! OpenH264, on the CPU: Windows' and Linux's decoder. (On macOS it's only built for the
//! tests, which hold `hard`'s pictures against it.)

use std::collections::BinaryHeap;

use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, DecoderConfig, Flush};
use openh264::formats::YUVSource;

use super::{Colors, Picture, Planes, Track, nal_units, scaled_image, to_image};

/// A sample's length-prefixed NAL units with start codes, as the decoder takes them.
pub(super) fn annex_b(sample: &[u8], nal_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(sample.len() + 16);
    for nal in nal_units(sample, nal_len) {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
    }
    out
}

/// Times as sorted on the way out of the decoder, which returns frames in display order.
#[derive(PartialEq)]
struct Pts(f64);
impl Eq for Pts {}
impl PartialOrd for Pts {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Pts {
    // Smallest first out of the heap.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0)
    }
}

fn open(track: &Track) -> anyhow::Result<openh264::decoder::Decoder> {
    // YouTube's H.264 has B-frames: flushing after every sample runs the decoder out of
    // picture buffers within a few frames.
    let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    let mut decoder = openh264::decoder::Decoder::with_api_config(OpenH264API::from_source(), config)?;
    for nal in openh264::nal_units(&track.params) {
        decoder.decode(nal)?;
    }
    Ok(decoder)
}

pub(super) fn planes<'a>(yuv: &'a DecodedYUV<'a>) -> Planes<'a> {
    let ((w, h), (y_stride, c_stride, _)) = (yuv.dimensions(), yuv.strides());
    Planes { size: [w, h], y: yuv.y(), y_stride, u: yuv.u(), v: yuv.v(), c_stride, c_step: 1 }
}

/// The picture, `width` wide or so when that's given.
fn picture(yuv: &DecodedYUV, width: Option<usize>, colors: Colors) -> Picture {
    let planes = planes(yuv);
    Picture::Pixels(match width {
        Some(width) => scaled_image(&planes, (planes.size[0] / width).max(1), colors),
        None => to_image(&planes, colors),
    })
}

pub struct Decoder {
    inner: openh264::decoder::Decoder,
    pending: BinaryHeap<Pts>,
    width: Option<usize>,
}

impl Decoder {
    /// `width`: pictures come about this wide (an animated cover) rather than whole.
    pub(super) fn new(track: &Track, width: Option<usize>) -> anyhow::Result<Self> {
        Ok(Self { inner: open(track)?, pending: BinaryHeap::new(), width })
    }

    /// Before starting over somewhere else, from a picture that needs none before it.
    pub(super) fn reset(&mut self, track: &Track) -> anyhow::Result<()> {
        self.inner = open(track)?;
        self.pending.clear();
        Ok(())
    }

    /// Decodes `sample`, shown at `pts`. Into `out` go the pictures it lets out, in the order
    /// they show, with nothing for one that isn't `wanted`. (OpenH264 sorts them itself, so
    /// it has no use for when the soonest one `later` shows.)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decode(&mut self, sample: &[u8], nal_len: usize, pts: f64, _later: f64, colors: Colors, wanted: impl Fn(f64) -> bool, out: &mut Vec<(f64, Option<Picture>)>) -> anyhow::Result<()> {
        self.pending.push(Pts(pts));
        // A picture that can't be decoded is left out.
        if let Ok(Some(yuv)) = self.inner.decode(&annex_b(sample, nal_len))
            && let Some(Pts(pts)) = self.pending.pop()
        {
            out.push((pts, wanted(pts).then(|| picture(&yuv, self.width, colors))));
        }
        Ok(())
    }

    /// The last few, which the decoder holds back for reordering, at the end of a clip.
    pub(super) fn finish(&mut self, colors: Colors, out: &mut Vec<(f64, Option<Picture>)>) {
        for yuv in self.inner.flush_remaining().unwrap_or_default() {
            let Some(Pts(pts)) = self.pending.pop() else { break };
            out.push((pts, Some(picture(&yuv, self.width, colors))));
        }
    }
}
