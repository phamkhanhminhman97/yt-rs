//! macOS's own H.264 decoder (VideoToolbox), which uses the Mac's media engine (yt-rs).
//!
//! It hands over pictures in memory the GPU reads as it is (IOSurface), so the CPU never goes
//! through their pixels: `screen` turns them into colours on the GPU. They come in the order
//! they're decoded; here they wait for the ones shown before them.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::Mutex;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime, CMVideoFormatDescriptionCreateFromH264ParameterSets, kCMBlockBufferAssureMemoryNowFlag};
use objc2_core_video::{
    CVImageBuffer, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetIOSurface, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferIOSurfaceOpenGLTextureCompatibilityKey, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_io_surface::IOSurfaceRef;
use objc2_video_toolbox::{VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord, VTDecompressionSession, VTSessionCopyProperty, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, kVTInvalidSessionErr};

use super::{Colors, Picture, Planes, Track, nal_units, scaled_image, split_annex_b, sps_colors, to_image};

/// A picture as the decoder made it: light, and colour at half its size with u and v side by
/// side (NV12). Its memory goes back to the decoder once nothing holds it.
pub struct Surface {
    buffer: CFRetained<CVPixelBuffer>,
    colors: Colors,
}

// SAFETY: a pixel buffer may be used from any thread. It's only read once it's decoded.
unsafe impl Send for Surface {}

impl Surface {
    pub fn size(&self) -> [usize; 2] {
        [CVPixelBufferGetWidth(&self.buffer), CVPixelBufferGetHeight(&self.buffer)]
    }

    pub(super) fn colors(&self) -> Colors {
        self.colors
    }

    pub(super) fn io_surface(&self) -> Option<CFRetained<IOSurfaceRef>> {
        CVPixelBufferGetIOSurface(Some(&self.buffer))
    }

    /// Its pixels, for the CPU to read. `None` if they can't be had.
    fn read<R>(&self, f: impl FnOnce(&Planes) -> R) -> Option<R> {
        let b = &*self.buffer;
        // SAFETY: locked for reading only, and unlocked below; the slices don't outlive that.
        unsafe {
            if CVPixelBufferLockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly) != 0 {
                return None;
            }
            let plane = |i: usize| {
                let (at, stride) = (CVPixelBufferGetBaseAddressOfPlane(b, i), CVPixelBufferGetBytesPerRowOfPlane(b, i));
                (!at.is_null()).then(|| (std::slice::from_raw_parts(at.cast::<u8>(), stride * CVPixelBufferGetHeightOfPlane(b, i)), stride))
            };
            let out = plane(0).zip(plane(1)).map(|((y, y_stride), (uv, c_stride))| f(&Planes { size: self.size(), y, y_stride, u: uv, v: &uv[1..], c_stride, c_step: 2 }));
            CVPixelBufferUnlockBaseAddress(b, CVPixelBufferLockFlags::ReadOnly);
            out
        }
    }

    /// At 1/`step` of its size.
    pub fn image(&self, step: usize) -> egui::ColorImage {
        let made = if step > 1 { self.read(|p| scaled_image(p, step, self.colors)) } else { self.read(|p| to_image(p, self.colors)) };
        made.unwrap_or_else(|| egui::ColorImage::filled([1, 1], egui::Color32::BLACK))
    }
}

/// A decoded picture waiting for the ones shown before it: the soonest is the greatest, for
/// the heap to give it first.
struct Held {
    pts: f64,
    buffer: CFRetained<CVPixelBuffer>,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Held {}
impl PartialOrd for Held {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Held {
    fn cmp(&self, other: &Self) -> Ordering {
        other.pts.total_cmp(&self.pts)
    }
}

/// The picture of the sample being decoded, from the decoder's own thread.
type Slot = Mutex<Option<CFRetained<CVPixelBuffer>>>;

unsafe extern "C-unwind" fn decoded(slot: *mut c_void, _: *mut c_void, status: i32, _: VTDecodeInfoFlags, image: *mut CVImageBuffer, _: CMTime, _: CMTime) {
    // SAFETY: `slot` is the `Decoder`'s, which outlives its session; `image` is a picture or null.
    unsafe {
        let image = NonNull::new(image).filter(|_| status == 0).map(|i| CFRetained::retain(i));
        *(*slot.cast::<Slot>()).lock().unwrap() = image;
    }
}

struct Session {
    vt: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: nothing decodes meanwhile: each sample is waited for.
        unsafe { self.vt.invalidate() };
    }
}

impl Session {
    /// For a stream with these parameter sets (an SPS and a PPS at least).
    fn open(sets: &[Vec<u8>], slot: &Slot) -> anyhow::Result<Self> {
        let full_range = sets.iter().find_map(|s| sps_colors(s)).is_some_and(|c| c.full_range);
        let layout = if full_range { kCVPixelFormatType_420YpCbCr8BiPlanarFullRange } else { kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange };
        let pointers: Vec<NonNull<u8>> = sets.iter().map(|s| NonNull::from(&s[0])).collect();
        let sizes: Vec<usize> = sets.iter().map(Vec::len).collect();
        // SAFETY: every pointer is to something that lives through the call it's for, and what
        // each call makes is checked and then owned here. The callback's `slot` is boxed by the
        // `Decoder`, which drops the session first.
        unsafe {
            let mut format = null();
            let made = CMVideoFormatDescriptionCreateFromH264ParameterSets(None, sets.len(), NonNull::from(&pointers[0]), NonNull::from(&sizes[0]), 4, NonNull::from(&mut format));
            let format = NonNull::new(format.cast_mut()).filter(|_| made == 0).ok_or_else(|| anyhow::anyhow!("no H.264 setup macOS takes ({made})"))?;
            let format = CFRetained::from_raw(format);

            let (layout, yes, none) = (CFNumber::new_i32(layout as i32), CFBoolean::new(true), CFDictionary::<CFString, CFType>::empty());
            let keys = [kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferIOSurfaceOpenGLTextureCompatibilityKey];
            let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &[layout.as_ref(), none.as_ref(), yes.as_ref()]);
            let callback = VTDecompressionOutputCallbackRecord { decompressionOutputCallback: Some(decoded), decompressionOutputRefCon: std::ptr::from_ref(slot).cast_mut().cast() };
            let mut vt = null_mut();
            let made = VTDecompressionSession::create(None, &format, None, Some(attributes.as_opaque()), &raw const callback, NonNull::from(&mut vt));
            let vt = NonNull::new(vt).filter(|_| made == 0).ok_or_else(|| anyhow::anyhow!("macOS can't decode this video ({made})"))?;
            let session = Self { vt: CFRetained::from_raw(vt), format };
            log::info!("video: macOS decodes it {}", if session.on_the_media_engine() { "on the media engine" } else { "on the CPU" });
            Ok(session)
        }
    }

    fn on_the_media_engine(&self) -> bool {
        let mut value: *mut c_void = null_mut();
        // SAFETY: a property that's a boolean, copied into `value`, owned from there.
        unsafe {
            let got = VTSessionCopyProperty(self.vt.as_ref(), kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, None, (&raw mut value).cast());
            NonNull::new(value.cast::<CFBoolean>()).filter(|_| got == 0).is_some_and(|b| CFRetained::from_raw(b).value())
        }
    }

    /// Decodes one sample (its NAL units after their lengths in 4 bytes) before it returns.
    fn decode(&self, data: &[u8]) -> i32 {
        // SAFETY: as in `open`. The block buffer has memory of its own, which `data` is copied to.
        unsafe {
            let mut block = null_mut();
            let made = CMBlockBuffer::create_with_memory_block(None, null_mut(), data.len(), None, null(), 0, data.len(), kCMBlockBufferAssureMemoryNowFlag, NonNull::from(&mut block));
            let Some(block) = NonNull::new(block).filter(|_| made == 0) else { return made };
            let block = CFRetained::from_raw(block);
            let copied = CMBlockBuffer::replace_data_bytes(NonNull::from(&data[0]).cast(), &block, 0, data.len());
            if copied != 0 {
                return copied;
            }
            let (mut sample, size) = (null_mut(), data.len());
            let made = CMSampleBuffer::create_ready(None, Some(&block), Some(&self.format), 1, 0, null(), 1, &raw const size, NonNull::from(&mut sample));
            let Some(sample) = NonNull::new(sample).filter(|_| made == 0) else { return made };
            let sample = CFRetained::from_raw(sample);
            // No flags: every picture is out before it returns.
            self.vt.decode_frame(&sample, VTDecodeFrameFlags::empty(), null_mut(), null_mut())
        }
    }
}

pub struct Decoder {
    // Before `slot`, which its callback writes to: fields drop in this order.
    session: Option<Session>,
    /// The parameter sets the session is for.
    sets: Vec<Vec<u8>>,
    slot: Box<Slot>,
    waiting: BinaryHeap<Held>,
    /// Pictures come as pixels about this wide (an animated cover), not as they are.
    width: Option<usize>,
}

impl Decoder {
    pub(super) fn new(track: &Track, width: Option<usize>) -> anyhow::Result<Self> {
        let mut new = Self { session: None, sets: Vec::new(), slot: Box::default(), waiting: BinaryHeap::new(), width };
        // (HLS has none up front: its segments bring them.)
        let sets = split_annex_b(&track.params);
        if !sets.is_empty() {
            new.open(sets.into_iter().map(<[u8]>::to_vec).collect())?;
        }
        Ok(new)
    }

    fn open(&mut self, sets: Vec<Vec<u8>>) -> anyhow::Result<()> {
        // One at a time: the old one's memory goes first.
        self.session = None;
        self.session = Some(Session::open(&sets, &self.slot)?);
        self.sets = sets;
        Ok(())
    }

    /// Before starting over somewhere else, from a picture that needs none before it.
    pub(super) fn reset(&mut self, _: &Track) -> anyhow::Result<()> {
        self.waiting.clear();
        Ok(())
    }

    /// Decodes `sample`, shown at `pts`. Into `out` go the pictures it lets out, in the order
    /// they show, with nothing for one that isn't `wanted`: a picture goes once none still to
    /// be decoded shows before it. `later`: the soonest of those.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decode(&mut self, sample: &[u8], nal_len: usize, pts: f64, later: f64, colors: Colors, wanted: impl Fn(f64) -> bool, out: &mut Vec<(f64, Option<Picture>)>) -> anyhow::Result<()> {
        let (mut data, mut sets) = (Vec::with_capacity(sample.len() + 16), Vec::new());
        for nal in nal_units(sample, nal_len) {
            match nal[0] & 0x1f {
                // The setup, which the session is made with, and the marks between pictures.
                7 | 8 => sets.push(nal),
                9 => {}
                _ => {
                    data.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    data.extend_from_slice(nal);
                }
            }
        }
        let is = |kind: u8| sets.iter().any(|s| s[0] & 0x1f == kind);
        if is(7) && is(8) && !self.sets.iter().map(Vec::as_slice).eq(sets.iter().copied()) {
            self.open(sets.into_iter().map(<[u8]>::to_vec).collect())?;
        }
        if let Some(session) = self.session.as_ref().filter(|_| !data.is_empty()) {
            // A picture that can't be decoded is left out, as it was with OpenH264.
            let mut status = session.decode(&data);
            if status == kVTInvalidSessionErr {
                // macOS took the decoder back (the Mac slept, say).
                log::warn!("video: the decoder was gone, starting another");
                let sets = std::mem::take(&mut self.sets);
                self.open(sets)?;
                status = self.session.as_ref().map_or(0, |s| s.decode(&data));
            }
            if status != 0 {
                log::debug!("video: a picture at {pts:.2} s wasn't decoded ({status})");
            }
            if let Some(buffer) = self.slot.lock().unwrap().take() {
                self.waiting.push(Held { pts, buffer });
            }
        }
        while self.waiting.peek().is_some_and(|h| h.pts < later) {
            let Some(held) = self.waiting.pop() else { break };
            out.push((held.pts, wanted(held.pts).then(|| self.picture(held.buffer, colors))));
        }
        Ok(())
    }

    /// The ones still waiting, at the end of a clip.
    pub(super) fn finish(&mut self, colors: Colors, out: &mut Vec<(f64, Option<Picture>)>) {
        while let Some(held) = self.waiting.pop() {
            out.push((held.pts, Some(self.picture(held.buffer, colors))));
        }
    }

    fn picture(&self, buffer: CFRetained<CVPixelBuffer>, colors: Colors) -> Picture {
        let surface = Surface { buffer, colors };
        match self.width {
            Some(width) => Picture::Pixels(surface.image((surface.size()[0] / width).max(1))),
            None => Picture::Surface(surface),
        }
    }
}
