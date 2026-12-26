//! Parallel, seek-aware HTTP audio buffer.
//!
//! The file is split into fixed blocks fetched by a few concurrent range requests.
//! Workers always claim the first missing block at or after the one a reader is
//! waiting on, so playback start and seeks are served first and the rest fills in
//! around them. Reads of a missing block block until it arrives (or the download fails).
//!
//! An HLS stream (`Media::Segments`) is buffered the same way, a segment per block.
//!
//! Several readers may share one buffer (the audio engine opens a second, seekable
//! decoder when the user seeks); the download stops once the last reader is dropped.

use std::future::Future;
use std::io::{self, Read, Seek, SeekFrom};
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bytes::Bytes;

const BLOCK: u64 = 256 * 1024;
/// The first block is smaller: a decoder opens after a few hundred bytes, so playback
/// waits on this one alone, and it still holds seconds of audio while the next arrive.
const FIRST: u64 = 64 * 1024;
const WORKERS: usize = 4;
/// Tries per block before the download gives up, waiting a little longer each time
/// (about half a minute in all): long enough to ride out a dropped connection.
const RETRIES: u32 = 6;
/// A response that delivers nothing for this long is dead; a slow one that keeps
/// delivering is fine, however long the block takes.
const STALL: Duration = Duration::from_secs(20);
/// Fewer tries for a stream with another behind it (`Shared::gives_way`) that was told no.
const GIVES_WAY_RETRIES: u32 = 1;
/// googlevideo occasionally starts rejecting a URL partway through (HTTP 403);
/// a freshly resolved URL for the same video resumes the download.
pub(crate) const MAX_REFRESHES: u32 = 2;
/// A prefetch only fetches this much (~10 s of audio at 256 kbps, two HLS segments)
/// until playback actually opens it: enough to start at once, without holding a whole
/// extra song in memory.
const HEAD_BLOCKS: usize = 2;
/// Blocks past a prefetch's start that a peeking reader (`warm_at`) may have fetched. A
/// seek by the file's index needs one or two; one without (a WebM with no `Cues`) scans
/// forward block by block, and would fetch nearly the whole song for a Play that may not
/// come: past this, the peek gives up.
const PEEK_BLOCKS: usize = 3;
/// Files larger than this (about 20 minutes at 256 kbps: long mixes, whole albums in
/// one video) aren't kept whole. Each reader keeps a window around where it reads,
/// `AHEAD` blocks forward (about 5 minutes at 256 kbps) and `BEHIND` back; the rest is dropped and
/// fetched again if a seek goes back to it.
pub const WINDOWED_FROM: u64 = 40 * 1024 * 1024;
const AHEAD: usize = 40;
const BEHIND: usize = 8;
/// An HLS stream of more segments than this (some 5 minutes) has a window too, and one that
/// goes this far forward, about a minute (yt-rs): googlevideo turns away who asks for a
/// hundred of a video's segments within a second (`hurried`), its picture's counted.
const SEGMENTS_WHOLE: usize = 60;
const SEGMENTS_AHEAD: usize = 12;

/// Block `idx`'s first byte in a file.
fn block_start(idx: usize) -> u64 {
    if idx == 0 { 0 } else { FIRST + (idx as u64 - 1) * BLOCK }
}

/// The block holding byte `pos` of a file.
fn block_of(pos: u64) -> usize {
    if pos < FIRST { 0 } else { 1 + ((pos - FIRST) / BLOCK) as usize }
}

/// How many blocks a file of `total` bytes takes.
fn block_count(total: u64) -> usize {
    if total == 0 { 0 } else { block_of(total - 1) + 1 }
}

/// What a download fetches.
#[derive(Clone)]
pub enum Media {
    /// One file, in ranges: `FIRST` bytes, then `BLOCK`s.
    File(String),
    /// A podcast feed's file on its own server: the same ranges, asked for in a
    /// `Range` header (googlevideo's `&range=` means nothing there).
    Feed(String),
    /// An HLS playlist's segments, one block each.
    Segments(Vec<String>),
}

/// Resolves fresh URLs for the same video and format.
pub type Refresh = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = anyhow::Result<Media>> + Send>> + Send + Sync>;

/// Hears that a download was refused, and whether on every fresh URL too.
type OnRefused = Box<dyn FnOnce(bool) + Send>;

struct Inner {
    blocks: Vec<Option<Bytes>>,
    in_flight: Vec<bool>,
    /// Block a reader most recently needed; workers prioritize from here.
    want: usize,
    error: Option<String>,
    /// The download stopped on HTTP 403s that fresh URLs didn't get past.
    refused: bool,
    readers: usize,
    /// Set once a reader existed and all were dropped.
    cancelled: bool,
    /// Blocks the workers may fetch; lifted to all of them when a reader opens.
    limit: usize,
    /// Each open reader's id and the block it last read (windowed files keep only
    /// what's near these).
    wants: Vec<(u64, usize)>,
    windowed: bool,
    /// How many blocks forward that window goes.
    ahead: usize,
    /// Blocks fetched at least once, and how many: the download counts as finished
    /// once each was, even if a windowed file has dropped some since.
    ever: Vec<bool>,
    fetched: usize,
    /// `limit` as it began, which it goes back to after a look at a file nothing plays yet.
    head: usize,
    /// A reader that plays it has opened it.
    played: bool,
    /// Blocks past `limit` a peeking reader read (`StreamReader::peeking`), which the
    /// workers fetch too.
    peeked: Vec<usize>,
}

impl Inner {
    /// Whether block `i` belongs in memory now.
    fn in_window(&self, i: usize) -> bool {
        !self.windowed || self.wants.is_empty() || self.wants.iter().any(|&(_, w)| i + BEHIND >= w && i < w + self.ahead)
    }
}

enum Claim {
    Block(usize),
    /// Everything allowed so far is fetched or in flight; wait for the limit to lift.
    Wait,
    Done,
}

/// Stream buffers alive, for the `YTM_MEM` dev log.
pub static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for Shared {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub struct Shared {
    inner: Mutex<Inner>,
    ready: Condvar,
    pub total: u64,
    /// Track length reported by the stream metadata (0 if unknown).
    pub duration_ms: u64,
    /// YouTube's loudness for this stream, in dB above its -14 LUFS target.
    pub loudness_db: Option<f32>,
    /// That of the stream this one took over from (`carry_loudness`).
    carried: std::sync::OnceLock<f32>,
    /// Opus in WebM (or Ogg, a saved .opus); otherwise AAC in MP4, ADTS in HLS segments, or
    /// a saved .mp3.
    pub opus: bool,
    /// A podcast feed's file (`Media::Feed`): MP3 mostly, which seeks by estimate,
    /// since an exact seek in MP3 reads every frame before the spot.
    pub feed: bool,
    /// What the file's start shows it to be, where that's not what it was taken for (`saw`).
    seen: std::sync::OnceLock<crate::quality::Codec>,
    /// A visionOS file (`mark_visionos_file`): what YouTube may refuse past its start.
    visionos_file: std::sync::atomic::AtomicBool,
    /// `gives_way`.
    gives_way: std::sync::atomic::AtomicBool,
    /// HLS: each segment's start (s). Its blocks are the segments.
    pub segments: Option<Arc<[f64]>>,
    /// Flips to true once the download task has stopped (complete, failed or cancelled).
    done: tokio::sync::watch::Sender<bool>,
    /// Wakes waiting workers: `limit` lifted, a reader moved or left, or stopped.
    changed: tokio::sync::Notify,
    /// Set when the download fails, for lock-free checks on the audio callback thread.
    failed: Arc<std::sync::atomic::AtomicBool>,
    /// Told once when the download fails on HTTP 403s that fresh URLs didn't get past. Held
    /// while it runs: no other worker's failure is heard before it's done.
    on_refused: Mutex<Option<OnRefused>>,
    /// Told once when the download fails, whatever the cause, before a reader hears of it.
    /// Held while it runs, as `on_refused` is.
    on_failed: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// `on_refused` was told.
    refusal_told: std::sync::atomic::AtomicBool,
    /// What the audio is and where it came from, for Song info.
    info: std::sync::OnceLock<crate::quality::StreamInfo>,
}

impl Shared {
    /// A buffer for `total` bytes. `head_only` (a prefetch) fetches just the start until
    /// a reader opens it.
    pub fn new(total: u64, duration_ms: u64, loudness_db: Option<f32>, opus: bool, head_only: bool) -> Arc<Self> {
        Self::build(block_count(total), total, total > WINDOWED_FROM, duration_ms, loudness_db, opus, false, None, head_only)
    }

    /// A buffer for a podcast feed's file of `total` bytes.
    pub fn feed(total: u64, duration_ms: u64, head_only: bool) -> Arc<Self> {
        Self::build(block_count(total), total, total > WINDOWED_FROM, duration_ms, None, false, true, None, head_only)
    }

    /// A buffer for an HLS stream's segments, starting at `starts` (s).
    pub fn segmented(starts: Vec<f64>, duration_ms: u64, loudness_db: Option<f32>, head_only: bool) -> Arc<Self> {
        let windowed = starts.len() > SEGMENTS_WHOLE;
        Self::build(starts.len(), 0, windowed, duration_ms, loudness_db, false, false, Some(starts.into()), head_only)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(n: usize, total: u64, windowed: bool, duration_ms: u64, loudness_db: Option<f32>, opus: bool, feed: bool, segments: Option<Arc<[f64]>>, head_only: bool) -> Arc<Self> {
        let limit = if head_only { HEAD_BLOCKS.min(n) } else { n };
        LIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Arc::new(Self {
            inner: Mutex::new(Inner {
                blocks: vec![None; n],
                in_flight: vec![false; n],
                want: 0,
                error: None,
                refused: false,
                readers: 0,
                cancelled: false,
                limit,
                wants: Vec::new(),
                windowed,
                ahead: if segments.is_some() { SEGMENTS_AHEAD } else { AHEAD },
                ever: vec![false; n],
                fetched: 0,
                head: limit,
                played: false,
                peeked: Vec::new(),
            }),
            ready: Condvar::new(),
            total,
            duration_ms,
            loudness_db,
            carried: std::sync::OnceLock::new(),
            opus,
            feed,
            seen: std::sync::OnceLock::new(),
            visionos_file: std::sync::atomic::AtomicBool::new(false),
            gives_way: std::sync::atomic::AtomicBool::new(false),
            segments,
            done: tokio::sync::watch::Sender::new(false),
            changed: tokio::sync::Notify::new(),
            failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            on_refused: Mutex::new(None),
            on_failed: Mutex::new(None),
            refusal_told: std::sync::atomic::AtomicBool::new(false),
            info: std::sync::OnceLock::new(),
        })
    }

    /// Says what the file's start shows it to be, once: a podcast's file, which was taken
    /// for what its address ends in before any of it was read.
    fn saw(&self, codec: crate::quality::Codec) {
        let _ = self.seen.set(codec);
    }

    /// What the file's start showed it to be (`saw`), once a decoder has opened it.
    pub fn seen(&self) -> Option<crate::quality::Codec> {
        self.seen.get().copied()
    }

    /// It's the visionOS player's file, not its HLS or another source's stream.
    pub fn mark_visionos_file(&self) {
        self.visionos_file.store(true, std::sync::atomic::Ordering::Release);
    }

    pub fn visionos_file(&self) -> bool {
        self.visionos_file.load(std::sync::atomic::Ordering::Acquire)
    }

    /// There's a slower source behind this one that does as well: the download gets one
    /// fresh URL, and goes on record however it fails (`on_refused`), so the song goes on
    /// from there.
    pub fn gives_way(&self) {
        self.gives_way.store(true, std::sync::atomic::Ordering::Release);
    }

    /// This stream goes on with a song that played from another one, whose loudness
    /// was `db`: it's the same recording, and is brought to the same level.
    pub fn carry_loudness(&self, db: f32) {
        let _ = self.carried.set(db);
    }

    /// How loud the song is for normalization: by YouTube's figure for this stream, or for
    /// the one it took over from.
    pub fn loudness(&self) -> Option<f32> {
        self.loudness_db.or_else(|| self.carried.get().copied())
    }

    /// Says what the audio is, once.
    pub fn set_info(&self, info: crate::quality::StreamInfo) {
        let _ = self.info.set(info);
    }

    pub fn info(&self) -> Option<&crate::quality::StreamInfo> {
        self.info.get()
    }

    /// A buffer that already holds the whole file (one kept in the cache).
    pub fn from_bytes(data: Vec<u8>, duration_ms: u64, loudness_db: Option<f32>) -> Arc<Self> {
        let total = data.len() as u64;
        let data = Bytes::from(data);
        // A saved song is AAC in an .m4a, MP3, or Opus: an .opus (Ogg), or WebM as YouTube
        // sent it. The decoder tells MP3 from AAC by the file's start.
        let opus = opus_container(&data);
        let shared = Self::new(total, duration_ms, loudness_db, opus, false);
        let n = shared.inner.lock().unwrap().blocks.len();
        let blocks: Vec<Option<Bytes>> = (0..n).map(|i| Some(data.slice(block_start(i) as usize..block_start(i + 1).min(total) as usize))).collect();
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.blocks = blocks;
            inner.windowed = false;
            inner.ever = vec![true; n];
            inner.fetched = n;
        }
        shared.done.send_replace(true);
        shared
    }

    /// The whole file, once every block has arrived (a download nobody's reading).
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap();
        let mut out = Vec::with_capacity(self.total as usize);
        for b in &inner.blocks {
            out.extend_from_slice(b.as_ref()?);
        }
        Some(out)
    }

    /// Every block is in memory: readers never wait and the buffer can be replayed.
    pub fn is_complete(&self) -> bool {
        self.inner.lock().unwrap().blocks.iter().all(Option::is_some)
    }

    /// How much of the song's start is in memory, unbroken: reading that far won't wait
    /// on the download. (Estimated from its bytes, outside HLS.)
    pub fn head_in_memory(&self) -> Duration {
        let inner = self.inner.lock().unwrap();
        let n = inner.blocks.iter().take_while(|b| b.is_some()).count();
        let secs = match &self.segments {
            _ if n == inner.blocks.len() => self.duration_ms as f64 / 1000.0,
            Some(starts) => starts.get(n).copied().unwrap_or(0.0),
            None => block_start(n) as f64 / self.total.max(1) as f64 * self.duration_ms as f64 / 1000.0,
        };
        Duration::from_secs_f64(secs.max(0.0))
    }

    /// How much of the song from `at` on is in memory, unbroken, as `head_in_memory` has it
    /// from the start. `at` is where the last reader to read was placed: in a file, that
    /// says which block it's in.
    pub fn in_memory_from(&self, at: Duration) -> Duration {
        let inner = self.inner.lock().unwrap();
        let first = match &self.segments {
            Some(starts) => starts.partition_point(|&s| s <= at.as_secs_f64()).saturating_sub(1),
            None => inner.want,
        };
        let n = inner.blocks.iter().skip(first).take_while(|b| b.is_some()).count();
        let (length, end) = (Duration::from_millis(self.duration_ms), first + n);
        if n == 0 {
            return Duration::ZERO;
        }
        if end >= inner.blocks.len() {
            return length.saturating_sub(at);
        }
        match &self.segments {
            Some(starts) => Duration::from_secs_f64((starts[end] - at.as_secs_f64()).max(0.0)),
            // Less the block it's in, which it may be at the end of.
            None => length.mul_f64((block_start(end) - block_start(first + 1)) as f64 / self.total.max(1) as f64),
        }
    }

    /// Wait up to `max_wait` for the first `HEAD_BLOCKS` (~320 KB / ~10 s at 256 kbps, or
    /// two HLS segments) to land in memory, so a staged gapless track doesn't stall the
    /// audio callback on the network right after handoff.
    pub fn warm_head(&self, max_wait: Duration) {
        let deadline = std::time::Instant::now() + max_wait;
        let mut inner = self.inner.lock().unwrap();
        let need = HEAD_BLOCKS.min(inner.blocks.len());
        while !inner.cancelled && inner.error.is_none() && (0..need).any(|i| inner.blocks[i].is_none()) {
            let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
                break;
            };
            let (guard, res) = self.ready.wait_timeout(inner, left).unwrap();
            inner = guard;
            if res.timed_out() {
                break;
            }
        }
    }

    /// Wait until the download stops, however it ends.
    pub async fn finished(&self) {
        let _ = self.done.subscribe().wait_for(|d| *d).await;
    }

    /// Wait until it's done for now: the download stopped, or (yt-rs) all of a windowed one that
    /// belongs in memory yet is there.
    pub async fn settled(&self) {
        let full = async {
            while self.filling() {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        };
        tokio::select! {
            () = self.finished() => {}
            () = full => {}
        }
    }

    /// Whether its last `length` is in memory, all of it (yt-rs).
    pub fn end_in_memory(&self, length: Duration) -> bool {
        let Some(starts) = &self.segments else { return self.is_complete() };
        let from = (self.duration_ms as f64 / 1000.0 - length.as_secs_f64()).max(0.0);
        // And the segment before: a seek there may begin in it (`HlsSource::try_seek`).
        let first = starts.partition_point(|&s| s <= from).saturating_sub(2);
        self.inner.lock().unwrap().blocks[first..].iter().all(Option::is_some)
    }

    /// Why the download stopped early, if it failed.
    pub fn error(&self) -> Option<String> {
        self.inner.lock().unwrap().error.clone()
    }

    /// The download failed on HTTP 403s that fresh URLs didn't get past.
    pub fn refused(&self) -> bool {
        self.inner.lock().unwrap().refused
    }

    /// Runs `f` when the download fails on HTTP 403s that fresh URLs didn't get past, as
    /// it fails: before a reader hears of it. One that `gives_way` tells of any failure,
    /// and `f` hears whether it was that.
    pub fn on_refused(&self, f: impl FnOnce(bool) + Send + 'static) {
        *self.on_refused.lock().unwrap() = Some(Box::new(f));
    }

    /// Runs `f` when the download fails, as it fails: before a reader hears of it.
    pub fn on_failed(&self, f: impl FnOnce() + Send + 'static) {
        *self.on_failed.lock().unwrap() = Some(Box::new(f));
    }

    /// `on_refused` was told: this download's refusal is on record.
    pub fn refusal_told(&self) -> bool {
        self.refusal_told.load(std::sync::atomic::Ordering::Acquire)
    }

    /// A block a reader may need now is still to come (a windowed file counts only its
    /// window): downloads in the background make way for it.
    pub fn filling(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        !inner.cancelled && inner.error.is_none() && (0..inner.limit).any(|i| inner.blocks[i].is_none() && inner.in_window(i))
    }

    /// Stopped with `cancel`: skipped, or a prefetch that was superseded.
    pub fn cancelled(&self) -> bool {
        self.inner.lock().unwrap().cancelled
    }

    /// Stop downloading (e.g. a prefetch that was superseded).
    pub fn cancel(&self) {
        self.inner.lock().unwrap().cancelled = true;
        self.ready.notify_all();
        self.changed.notify_waiters();
    }

    /// Interrupt all the workers, including requests and retries already in progress.
    async fn stopped(&self) {
        loop {
            // Register before checking, so a stop between the check and await is seen.
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let inner = self.inner.lock().unwrap();
                if inner.cancelled || inner.error.is_some() {
                    return;
                }
            }
            changed.await;
        }
    }

    /// The next block to fetch.
    fn claim(&self) -> Claim {
        let mut inner = self.inner.lock().unwrap();
        if inner.cancelled || inner.error.is_some() {
            return Claim::Done;
        }
        let n = inner.blocks.len();
        let start = inner.want.min(n.saturating_sub(1));
        let mut missing = false;
        for i in (start..n).chain(0..start) {
            if inner.blocks[i].is_some() || inner.in_flight[i] {
                continue;
            }
            missing = true;
            if (i < inner.limit || inner.peeked.contains(&i)) && inner.in_window(i) {
                inner.in_flight[i] = true;
                return Claim::Block(i);
            }
        }
        // A windowed file may need dropped blocks again while it's being read.
        if missing || (inner.windowed && inner.readers > 0) { Claim::Wait } else { Claim::Done }
    }

    fn put(&self, idx: usize, data: Bytes) {
        let mut inner = self.inner.lock().unwrap();
        inner.blocks[idx] = Some(data);
        inner.in_flight[idx] = false;
        if !std::mem::replace(&mut inner.ever[idx], true) {
            inner.fetched += 1;
            if inner.fetched == inner.blocks.len() {
                self.done.send_replace(true);
            }
        }
        if inner.windowed && !inner.wants.is_empty() {
            // The first stays: a seek's new decoder opens on it, and shouldn't have to fetch it
            // again.
            for i in 1..inner.blocks.len() {
                if inner.blocks[i].is_some() && !inner.in_window(i) {
                    inner.blocks[i] = None;
                }
            }
        }
        self.ready.notify_all();
    }

    /// Lock-free flag that flips to true if this download fails partway through.
    pub fn failed_flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.failed.clone()
    }

    /// `for_good`: refused on every fresh URL too, which `on_refused` hears of.
    fn fail(&self, err: String, refused: bool, for_good: bool) {
        log::error!("download failed: {err}");
        // Told first, and any other worker's failure waits for it: the song may be reopened
        // as soon as its reader hears.
        let mut hook = self.on_refused.lock().unwrap();
        if (for_good || self.gives_way.load(std::sync::atomic::Ordering::Acquire)) && let Some(tell) = hook.take() {
            tell(for_good);
            self.refusal_told.store(true, std::sync::atomic::Ordering::Release);
        }
        drop(hook);
        let mut hook = self.on_failed.lock().unwrap();
        if let Some(tell) = hook.take() {
            tell();
        }
        drop(hook);
        FAIL_FROM.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        self.failed.store(true, std::sync::atomic::Ordering::Release);
        let mut inner = self.inner.lock().unwrap();
        inner.error = Some(err);
        inner.refused = refused;
        drop(inner);
        self.ready.notify_all();
        self.changed.notify_waiters();
    }

    /// `put`, for other modules' tests.
    #[cfg(test)]
    pub fn put_for_test(&self, idx: usize, data: Bytes) {
        self.put(idx, data);
    }

    /// `data`, the whole file, in the blocks it comes in, for other modules' tests.
    #[cfg(test)]
    pub fn split_for_test(&self, data: &[u8]) -> Vec<Bytes> {
        let n = self.inner.lock().unwrap().blocks.len();
        (0..n).map(|i| Bytes::copy_from_slice(&data[block_start(i) as usize..(block_start(i + 1) as usize).min(data.len())])).collect()
    }

    /// `fail`, for other modules' tests.
    #[cfg(test)]
    pub fn fail_for_test(&self, err: &str, refused: bool, for_good: bool) {
        self.fail(err.into(), refused, for_good);
    }

    fn range(&self, idx: usize) -> (u64, u64) {
        (block_start(idx), block_start(idx + 1).min(self.total) - 1)
    }
}

/// The current URLs plus how many times they have been replaced.
struct UrlSlot {
    url: tokio::sync::Mutex<(Media, u32)>,
    refresh: Option<Refresh>,
    /// Segments the buffer has: fresh ones must be the same.
    segments: Option<usize>,
    /// How many times it may be replaced.
    most: u32,
}

impl UrlSlot {
    /// Replace the URL if `seen` is still current; returns false when out of refreshes.
    async fn renew(&self, seen: u32) -> bool {
        let mut slot = self.url.lock().await;
        if slot.1 != seen {
            return true; // another worker already refreshed it
        }
        let Some(refresh) = self.refresh.as_ref() else { return false };
        if slot.1 >= self.most {
            log::warn!("stream URL still refused after {} refresh(es)", self.most);
            return false;
        }
        match refresh().await {
            // The buffer is laid out for the stream it started with.
            Ok(Media::Segments(urls)) if Some(urls.len()) != self.segments => {
                log::warn!("stream URL refresh: {} segments for a buffer of {:?}", urls.len(), self.segments);
                false
            }
            Ok(media) if std::mem::discriminant(&media) != std::mem::discriminant(&slot.0) => {
                log::warn!("stream URL refresh: the media type changed");
                false
            }
            Ok(media) => {
                log::info!("stream URL refreshed after 403");
                *slot = (media, slot.1 + 1);
                true
            }
            Err(e) => {
                log::warn!("stream URL refresh failed: {e:#}");
                false
            }
        }
    }

    /// Moves a stream that `tried_host` couldn't be reached on, or that sent nothing from
    /// there, to the other host its URLs name (`second_host`): a file's URL, or all of an
    /// HLS stream's segments. True when it's on another host now, by this or another
    /// worker's doing; false when there's none left to try.
    async fn fall_back(&self, tried_host: &str) -> bool {
        let mut slot = self.url.lock().await;
        let urls: &mut [String] = match &mut slot.0 {
            Media::File(url) => std::slice::from_mut(url),
            Media::Segments(urls) => urls,
            Media::Feed(_) => return false,
        };
        if !urls.iter().any(|u| host_of(u) == Some(tried_host)) {
            return true;
        }
        // All of them or none: segments on two hosts would be two streams to keep track of.
        let Some(next) = urls.iter().map(|u| second_host(u)).collect::<Option<Vec<String>>>() else { return false };
        log::warn!("stream host unreachable or not answering, trying the other one YouTube named");
        urls.clone_from_slice(&next);
        true
    }
}

fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    rest.split(['/', ':', '?']).next()
}

/// The same googlevideo URL on the second host YouTube names for it (#342), as its web
/// player falls back to: `mn` lists the server cluster of the host the URL is on and a
/// second one, `fvip` which server of that second one ("rr{fvip}---{mn[1]}"). `None` for
/// any other URL, and for one already there.
pub(crate) fn second_host(url: &str) -> Option<String> {
    let host = host_of(url)?;
    if !host.ends_with(".googlevideo.com") {
        return None;
    }
    // In the query ("&mn=…"), or in the path as HLS segments have them ("/mn/…/").
    let param = |name: &str| {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).or_else(|| {
            let mut parts = path.split('/');
            parts.find(|p| *p == name)?;
            parts.next()
        })
    };
    // Commas come percent-encoded too ("sn-a%2Csn-b").
    let mn = param("mn")?.replace("%2C", ",").replace("%2c", ",");
    let cluster = mn.split(',').nth(1)?;
    let server = param("fvip")?;
    let fits = |s: &str, ok: fn(char) -> bool| !s.is_empty() && s.chars().all(ok);
    if !cluster.starts_with("sn-") || !fits(cluster, |c| c.is_ascii_alphanumeric() || c == '-') || !fits(server, |c| c.is_ascii_digit()) {
        return None;
    }
    let next = format!("rr{server}---{cluster}.googlevideo.com");
    (next != host).then(|| url.replacen(&format!("//{host}"), &format!("//{next}"), 1))
}

/// A host that can't be reached, or that took the request and sent nothing for `STALL`
/// (a broken cache, a blackholed address): the second host is worth a try at once.
fn unresponsive(e: &anyhow::Error) -> bool {
    e.is::<Stalled>() || e.downcast_ref::<reqwest::Error>().is_some_and(reqwest::Error::is_connect)
}

/// Nothing came for this long (`STALL`).
#[derive(Debug)]
struct Stalled(Duration);

impl std::fmt::Display for Stalled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "no data for {} s", self.0.as_secs())
    }
}

impl std::error::Error for Stalled {}

/// The buffer a background download makes way for (the playing song's), if any.
pub type Ahead = Arc<dyn Fn() -> Option<Arc<Shared>> + Send + Sync>;

/// Download into `shared` with parallel range requests; returns when complete,
/// failed, or every reader was dropped.
pub async fn download(http: reqwest::Client, media: Media, ua: String, shared: Arc<Shared>, refresh: Option<Refresh>) {
    download_behind(http, media, ua, shared, refresh, None).await;
}

/// `download`, but before each block it waits while `ahead`'s buffer still has blocks
/// to come that a reader may need: the playing song gets the bandwidth first.
pub async fn download_behind(http: reqwest::Client, media: Media, ua: String, shared: Arc<Shared>, refresh: Option<Refresh>, ahead: Option<Ahead>) {
    run(http, media, ua, shared, refresh, ahead).await;
}

/// `http`: the client the stream's URLs were resolved with.
async fn run(http: reqwest::Client, media: Media, ua: String, shared: Arc<Shared>, refresh: Option<Refresh>, ahead: Option<Ahead>) {
    let segments = shared.segments.as_ref().map(|s| s.len());
    let gives_way = shared.gives_way.load(std::sync::atomic::Ordering::Acquire);
    let most = if gives_way { 1 } else { MAX_REFRESHES };
    let slot = Arc::new(UrlSlot { url: tokio::sync::Mutex::new((media, 0)), refresh, segments, most });
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..WORKERS {
        let (http, ua, shared, slot, ahead) = (http.clone(), ua.clone(), shared.clone(), slot.clone(), ahead.clone());
        set.spawn(async move {
            loop {
                if let Some(ahead) = &ahead {
                    while ahead().is_some_and(|s| !Arc::ptr_eq(&s, &shared) && s.filling()) {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
                // Registered before claiming, so a change in between isn't missed.
                let changed = shared.changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let idx = match shared.claim() {
                    Claim::Block(idx) => idx,
                    Claim::Wait => {
                        changed.await;
                        continue;
                    }
                    Claim::Done => break,
                };
                let (a, b) = if segments.is_none() { shared.range(idx) } else { (0, 0) };
                let what = if segments.is_some() { format!("segment {idx}") } else { format!("range {a}-{b}") };
                let mut attempt = 0;
                loop {
                    let (url, range, version) = {
                        let slot = slot.url.lock().await;
                        match &slot.0 {
                            Media::File(url) => (format!("{url}&range={a}-{b}"), Range::Param(a, b), slot.1),
                            Media::Feed(url) => (url.clone(), Range::Header(a, b), slot.1),
                            Media::Segments(urls) => (urls[idx].clone(), Range::Whole, slot.1),
                        }
                    };
                    let res = if idx >= FAIL_FROM.load(std::sync::atomic::Ordering::Relaxed) {
                        Err(anyhow::anyhow!("simulated network failure"))
                    } else if segments.is_none() && idx >= REFUSE_FROM.load(std::sync::atomic::Ordering::Relaxed) {
                        Err(anyhow::Error::new(SimulatedRefusal))
                    } else {
                        // A refreshed URL is tied to the address that resolved it, which is the
                        // current shared client's (a proxy may have switched exits since).
                        let client = if version == 0 { http.clone() } else { crate::proxy::http() };
                        fetch(&client, &url, &ua, range).await
                    };
                    match res {
                        Ok(data) => {
                            shared.put(idx, data);
                            break;
                        }
                        Err(e) if is_forbidden(&e) && slot.renew(version).await => {}
                        // A host that can't be reached (one blocked by name) or that sends
                        // nothing (a broken ISP cache) won't do better on a retry: its URL's
                        // second host, at once.
                        Err(e) if unresponsive(&e) && slot.fall_back(host_of(&url).unwrap_or_default()).await => {
                            log::warn!("{what}: {e:#}");
                        }
                        // Told no, one that gives way soon does. A lost connection is waited
                        // out as ever: the source behind it needs that too.
                        Err(e) if attempt < if gives_way && answered(&e) { GIVES_WAY_RETRIES } else { RETRIES } && !is_forbidden(&e) => {
                            attempt += 1;
                            log::warn!("{what}: {e:#} (retry {attempt})");
                            let wait = Duration::from_millis(400 * (attempt * attempt) as u64);
                            tokio::time::sleep(if hurried(&e) { wait.max(HURRIED_WAIT) } else { wait }).await;
                        }
                        Err(e) => {
                            // How many fresh URLs were tried tells a URL that keeps being
                            // refused (the player's URLs, the address) from a one-off.
                            let refreshed = slot.url.lock().await.1;
                            let refused = is_forbidden(&e);
                            let tail = if refused { format!(" after {refreshed} URL refresh(es)") } else { String::new() };
                            // Only a source whose every fresh URL was refused too goes on record:
                            // a refresh that failed or came back different says nothing of it.
                            shared.fail(format!("{what}: {e:#}{tail}"), refused, refused && refreshed >= most);
                            return;
                        }
                    }
                }
            }
        });
    }
    let stopped = shared.stopped();
    tokio::pin!(stopped);
    loop {
        tokio::select! {
            _ = &mut stopped => {
                // Waiting for the workers to finish by themselves can keep a skipped
                // song alive indefinitely (a server trickling data, a URL refresh).
                // Drain them before reporting completion, releasing their buffers too.
                set.shutdown().await;
                break;
            }
            next = set.join_next() => {
                if next.is_none() {
                    break;
                }
            }
        }
    }
    shared.done.send_replace(true);
}

/// A server's answer (a 404, a 503), rather than none.
fn answered(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>().is_some_and(|e| e.status().is_some())
}

/// googlevideo's answer (a 401) to more than a hundred requests for a video within a second
/// (yt-rs; measured Dec 2026). It lets up after a second without any, not while it's still asked.
pub(crate) fn hurried(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>().and_then(reqwest::Error::status) == Some(reqwest::StatusCode::UNAUTHORIZED)
}

pub(crate) const HURRIED_WAIT: Duration = Duration::from_millis(1500);

pub(crate) fn is_forbidden(e: &anyhow::Error) -> bool {
    e.is::<SimulatedRefusal>()
        || e.downcast_ref::<reqwest::Error>()
            .and_then(reqwest::Error::status)
            .is_some_and(|s| s == reqwest::StatusCode::FORBIDDEN)
}

/// `YTM_STREAM_REFUSE`'s answer: what googlevideo says to a range it won't serve.
#[derive(Debug)]
struct SimulatedRefusal;

impl std::fmt::Display for SimulatedRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("HTTP status client error (403 Forbidden) (simulated)")
    }
}

impl std::error::Error for SimulatedRefusal {}

/// Dev hook: YTM_STREAM_FAIL=<block> makes the first download fail from that block on,
/// as if the connection died mid-song; later downloads work.
static FAIL_FROM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Dev hook: YTM_STREAM_REFUSE=<block> answers every file stream's ranges from that
/// block on with HTTP 403, fresh URLs too, as YouTube does past 1 MiB (in block 4) where
/// it wants a PO token for the visionOS player's URLs. HLS segments get through.
static REFUSE_FROM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

pub fn init_dev_hooks() {
    if let Some(b) = std::env::var("YTM_STREAM_FAIL").ok().and_then(|v| v.parse().ok()) {
        FAIL_FROM.store(b, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(b) = std::env::var("YTM_STREAM_REFUSE").ok().and_then(|v| v.parse().ok()) {
        REFUSE_FROM.store(b, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The bytes `a`-`b` a request asks for, and how.
#[derive(Clone, Copy)]
enum Range {
    /// googlevideo's `&range=a-b`, already in the URL.
    Param(u64, u64),
    /// An HTTP `Range` header, which the server must honor (206).
    Header(u64, u64),
    /// A whole segment, its length unknown.
    Whole,
}

/// A range comes back with exactly its length; a segment's isn't known.
async fn fetch(http: &reqwest::Client, url: &str, ua: &str, range: Range) -> anyhow::Result<Bytes> {
    let stalled = || anyhow::Error::new(Stalled(STALL));
    let mut req = http.get(url).header("User-Agent", ua);
    if let Range::Header(a, b) = range {
        req = req.header("Range", format!("bytes={a}-{b}"));
    }
    // Errors leave the URL out: it carries the client's IP address and signatures (logs).
    let mut resp = tokio::time::timeout(STALL, req.send())
        .await
        .map_err(|_| stalled())?
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    if matches!(range, Range::Header(..)) {
        anyhow::ensure!(resp.status() == reqwest::StatusCode::PARTIAL_CONTENT, "the server sent the whole file, not a range");
    }
    let expect = match range {
        Range::Param(a, b) | Range::Header(a, b) => Some(b - a + 1),
        Range::Whole => None,
    };
    let mut buf = bytes::BytesMut::with_capacity(expect.or(resp.content_length()).unwrap_or(0) as usize);
    while let Some(chunk) = tokio::time::timeout(STALL, resp.chunk()).await.map_err(|_| stalled())?.map_err(reqwest::Error::without_url)? {
        buf.extend_from_slice(&chunk);
    }
    if let Some(expect) = expect {
        anyhow::ensure!(buf.len() as u64 == expect, "short read: {} of {expect} bytes", buf.len());
    }
    Ok(buf.freeze())
}

/// Whether a file starting with `head` is Opus as this app plays it: in WebM (where what
/// it holds isn't told this early: one that isn't Opus doesn't open), or in an Ogg whose
/// first packet says so. An Ogg holding something else (FLAC) is for the decoder to tell.
pub fn opus_container(head: &[u8]) -> bool {
    if head.starts_with(b"OggS") {
        return head.get(26).and_then(|&n| head.get(27 + n as usize..)).is_some_and(|packet| packet.starts_with(b"OpusHead"));
    }
    head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
}

/// Where a podcast feed's file ends up after its redirects (trackers, mostly), and its
/// size: asked with a one-byte range, which also shows the server serves ranges.
pub async fn probe_feed(http: &reqwest::Client, url: &str, ua: &str) -> anyhow::Result<(String, u64)> {
    let resp = tokio::time::timeout(STALL, http.get(url).header("User-Agent", ua).header("Range", "bytes=0-0").send())
        .await
        .map_err(|_| anyhow::anyhow!("the podcast's server didn't answer"))?
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    anyhow::ensure!(resp.status() == reqwest::StatusCode::PARTIAL_CONTENT, "the podcast's server doesn't serve ranges ({})", resp.status());
    let total = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit_once('/'))
        .and_then(|(_, t)| t.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("the podcast's server didn't give the file's size"))?;
    Ok((resp.url().to_string(), total))
}

pub struct StreamReader {
    shared: Arc<Shared>,
    pos: u64,
    id: u64,
    /// The block this reader last read.
    block: usize,
    /// Only looking the file over (`looking`).
    looking: bool,
    /// Fetches just the blocks it reads (`peeking`).
    peeking: bool,
    /// Reads only what's in memory, and leaves the download be (`decoder_in_memory`).
    in_memory: bool,
}

impl StreamReader {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self::open(shared, false)
    }

    /// A looking reader that doesn't lift the prefetch's limit: of what lies past it, the
    /// workers fetch only the blocks this reads (`warm_at`), and nothing after them.
    fn peeking(shared: Arc<Shared>) -> Self {
        let id = Self::next_id();
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.readers += 1;
            inner.wants.push((id, 0));
        }
        Self { shared, pos: 0, id, block: 0, looking: true, peeking: true, in_memory: false }
    }

    /// A reader that reads what's in memory and nothing more: a block that isn't is an
    /// error, not a wait. It isn't one of the stream's readers, so where it reads says
    /// nothing to the download.
    fn in_memory(shared: Arc<Shared>) -> Self {
        Self { shared, pos: 0, id: Self::next_id(), block: 0, looking: true, peeking: false, in_memory: true }
    }

    fn next_id() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    fn open(shared: Arc<Shared>, looking: bool) -> Self {
        let id = Self::next_id();
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.readers += 1;
            inner.limit = inner.blocks.len();
            inner.played |= !looking;
            inner.wants.push((id, 0));
        }
        shared.changed.notify_waiters();
        Self { shared, pos: 0, id, block: 0, looking, peeking: false, in_memory: false }
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        if self.in_memory {
            return;
        }
        let mut inner = self.shared.inner.lock().unwrap();
        inner.readers -= 1;
        inner.wants.retain(|&(id, _)| id != self.id);
        if inner.readers == 0 {
            // Played, the last reader to leave stops the workers once their current request
            // finishes, whichever it is: a peek that outlasted playback too.
            if !self.looking || inner.played {
                inner.cancelled = true;
            } else {
                inner.limit = inner.head;
            }
        }
        self.shared.changed.notify_waiters();
    }
}

impl StreamReader {
    /// Block `idx`, once it's here; an error if the download failed or stopped first.
    pub fn block_at(&mut self, idx: usize) -> io::Result<Bytes> {
        let mut inner = self.shared.inner.lock().unwrap();
        if self.in_memory {
            return inner.blocks.get(idx).cloned().flatten().ok_or_else(|| io::Error::other("not in memory"));
        }
        inner.want = idx;
        if idx != self.block {
            self.block = idx;
            if let Some(w) = inner.wants.iter_mut().find(|(id, _)| *id == self.id) {
                w.1 = idx;
            }
            if inner.windowed {
                self.shared.changed.notify_waiters();
            }
        }
        if self.peeking && idx >= inner.limit && inner.blocks[idx].is_none() && !inner.peeked.contains(&idx) {
            if inner.peeked.len() >= PEEK_BLOCKS {
                return Err(io::Error::other("peeked past its budget"));
            }
            inner.peeked.push(idx);
            self.shared.changed.notify_waiters();
        }
        loop {
            if let Some(b) = &inner.blocks[idx] {
                return Ok(b.clone());
            }
            if let Some(e) = &inner.error {
                return Err(io::Error::other(e.clone()));
            }
            if inner.cancelled {
                return Err(io::Error::other("download cancelled"));
            }
            inner = self.shared.ready.wait(inner).unwrap();
        }
    }
}

impl Read for StreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.pos >= self.shared.total {
            return Ok(0);
        }
        let idx = block_of(self.pos);
        let block = self.block_at(idx)?;
        let off = (self.pos - block_start(idx)) as usize;
        let n = out.len().min(block.len() - off);
        out[..n].copy_from_slice(&block[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let total = self.shared.total as i64;
        let new = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(off) => total + off,
            SeekFrom::Current(off) => self.pos as i64 + off,
        };
        if new < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = new as u64;
        Ok(self.pos)
    }
}

/// Open a decoder over `shared`. Non-seekable AAC decoders start after the first
/// fragment; seekable ones index every fragment first (i.e. effectively wait for the
/// download). Opus ones are always seekable: WebM's index is at the start.
pub fn decoder(shared: Arc<Shared>, seekable: bool) -> anyhow::Result<TrackDecoder> {
    decoder_over(StreamReader::new(shared), seekable)
}

/// What reading a stretch of a stream from memory alone (`decoder_in_memory`) takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InMemory {
    /// What's there of it, as it is.
    Now,
    /// All of it: an MP4 (AAC) is read whole before it can be sought in, as its decoder
    /// goes over every fragment of it first.
    Whole,
    /// It can't be: an MP4 too long to be kept whole (`WINDOWED_FROM`).
    Never,
}

impl Shared {
    /// See `InMemory`.
    pub fn in_memory_reads(&self) -> InMemory {
        if self.opus || self.feed || self.segments.is_some() || self.is_complete() {
            return InMemory::Now;
        }
        let inner = self.inner.lock().unwrap();
        // (Without its start, nothing can be read of it anyway.)
        let Some(head) = inner.blocks.first().cloned().flatten() else { return InMemory::Now };
        // As `decoder_over` reads it: what isn't MP3, FLAC, WAV nor Ogg is read as an MP4.
        let mp4 = !is_mp3(&head) && !head.starts_with(b"OggS") && !matches!(container(&head), Some(Container::Flac | Container::Wav));
        match (mp4, inner.windowed) {
            (false, _) => InMemory::Now,
            (true, false) => InMemory::Whole,
            (true, true) => InMemory::Never,
        }
    }
}

/// A seekable decoder over what of `shared` is in memory, for a look at a stretch of it
/// that's there: it never waits on the download, nor moves it (`StreamReader::in_memory`).
pub fn decoder_in_memory(shared: Arc<Shared>) -> anyhow::Result<TrackDecoder> {
    decoder_over(StreamReader::in_memory(shared), true)
}

/// Whether a file starts as MP3 does: its ID3v2 tag, or a Layer III frame header.
fn is_mp3(head: &[u8]) -> bool {
    // 11 sync bits, then the layer bits (01 = Layer III). AAC's ADTS frames, which also
    // start with sync bits, have layer 00.
    head.starts_with(b"ID3") || matches!(head, [0xff, b, ..] if b & 0xe6 == 0xe2)
}

/// What a file is, by its first bytes: for a podcast feed's, which
/// could be any of these whatever its address ends in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Container {
    Flac,
    Wav,
    Mp3,
    Mp4,
}

fn container(head: &[u8]) -> Option<Container> {
    if head.starts_with(b"fLaC") {
        Some(Container::Flac)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE") {
        Some(Container::Wav)
    } else if head.get(4..8) == Some(b"ftyp") {
        Some(Container::Mp4)
    } else {
        is_mp3(head).then_some(Container::Mp3)
    }
}

fn decoder_over(mut reader: StreamReader, seekable: bool) -> anyhow::Result<TrackDecoder> {
    let shared = reader.shared.clone();
    if let Some(starts) = shared.segments.clone() {
        let duration_ms = shared.duration_ms;
        return Ok(TrackDecoder::Hls(Box::new(crate::hls::HlsSource::new(reader, starts, duration_ms)?)));
    }
    let size = shared.total;
    if shared.opus {
        let duration_ms = shared.duration_ms;
        return Ok(TrackDecoder::Opus(Box::new(crate::opus::OpusSource::new(reader, size, duration_ms)?)));
    }
    let feed = shared.feed;
    // A feed's file is probed for what it is: MP3, or AAC in an MP4 whose index may
    // follow the audio (only a seekable reader gets to it). Without a VBR header, an
    // MP3's length is guessed from its first frames, and gapless trimming would cut
    // whatever runs past the guess.
    // Symphonia's ISO-MP4 demuxer ignores the `elst` edit list, leaving ~36 ms of leading
    // AAC priming silence and ~5-20 ms of trailing padding on YouTube's fragmented MP4s
    // (itag 140/141, including uploads and downloads). Read `elst` from `moov` so `Mp4Trim`
    // trims both ends to exact sample boundaries.
    let head = if feed { None } else { reader.block_at(0).ok() };
    // A feed's file was called by what its address ends in, before any of it was read:
    // its start says what it is (an MP4 there holds AAC).
    if feed && let Some(kind) = reader.block_at(0).ok().as_deref().and_then(container) {
        use crate::quality::Codec;
        shared.saw(match kind {
            Container::Mp3 => Codec::Mp3,
            Container::Mp4 => Codec::Aac,
            Container::Flac => Codec::Flac,
            Container::Wav => Codec::Wav,
        });
    }
    let elst = head.and_then(|b| parse_mp4_elst(&b));
    let builder = rodio::Decoder::builder().with_data(reader).with_byte_len(size).with_seekable(seekable || feed);
    let builder = if feed { builder.with_coarse_seek(true).with_gapless(false) } else { builder.with_mime_type("audio/mp4").with_hint("m4a") };
    let dec = builder.build()?;
    Ok(TrackDecoder::Aac(Mp4Trim::new(dec, elst)))
}

/// Fetches the part of a prefetched stream that playing it from `at` reads first, by
/// seeking there just as playback will, through a reader that fetches only what it reads
/// (`StreamReader::peeking`). Only for Opus and what comes in segments, whose seek needs nothing else: an
/// MP4's seekable decoder would read every fragment's header, nearly the whole file.
pub fn warm_at(shared: &Arc<Shared>, at: Duration) -> anyhow::Result<()> {
    if !shared.opus && shared.segments.is_none() {
        return Ok(());
    }
    // The seek reads up to the packet it lands on: what playing from there reads first.
    let mut d = decoder_over(StreamReader::peeking(shared.clone()), true)?;
    rodio::Source::try_seek(&mut d, at).map_err(|e| anyhow::anyhow!("seek: {e}"))
}

/// Gapless trim points from an MP4 `moov` atom's `elst` edit list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mp4Elst {
    movie_timescale: u32,
    media_timescale: u32,
    segment_duration: u64,
    media_time: u64,
}

/// Trims leading AAC priming samples and trailing padding from an MP4 decoder using its
/// `elst` edit list, keeping `try_seek` and `current_span_len` aligned to the trimmed timeline.
pub struct Mp4Trim<S> {
    inner: S,
    channels: usize,
    rate: u32,
    lead_samples: usize,
    total_samples: Option<usize>,
    skip: usize,
    remaining: Option<usize>,
}

impl<S: rodio::Source> Mp4Trim<S> {
    fn new(inner: S, elst: Option<Mp4Elst>) -> Self {
        let (channels, rate) = (inner.channels().get() as usize, inner.sample_rate().get());
        let scale = |v: u64, ts: u32| ((v as u128 * rate as u128 + ts as u128 / 2) / ts as u128) as usize;
        let (lead_samples, total_samples) = match elst {
            Some(e) if e.media_timescale > 0 && e.movie_timescale > 0 => {
                let lead = scale(e.media_time, e.media_timescale);
                // Ignore non-gapless edit lists that skip deep into a track.
                if lead <= rate as usize {
                    let total = (e.segment_duration > 0).then(|| scale(e.segment_duration, e.movie_timescale) * channels);
                    (lead * channels, total)
                } else {
                    (0, None)
                }
            }
            _ => (0, None),
        };
        Self { inner, channels, rate, lead_samples, total_samples, skip: lead_samples, remaining: total_samples }
    }

    fn samples_to_dur(&self, samples: usize) -> Duration {
        Duration::from_secs_f64(samples as f64 / (self.channels.max(1) as f64 * self.rate.max(1) as f64))
    }
}

impl<S: rodio::Source> Iterator for Mp4Trim<S> {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<rodio::Sample> {
        while self.skip > 0 {
            self.inner.next()?;
            self.skip -= 1;
        }
        if let Some(rem) = &mut self.remaining {
            if *rem == 0 {
                return None;
            }
            *rem -= 1;
        }
        self.inner.next()
    }
}

impl<S: rodio::Source> rodio::Source for Mp4Trim<S> {
    fn current_span_len(&self) -> Option<usize> {
        match (self.inner.current_span_len(), self.remaining) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.total_samples.map(|s| self.samples_to_dur(s)).or_else(|| self.inner.total_duration())
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if pos.is_zero() {
            self.inner.try_seek(Duration::ZERO)?;
            self.skip = self.lead_samples;
            self.remaining = self.total_samples;
            return Ok(());
        }
        self.inner.try_seek(pos + self.samples_to_dur(self.lead_samples))?;
        self.skip = 0;
        let at_samples = (pos.as_secs_f64() * self.rate as f64).round() as usize * self.channels;
        self.remaining = self.total_samples.map(|t| t.saturating_sub(at_samples));
        Ok(())
    }
}

/// Reads the timescale from an `mvhd` or `mdhd` fullbox body (version 0 or 1).
fn mp4_timescale(body: &[u8]) -> Option<u32> {
    match *body.first()? {
        0 => crate::video::be32(body, 12),
        1 => crate::video::be32(body, 20),
        _ => None,
    }
}

/// Parses a single-entry normal-rate `elst` fullbox body: `(segment_duration, media_time)`.
fn mp4_elst_entry(body: &[u8]) -> Option<(u64, u64)> {
    if crate::video::be32(body, 4)? != 1 {
        return None;
    }
    let (dur, mt, rate_off) = match *body.first()? {
        0 => (crate::video::be32(body, 8)? as u64, crate::video::be32(body, 12)? as i32 as i64, 16),
        1 => (crate::video::be64(body, 8)?, crate::video::be64(body, 16)? as i64, 24),
        _ => return None,
    };
    (crate::video::be32(body, rate_off)? == 0x0001_0000 && mt >= 0).then_some((dur, mt as u64))
}

/// The boxes of `b`, the last one as much of it as there is: a box cut off by the end of
/// block 0 still has its first children.
fn mp4_children_clipped(mut b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = crate::video::be32(b, 0)? as usize;
        let kind = b.get(4..8)?;
        if size < 8 {
            return None;
        }
        let body = &b[8..size.min(b.len())];
        b = b.get(size..).unwrap_or_default();
        Some((kind, body))
    })
}

/// Extracts `elst` from block 0's MP4 header, tolerating `moov` cut off after `trak`
/// (e.g. when embedded cover art in `udta` runs past the first 64 KB), or in `trak`,
/// after its `edts` and `mdhd` (a plain file's sample table runs past it for a long song).
fn parse_mp4_elst(mut head: &[u8]) -> Option<Mp4Elst> {
    let moov = loop {
        let raw = crate::video::be32(head, 0)? as u64;
        let kind = head.get(4..8)?;
        let (hdr, size) = match raw {
            0 => (8, head.len() as u64),
            1 => (16, crate::video::be64(head, 8)?),
            n => (8, n),
        };
        if size < hdr as u64 {
            return None;
        }
        if kind == b"moov" {
            let end = usize::try_from(size).unwrap_or(head.len()).min(head.len());
            break &head[hdr..end];
        }
        head = head.get(usize::try_from(size).ok()?..)?;
    };
    let movie_timescale = mp4_timescale(crate::video::find(moov, &["mvhd"])?)?;
    fn child<'a>(b: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
        mp4_children_clipped(b).find(|(k, _)| *k == kind).map(|(_, body)| body)
    }
    mp4_children_clipped(moov).filter(|(k, _)| *k == b"trak").find_map(|(_, trak)| {
        let (segment_duration, media_time) = mp4_elst_entry(crate::video::find(trak, &["edts", "elst"])?)?;
        let media_timescale = mp4_timescale(child(child(trak, b"mdia")?, b"mdhd")?)?;
        Some(Mp4Elst { movie_timescale, media_timescale, segment_duration, media_time })
    })
}

/// A song's decoder: rodio's own (AAC, a downloaded .mp3, or a podcast feed's MP3) or Opus.
pub enum TrackDecoder {
    Aac(Mp4Trim<rodio::Decoder<StreamReader>>),
    /// Boxed: its decoder state is about 11 KB.
    Opus(Box<crate::opus::OpusSource>),
    /// AAC from HLS segments.
    Hls(Box<crate::hls::HlsSource>),
}

impl Iterator for TrackDecoder {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<rodio::Sample> {
        match self {
            Self::Aac(d) => d.next(),
            Self::Opus(d) => d.next(),
            Self::Hls(d) => d.next(),
        }
    }
}

impl rodio::Source for TrackDecoder {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            Self::Aac(d) => d.current_span_len(),
            Self::Opus(d) => d.current_span_len(),
            Self::Hls(d) => d.current_span_len(),
        }
    }
    fn channels(&self) -> rodio::ChannelCount {
        match self {
            Self::Aac(d) => d.channels(),
            Self::Opus(d) => d.channels(),
            Self::Hls(d) => d.channels(),
        }
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        match self {
            Self::Aac(d) => d.sample_rate(),
            Self::Opus(d) => d.sample_rate(),
            Self::Hls(d) => d.sample_rate(),
        }
    }
    fn total_duration(&self) -> Option<Duration> {
        match self {
            Self::Aac(d) => d.total_duration(),
            Self::Opus(d) => d.total_duration(),
            Self::Hls(d) => d.total_duration(),
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        match self {
            Self::Aac(d) => d.try_seek(pos),
            Self::Opus(d) => d.try_seek(pos),
            Self::Hls(d) => d.try_seek(pos),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rodio::Source;

    /// One response, with the socket kept open so an incomplete body really stalls.
    async fn serve(response: &'static [u8]) -> (String, tokio::sync::oneshot::Receiver<()>, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/audio?test=1", listener.local_addr().unwrap());
        let (started, waiting) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut chunk = [0; 1024];
                let n = socket.read(&mut chunk).await.unwrap();
                assert!(n > 0, "connection closed before the request headers arrived");
                request.extend_from_slice(&chunk[..n]);
            }
            socket.write_all(response).await.unwrap();
            let _ = started.send(());
            std::future::pending::<()>().await;
        });
        (url, waiting, server)
    }

    #[test]
    fn a_googlevideo_url_has_a_second_host() {
        // As YouTube hands them out: on the first host `mn` names, `mvi` its server.
        let url = "https://rr1---sn-u15hn5-5n.googlevideo.com/videoplayback?expire=1&mvi=1&mn=sn-u15hn5-5n%2Csn-oj5hn5-5g&fvip=3&sig=AB";
        let next = "https://rr3---sn-oj5hn5-5g.googlevideo.com/videoplayback?expire=1&mvi=1&mn=sn-u15hn5-5n%2Csn-oj5hn5-5g&fvip=3&sig=AB";
        assert_eq!(super::second_host(url).as_deref(), Some(next));
        // Once there, there's no other.
        assert_eq!(super::second_host(next), None);
        assert_eq!(super::second_host("http://rr4---sn-a.googlevideo.com:8080/videoplayback?mn=sn-a,sn-b&fvip=2").as_deref(), Some("http://rr2---sn-b.googlevideo.com:8080/videoplayback?mn=sn-a,sn-b&fvip=2"));
        for none in [
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a&fvip=3",
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b",
            "https://example.com/videoplayback?mn=sn-a,sn-b&fvip=3",
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b.evil.com/x&fvip=3",
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,evil&fvip=3",
            "https://rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b&fvip=3@evil",
        ] {
            assert_eq!(super::second_host(none), None, "{none}");
        }
    }

    #[test]
    fn an_hls_segment_has_a_second_host_in_its_path() {
        // As YouTube lists them: the parameters in the path, and hls_chunk_host signed
        // with the rest, so only the URL's own host may change.
        let url = "https://rr1---sn-u15hn5-5h.googlevideo.com/videoplayback/id/x/itag/234/hls_chunk_host/rr1---sn-u15hn5-5h.googlevideo.com/mn/sn-u15hn5-5h%2Csn-aj4g55-52/fvip/2/sig/AB/file/seg.ts";
        let next = "https://rr2---sn-aj4g55-52.googlevideo.com/videoplayback/id/x/itag/234/hls_chunk_host/rr1---sn-u15hn5-5h.googlevideo.com/mn/sn-u15hn5-5h%2Csn-aj4g55-52/fvip/2/sig/AB/file/seg.ts";
        assert_eq!(super::second_host(url).as_deref(), Some(next));
        assert_eq!(super::second_host(next), None);
    }

    /// An HLS stream's segments all move to the second host together.
    #[tokio::test]
    async fn an_hls_streams_segments_fall_back_together() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 4096]).await;
                let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
            }
        });
        let http = reqwest::Client::builder()
            .no_proxy()
            .resolve("rr4---sn-first.googlevideo.com", "[::1]:0".parse().unwrap())
            .resolve("rr2---sn-second.googlevideo.com", "127.0.0.1:0".parse().unwrap())
            .build()
            .unwrap();
        let segment = |i: usize| format!("http://rr4---sn-first.googlevideo.com:{port}/videoplayback/mn/sn-first%2Csn-second/fvip/2/seg/{i}");
        let shared = super::Shared::segmented(vec![0.0, 1.0], 2000, None, false);
        let download = super::download(http, super::Media::Segments(vec![segment(0), segment(1)]), String::new(), shared.clone(), None);
        tokio::time::timeout(Duration::from_secs(10), download).await.expect("the download hung");
        server.abort();
        assert_eq!(shared.error(), None);
        assert!(shared.is_complete());
    }

    /// A host that takes the request and sends nothing (a broken cache): after `STALL`,
    /// the download goes on from the second host, rather than waiting it out again there.
    /// Not on macOS: its loopback has no 127.0.0.2, and on ::1 instead paused time runs
    /// out the stall before the socket answers. The fallback is the same code everywhere.
    #[tokio::test(start_paused = true)]
    #[cfg_attr(target_os = "macos", ignore)]
    async fn a_host_that_sends_nothing_falls_back_to_the_second_one() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let answers = tokio::net::TcpListener::bind(("127.0.0.2", port)).await.unwrap();
        // How many times the first host was asked.
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let held = tokio::spawn({
            let asked = asked.clone();
            async move {
                let mut kept = Vec::new();
                while let Ok((socket, _)) = silent.accept().await {
                    asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    kept.push(socket);
                }
            }
        });
        let served = tokio::spawn(async move {
            loop {
                let (mut socket, _) = answers.accept().await.unwrap();
                let _ = socket.read(&mut [0; 4096]).await;
                let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
            }
        });
        let http = reqwest::Client::builder()
            .no_proxy()
            .resolve("rr4---sn-first.googlevideo.com", "127.0.0.1:0".parse().unwrap())
            .resolve("rr2---sn-second.googlevideo.com", "127.0.0.2:0".parse().unwrap())
            .build()
            .unwrap();
        let url = format!("http://rr4---sn-first.googlevideo.com:{port}/videoplayback?mn=sn-first,sn-second&fvip=2");
        let shared = super::Shared::new(1, 0, None, false, true);
        super::download(http, super::Media::File(url), String::new(), shared.clone(), None).await;
        held.abort();
        served.abort();
        assert_eq!(shared.error(), None);
        assert_eq!(shared.bytes().as_deref(), Some(&b"x"[..]));
        // Asked once, and left: retried there, it would be asked once per try. (Not timed:
        // paused time can count a wait for the second host as a stall too.)
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    /// A host that refuses the connection: the download goes on from the URL's second
    /// host (#342). Retried on the first, it never would.
    #[tokio::test]
    async fn an_unreachable_host_falls_back_to_the_second_one() {
        let (served, _, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
        let port = served.split(':').nth(2).and_then(|p| p.split('/').next()).unwrap().to_owned();
        let shared = super::Shared::new(1, 0, None, false, true);
        // The first host's address listens on nothing; the second's is the server.
        let http = reqwest::Client::builder()
            .no_proxy()
            .resolve("rr4---sn-first.googlevideo.com", "[::1]:0".parse().unwrap())
            .resolve("rr2---sn-second.googlevideo.com", "127.0.0.1:0".parse().unwrap())
            .build()
            .unwrap();
        let url = format!("http://rr4---sn-first.googlevideo.com:{port}/videoplayback?mn=sn-first,sn-second&fvip=2");
        let download = super::download(http, super::Media::File(url), String::new(), shared.clone(), None);
        // Windows takes about 2 s to give up on a refused connection.
        tokio::time::timeout(Duration::from_secs(10), download).await.expect("the download hung");
        server.abort();
        assert_eq!(shared.error(), None);
        assert_eq!(shared.bytes().as_deref(), Some(&b"x"[..]));
    }

    /// Skipping a song must release its buffer even if the server stops mid-block.
    #[tokio::test]
    async fn dropping_last_reader_stops_a_stalled_download() {
        let (url, waiting, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 262144\r\n\r\nx").await;
        let shared = super::Shared::new(super::FIRST + super::BLOCK, 0, None, false, false);
        shared.put(0, bytes::Bytes::from(vec![0; super::FIRST as usize]));
        let reader = super::StreamReader::new(shared.clone());
        let weak = std::sync::Arc::downgrade(&shared);
        let mut download = tokio::spawn(super::download(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            super::Media::File(url), String::new(), shared.clone(), None,
        ));
        tokio::time::timeout(Duration::from_secs(5), waiting).await.unwrap().unwrap();
        drop(reader);
        drop(shared);
        let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
        server.abort();
        if stopped.is_err() {
            download.abort();
        }
        stopped.expect("a skipped song kept its stalled download alive").unwrap();
        assert!(weak.upgrade().is_none(), "the old song's buffer is still held");
    }

    #[tokio::test]
    async fn cancelling_a_prefetch_interrupts_url_refresh() {
        use std::sync::Arc;

        let (url, _, server) = serve(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
        let entered = Arc::new(tokio::sync::Notify::new());
        let refresh: super::Refresh = Arc::new({
            let entered = entered.clone();
            move || {
                entered.notify_one();
                Box::pin(std::future::pending())
            }
        });
        let shared = super::Shared::new(1, 0, None, false, true);
        let weak = Arc::downgrade(&shared);
        let mut download = tokio::spawn(super::download(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            super::Media::File(url), String::new(), shared.clone(), Some(refresh),
        ));
        tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
        shared.cancel();
        drop(shared);
        let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
        server.abort();
        if stopped.is_err() {
            download.abort();
        }
        stopped.expect("a cancelled prefetch kept refreshing its URL").unwrap();
        assert!(weak.upgrade().is_none(), "the prefetch buffer is still held");
    }

    #[tokio::test]
    async fn cancelled_background_download_stops_waiting_for_playback() {
        use std::sync::Arc;

        let playing = super::Shared::new(1, 0, None, false, false);
        let shared = super::Shared::new(1, 0, None, false, true);
        let entered = Arc::new(tokio::sync::Notify::new());
        let ahead: super::Ahead = Arc::new({
            let entered = entered.clone();
            move || {
                entered.notify_one();
                Some(playing.clone())
            }
        });
        let weak = Arc::downgrade(&shared);
        let mut download = tokio::spawn(super::download_behind(
            reqwest::Client::new(), super::Media::File(String::new()), String::new(),
            shared.clone(), None, Some(ahead),
        ));
        tokio::time::timeout(Duration::from_secs(5), entered.notified()).await.unwrap();
        shared.cancel();
        drop(shared);
        let stopped = tokio::time::timeout(Duration::from_secs(1), &mut download).await;
        if stopped.is_err() {
            download.abort();
        }
        stopped.expect("a cancelled download kept waiting for the playing song").unwrap();
        assert!(weak.upgrade().is_none(), "the cancelled buffer is still held");
    }

    #[tokio::test]
    async fn failure_stops_workers_waiting_on_the_prefetch_limit() {
        let shared = super::Shared::new(super::FIRST + 2 * super::BLOCK, 0, None, false, true);
        shared.put(0, bytes::Bytes::from_static(b"head"));
        shared.put(1, bytes::Bytes::from_static(b"head"));
        let mut download = tokio::spawn(super::download(
            reqwest::Client::new(), super::Media::File(String::new()), String::new(), shared.clone(), None,
        ));
        // Poll the coordinator until it is waiting, then fail the buffer as a worker would.
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut download).await.is_err());
        shared.fail("test download failed".into(), true, true);
        tokio::time::timeout(Duration::from_secs(1), download).await.expect("workers slept through failure").unwrap();
        shared.finished().await;
        assert!(shared.refused());
        assert_eq!(shared.error().as_deref(), Some("test download failed"));
    }

    #[tokio::test]
    async fn a_download_refused_past_its_url_refreshes_tells_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        // Every request refused, fresh URLs too.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/audio?test=1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut chunk = [0; 1024];
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => request.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let _ = socket.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                });
            }
        });
        let refreshes = Arc::new(AtomicUsize::new(0));
        let refresh: super::Refresh = Arc::new({
            let (refreshes, url) = (refreshes.clone(), url.clone());
            move || {
                refreshes.fetch_add(1, Ordering::Relaxed);
                let url = url.clone();
                Box::pin(async move { Ok(super::Media::File(url)) })
            }
        });
        let told = Arc::new(AtomicUsize::new(0));
        let shared = super::Shared::new(1, 0, None, false, false);
        shared.on_refused({
            let told = told.clone();
            move |for_good| {
                assert!(for_good);
                told.fetch_add(1, Ordering::Relaxed);
            }
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let download = super::download(client.clone(), super::Media::File(url.clone()), String::new(), shared.clone(), Some(refresh.clone()));
        tokio::time::timeout(Duration::from_secs(10), download).await.expect("the refused download didn't stop");
        assert!(shared.refused() && shared.refusal_told());
        assert_eq!(refreshes.load(Ordering::Relaxed), super::MAX_REFRESHES as usize);
        assert_eq!(told.load(Ordering::Relaxed), 1);

        // A refresh that fails says nothing of the source: refused, but not on record.
        let failing: super::Refresh = Arc::new(|| Box::pin(async { Err(anyhow::anyhow!("resolver timed out")) }));
        for gives_way in [false, true] {
            let shared = super::Shared::new(1, 0, None, false, false);
            shared.on_refused({
                let told = told.clone();
                move |for_good| {
                    assert!(!for_good);
                    told.fetch_add(1, Ordering::Relaxed);
                }
            });
            // Unless another source is there to take over.
            if gives_way {
                shared.gives_way();
            }
            let download = super::download(client.clone(), super::Media::File(url.clone()), String::new(), shared.clone(), Some(failing.clone()));
            tokio::time::timeout(Duration::from_secs(10), download).await.expect("the refused download didn't stop");
            assert!(shared.refused());
            assert_eq!(shared.refusal_told(), gives_way);
            assert_eq!(told.load(Ordering::Relaxed), 1 + usize::from(gives_way));
        }

        // That one is given a single fresh URL, refused too here.
        let heard = Arc::new(super::Mutex::new(None));
        let shared = super::Shared::new(1, 0, None, false, false);
        shared.gives_way();
        shared.on_refused({
            let heard = heard.clone();
            move |for_good| *heard.lock().unwrap() = Some(for_good)
        });
        refreshes.store(0, Ordering::Relaxed);
        let download = super::download(client, super::Media::File(url), String::new(), shared.clone(), Some(refresh));
        tokio::time::timeout(Duration::from_secs(10), download).await.expect("the refused download didn't stop");
        server.abort();
        assert_eq!((refreshes.load(Ordering::Relaxed), *heard.lock().unwrap()), (1, Some(true)));
    }

    /// A server's answer other than a 403 is asked for once more, not for half a minute.
    #[tokio::test]
    async fn a_stream_that_gives_way_does_so_soon() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/audio?test=1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut chunk = [0; 1024];
                    let n = socket.read(&mut chunk).await.unwrap();
                    request.extend_from_slice(&chunk[..n]);
                }
                let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            }
        });
        let shared = super::Shared::new(1, 0, None, false, false);
        shared.gives_way();
        shared.on_refused(|for_good| assert!(!for_good));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let download = super::download(client, super::Media::File(url), String::new(), shared.clone(), None);
        tokio::time::timeout(Duration::from_secs(5), download).await.expect("the download went on trying");
        server.abort();
        assert!(shared.refusal_told() && !shared.refused());
    }

    /// Whatever stops one that gives way (a 404, a server error, the network), it's on
    /// record; any other's is only its own failure.
    #[test]
    fn a_stream_that_gives_way_tells_of_any_failure() {
        for gives_way in [false, true] {
            let heard = std::sync::Arc::new(super::Mutex::new(None));
            let shared = super::Shared::new(1, 0, None, false, false);
            if gives_way {
                shared.gives_way();
            }
            shared.on_refused({
                let heard = heard.clone();
                move |for_good| *heard.lock().unwrap() = Some(for_good)
            });
            shared.fail("HTTP 404".into(), false, false);
            assert_eq!(shared.refusal_told(), gives_way);
            assert_eq!(*heard.lock().unwrap(), gives_way.then_some(false));
        }
    }

    #[tokio::test]
    async fn stopping_before_download_starts_is_not_missed() {
        let playing = super::Shared::new(1, 0, None, false, false);
        let ahead: super::Ahead = std::sync::Arc::new(move || Some(playing.clone()));
        for fail in [false, true] {
            let shared = super::Shared::new(1, 0, None, false, true);
            if fail {
                shared.fail("test download failed".into(), false, false);
            } else {
                shared.cancel();
            }
            tokio::time::timeout(Duration::from_secs(1), super::download_behind(
                reqwest::Client::new(), super::Media::File(String::new()), String::new(), shared.clone(), None, Some(ahead.clone()),
            )).await.expect("a stop before registration was missed");
            shared.finished().await;
            assert_eq!(shared.error().is_some(), fail);
        }
    }

    #[tokio::test]
    async fn completed_download_can_be_read_again() {
        let (url, _, server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx").await;
        let shared = super::Shared::new(1, 0, None, false, false);
        tokio::time::timeout(Duration::from_secs(5), super::download(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            super::Media::File(url), String::new(), shared.clone(), None,
        )).await.expect("a successful download didn't finish");
        server.abort();
        assert!(shared.is_complete());
        assert!(shared.error().is_none());
        for _ in 0..2 {
            assert_eq!(super::StreamReader::new(shared.clone()).block_at(0).unwrap(), b"x"[..]);
        }
    }

    #[test]
    fn a_long_song_keeps_its_start_for_the_next_seeks_decoder() {
        let shared = super::Shared::segmented((0..200).map(|i| i as f64 * 7.0).collect(), 1_400_000, None, false);
        let mut reader = super::StreamReader::new(shared.clone());
        for i in 0..100 {
            shared.put(i, bytes::Bytes::from_static(b"x"));
            reader.block_at(i).unwrap();
        }
        let held: Vec<usize> = shared.inner.lock().unwrap().blocks.iter().enumerate().filter(|(_, b)| b.is_some()).map(|(i, _)| i).collect();
        assert_eq!(held[0], 0);
        assert!(held[1] > 80, "only what's near the reader is kept besides: {held:?}");
    }

    #[test]
    fn a_long_videos_segments_come_about_a_minute_ahead() {
        let claims = |n: usize, at: usize| {
            let shared = super::Shared::segmented((0..n).map(|i| i as f64 * 5.0).collect(), n as u64 * 5000, None, false);
            shared.put(at, bytes::Bytes::from_static(b"x"));
            let mut reader = super::StreamReader::new(shared.clone());
            reader.block_at(at).unwrap();
            std::iter::from_fn(|| if let super::Claim::Block(i) = shared.claim() { Some(i) } else { None }).collect::<Vec<_>>()
        };
        // Those it's due to play first, then the few before them.
        assert_eq!(claims(123, 50), (51..62).chain(42..50).collect::<Vec<_>>());
        // A song's come whole.
        assert_eq!(claims(42, 0), (1..42).collect::<Vec<_>>());
    }

    /// (yt-rs) A long one is done for now with its window full, and its end is there well before
    /// all of it ever is.
    #[tokio::test]
    async fn a_long_one_settles_and_has_its_end() {
        let shared = super::Shared::segmented((0..84).map(|i| i as f64 * 5.0).collect(), 420_000, None, false);
        let _reader = super::StreamReader::new(shared.clone());
        let moves_to = |i: usize| shared.inner.lock().unwrap().wants[0].1 = i;
        let put = |range: std::ops::Range<usize>| range.for_each(|i| shared.put(i, bytes::Bytes::from_static(b"x")));
        let settles = async || tokio::time::timeout(Duration::from_millis(600), shared.settled()).await.is_ok();
        put(0..11);
        assert!(!settles().await);
        put(11..12);
        assert!(settles().await);
        // Past what was skipped too.
        moves_to(40);
        assert!(!settles().await);
        put(32..52);
        assert!(settles().await && !shared.end_in_memory(Duration::from_secs(30)));
        moves_to(72);
        put(64..84);
        assert!(shared.end_in_memory(Duration::from_secs(30)) && !shared.is_complete());
        // What looks at the end from memory moves nothing.
        super::StreamReader::in_memory(shared.clone()).block_at(0).unwrap();
        assert!(!shared.filling());
    }

    #[tokio::test]
    async fn windowed_download_keeps_workers_until_last_reader_leaves() {
        let shared = super::Shared::build(1, 1, true, 0, None, false, false, None, false);
        let reader = super::StreamReader::new(shared.clone());
        shared.put(0, bytes::Bytes::from_static(b"x"));
        // Fetching every block once signals finished, but seeks may need evicted blocks again.
        shared.finished().await;
        let mut download = tokio::spawn(super::download(
            reqwest::Client::new(), super::Media::File(String::new()), String::new(), shared.clone(), None,
        ));
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut download).await.is_err());
        drop(reader);
        tokio::time::timeout(Duration::from_secs(1), download).await.expect("the windowed download stayed alive").unwrap();
        assert!(shared.error().is_none());
    }

    #[test]
    fn mp4_elst_parses_and_trims_leading_and_trailing_padding() {
        use std::num::NonZero;
        fn box_bytes(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        // Minimal ftyp + moov (mvhd + trak{edts/elst + mdia/mdhd}) matching YouTube AAC.
        let mut mvhd = vec![0u8; 20];
        mvhd[12..16].copy_from_slice(&44_100u32.to_be_bytes());
        let mut mdhd = vec![0u8; 20];
        mdhd[12..16].copy_from_slice(&44_100u32.to_be_bytes());
        let mut elst = vec![0u8; 20];
        elst[4..8].copy_from_slice(&1u32.to_be_bytes()); // entry_count = 1
        elst[8..12].copy_from_slice(&100u32.to_be_bytes()); // segment_duration = 100 frames
        elst[12..16].copy_from_slice(&16u32.to_be_bytes()); // media_time = 16 frames
        elst[16..18].copy_from_slice(&1i16.to_be_bytes()); // media_rate = 1.0
        let edts = box_bytes(b"edts", &box_bytes(b"elst", &elst));
        let mdia = box_bytes(b"mdia", &box_bytes(b"mdhd", &mdhd));
        let mut trak_body = edts;
        trak_body.extend_from_slice(&mdia);
        let mut moov_body = box_bytes(b"mvhd", &mvhd);
        moov_body.extend_from_slice(&box_bytes(b"trak", &trak_body));
        let mut mp4 = box_bytes(b"ftyp", b"dash\0\0\0\0");
        mp4.extend_from_slice(&box_bytes(b"moov", &moov_body));

        let parsed = super::parse_mp4_elst(&mp4).unwrap();
        assert_eq!(parsed, super::Mp4Elst { movie_timescale: 44_100, media_timescale: 44_100, segment_duration: 100, media_time: 16 });

        // Large embedded cover art in `udta` pushing `moov` past the 64 KB first block still parses.
        let mut big_moov_body = moov_body;
        big_moov_body.extend_from_slice(&box_bytes(b"udta", &vec![0u8; 80_000]));
        let mut big_mp4 = box_bytes(b"ftyp", b"dash\0\0\0\0");
        big_mp4.extend_from_slice(&box_bytes(b"moov", &big_moov_body));
        assert_eq!(super::parse_mp4_elst(&big_mp4[..65_536]), Some(parsed));

        // So does a long song laid out plain, its sample table in `trak` past the first block.
        let mdia = box_bytes(b"mdia", &[box_bytes(b"mdhd", &mdhd), box_bytes(b"minf", &box_bytes(b"stbl", &vec![0u8; 80_000]))].concat());
        let trak = box_bytes(b"trak", &[box_bytes(b"edts", &box_bytes(b"elst", &elst)), mdia].concat());
        let long_mp4 = [box_bytes(b"ftyp", b"M4A \0\0\0\0"), box_bytes(b"moov", &[box_bytes(b"mvhd", &mvhd), trak].concat())].concat();
        assert_eq!(super::parse_mp4_elst(&long_mp4[..65_536]), Some(parsed));

        // Stereo stream of 140 frames: 16 leading zeros, 100 ones, 24 trailing zeros.
        let mut samples = vec![0.0f32; 16 * 2];
        samples.extend(std::iter::repeat_n(1.0f32, 100 * 2));
        samples.extend(std::iter::repeat_n(0.0f32, 24 * 2));
        let src = rodio::buffer::SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(44_100).unwrap(), samples);
        let trimmed: Vec<f32> = super::Mp4Trim::new(src, Some(parsed)).collect();
        assert_eq!(trimmed.len(), 100 * 2);
        assert!(trimmed.iter().all(|&s| s == 1.0));
    }

    #[test]
    fn a_file_is_told_by_its_first_bytes() {
        let page = [b"<!doctype html><html><body>Not found</body></html>".as_slice(), &[b' '; 4096]].concat();
        // Told by what's in it: the same bytes are FLAC, MP4 or WAV whatever their name was.
        assert_eq!(super::container(include_bytes!("testdata/ramp-16-44.flac")), Some(super::Container::Flac));
        assert_eq!(super::container(include_bytes!("testdata/ramp-24-48.m4a")), Some(super::Container::Mp4));
        assert_eq!(super::container(b"RIFF\x24\0\0\0WAVEfmt "), Some(super::Container::Wav));
        assert_eq!(super::container(b"ID3\x04\0\0\0\0\0\0"), Some(super::Container::Mp3));
        assert_eq!(super::container(&page), None);
    }

    /// FLAC or Vorbis in an Ogg isn't Opus.
    #[test]
    fn an_ogg_is_opus_only_when_it_holds_that() {
        assert!(!super::opus_container(include_bytes!("testdata/flac-16-44.oga")) && !super::opus_container(include_bytes!("testdata/vorbis.ogg")));
        // Opus is Opus in either, as ever.
        let webm = include_bytes!("testdata/opus.webm");
        let ogg = include_bytes!("testdata/opus.ogg");
        assert!(super::opus_container(webm) && super::opus_container(ogg) && super::opus_container(&ogg[..64]));
        // Too little of an Ogg to tell: not Opus by its being an Ogg.
        assert!(!super::opus_container(b"OggS\0\x02\0\0\0\0\0\0\0\0\0\0"));
    }

    /// A podcast's file is called by what its address ends in before any of it is read;
    /// once it's opened, by what it is.
    #[test]
    fn a_feeds_file_says_what_it_is_once_opened() {
        let data = include_bytes!("testdata/ramp-16-44.flac");
        let shared = super::Shared::feed(data.len() as u64, 600, false);
        for i in 0..super::block_count(data.len() as u64) {
            let (a, b) = shared.range(i);
            shared.put(i, bytes::Bytes::copy_from_slice(&data[a as usize..=b as usize]));
        }
        assert_eq!(shared.seen(), None);
        assert!(super::decoder(shared.clone(), false).is_ok());
        assert_eq!(shared.seen(), Some(crate::quality::Codec::Flac));
    }

    /// A restored song's prefetch, paused partway in (`warm_at`): a peeking reader gets the
    /// block it reads past the prefetch's start, and that block only. Nothing more is
    /// fetched until it plays, and its leaving stops nothing.
    #[test]
    fn a_peek_past_a_prefetch_fetches_only_what_it_reads() {
        use std::io::{Read, Seek, SeekFrom};
        let n = super::HEAD_BLOCKS + 6;
        let total = super::FIRST + super::BLOCK * (n as u64 - 1);
        let shared = super::Shared::new(total, 0, None, false, true);
        for i in 0..super::HEAD_BLOCKS {
            let (a, b) = shared.range(i);
            shared.put(i, bytes::Bytes::from(vec![0; (b - a + 1) as usize]));
        }
        assert!(matches!(shared.claim(), super::Claim::Wait));
        let far = super::HEAD_BLOCKS + 3;
        let peek = std::thread::spawn({
            let shared = shared.clone();
            move || {
                let mut reader = super::StreamReader::peeking(shared.clone());
                reader.seek(SeekFrom::Start(shared.range(far).0)).unwrap();
                let mut byte = [0];
                reader.read_exact(&mut byte).unwrap();
                byte[0]
            }
        });
        let claimed = loop {
            match shared.claim() {
                super::Claim::Wait => std::thread::yield_now(),
                c => break c,
            }
        };
        assert!(matches!(claimed, super::Claim::Block(i) if i == far), "fetched another block than the one read");
        assert!(matches!(shared.claim(), super::Claim::Wait), "fetching more than the block read");
        let (a, b) = shared.range(far);
        shared.put(far, bytes::Bytes::from(vec![7; (b - a + 1) as usize]));
        assert_eq!(peek.join().unwrap(), 7);
        assert!(!shared.cancelled());
        assert!(matches!(shared.claim(), super::Claim::Wait), "fetching on after the peek");
        // Played, the rest comes, on from where it was paused.
        let _reader = super::StreamReader::new(shared.clone());
        assert!(matches!(shared.claim(), super::Claim::Block(i) if i == far + 1));
    }

    /// A peek that reads on and on past a prefetch's start, as a seek in a WebM with no
    /// index (`Cues`) scans forward: it gives up past its budget, having had only that many
    /// blocks fetched, and not the rest of the song.
    #[test]
    fn a_peek_scanning_forward_stops_at_its_budget() {
        use std::io::{Read, Seek, SeekFrom};
        let n = super::HEAD_BLOCKS + super::PEEK_BLOCKS + 10;
        let total = super::FIRST + super::BLOCK * (n as u64 - 1);
        let shared = super::Shared::new(total, 0, None, false, true);
        for i in 0..super::HEAD_BLOCKS {
            let (a, b) = shared.range(i);
            shared.put(i, bytes::Bytes::from(vec![0; (b - a + 1) as usize]));
        }
        let scan = std::thread::spawn({
            let shared = shared.clone();
            move || {
                let mut reader = super::StreamReader::peeking(shared.clone());
                reader.seek(SeekFrom::Start(shared.range(super::HEAD_BLOCKS).0)).unwrap();
                let mut out = Vec::new();
                reader.read_to_end(&mut out)
            }
        });
        let mut fetched = Vec::new();
        loop {
            match shared.claim() {
                super::Claim::Block(i) => {
                    let (a, b) = shared.range(i);
                    shared.put(i, bytes::Bytes::from(vec![1; (b - a + 1) as usize]));
                    fetched.push(i);
                }
                super::Claim::Wait if !scan.is_finished() => std::thread::yield_now(),
                _ => break,
            }
        }
        assert!(scan.join().unwrap().is_err(), "the scan read the whole song");
        let budget: Vec<usize> = (super::HEAD_BLOCKS..super::HEAD_BLOCKS + super::PEEK_BLOCKS).collect();
        assert_eq!(fetched, budget, "fetched past the peek's budget");
        assert!(matches!(shared.claim(), super::Claim::Wait), "fetching on after the peek gave up");
        assert!(!shared.cancelled());
    }

    /// Play opened a prefetch while a peek was still on it, and stopped (a skip) before
    /// the peek ended: the peek, the last reader to leave, stops the download.
    #[test]
    fn a_peek_outlasting_playback_stops_the_download() {
        let shared = super::Shared::new(super::FIRST + super::BLOCK * 8, 0, None, false, true);
        let peek = super::StreamReader::peeking(shared.clone());
        let play = super::StreamReader::new(shared.clone());
        drop(play);
        assert!(!shared.cancelled(), "stopped while the peek still reads");
        drop(peek);
        assert!(shared.cancelled(), "a peek left last kept the download going");
    }

    /// An HLS song's prefetch, paused at 0:30, gets the segment 0:30 is in, and only that.
    #[test]
    fn warming_an_hls_prefetch_at_its_position_fetches_that_segment() {
        // An ADTS frame: AAC-LC, 44.1 kHz stereo.
        let frame = |payload: usize| {
            let len = payload + 7;
            let mut f = vec![0xFF, 0xF1, (1 << 6) | (4 << 2), (2 << 6) | ((len >> 11) & 3) as u8, ((len >> 3) & 0xFF) as u8, (((len & 7) << 5) as u8) | 0x1F, 0xFC];
            f.resize(len, 0x21);
            f
        };
        let segment = bytes::Bytes::from(frame(100).repeat(4));
        let starts: Vec<f64> = (0..8).map(|k| k as f64 * 7.0).collect();
        let shared = super::Shared::segmented(starts, 56_000, None, true);
        for i in 0..super::HEAD_BLOCKS {
            shared.put(i, segment.clone());
        }
        let warm = std::thread::spawn({
            let shared = shared.clone();
            move || super::warm_at(&shared, Duration::from_secs(30))
        });
        let claimed = loop {
            match shared.claim() {
                super::Claim::Wait if !warm.is_finished() => std::thread::yield_now(),
                c => break c,
            }
        };
        assert!(matches!(claimed, super::Claim::Block(4)), "0:30 is in the segment from 0:28");
        shared.put(4, segment);
        warm.join().unwrap().unwrap();
        assert!(matches!(shared.claim(), super::Claim::Wait), "fetching more than that segment");
        assert!(!shared.cancelled());
    }

    /// Nor is anything fetched for a format whose seek would read most of the file.
    #[test]
    fn warming_an_mp4_prefetch_fetches_nothing() {
        let shared = super::Shared::new(super::FIRST + super::BLOCK * 8, 0, None, false, true);
        super::warm_at(&shared, Duration::from_secs(30)).unwrap();
        assert!(matches!(shared.claim(), super::Claim::Block(0)));
        assert!(matches!(shared.claim(), super::Claim::Block(1)));
        assert!(matches!(shared.claim(), super::Claim::Wait));
    }

    /// A restored song's prefetch can wait hours for Play, past its URL's expiry: it asks
    /// nothing more meanwhile, and once it plays, the rest comes from a fresh URL.
    #[tokio::test]
    async fn a_prefetch_held_past_its_url_expiry_plays_from_a_fresh_one() {
        use std::io::Read;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let total = super::FIRST + super::BLOCK * 3;
        let data: Arc<Vec<u8>> = Arc::new((0..total).map(|i| (i % 251) as u8).collect());
        let asked = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn({
            let (data, asked) = (data.clone(), asked.clone());
            async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let (data, asked) = (data.clone(), asked.clone());
                    tokio::spawn(async move {
                        let mut request = Vec::new();
                        while !request.ends_with(b"\r\n\r\n") {
                            let mut chunk = [0; 1024];
                            match socket.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => request.extend_from_slice(&chunk[..n]),
                            }
                        }
                        asked.fetch_add(1, Ordering::Relaxed);
                        let line = String::from_utf8_lossy(&request).lines().next().unwrap_or_default().to_owned();
                        // The old URL has expired; the fresh one serves the asked range.
                        let range = line.split("range=").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|r| r.split_once('-'));
                        let body = match range.filter(|_| line.contains("/fresh")) {
                            Some((a, b)) => data[a.parse::<usize>().unwrap()..=b.parse::<usize>().unwrap()].to_vec(),
                            None => {
                                let _ = socket.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                                return;
                            }
                        };
                        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = socket.write_all(head.as_bytes()).await;
                        let _ = socket.write_all(&body).await;
                    });
                }
            }
        });
        let refreshes = Arc::new(AtomicUsize::new(0));
        let refresh: super::Refresh = Arc::new({
            let (refreshes, fresh) = (refreshes.clone(), format!("{base}/fresh?test=1"));
            move || {
                refreshes.fetch_add(1, Ordering::Relaxed);
                let fresh = fresh.clone();
                Box::pin(async move { Ok(super::Media::File(fresh)) })
            }
        });
        // Its start, fetched at launch.
        let shared = super::Shared::new(total, 0, None, false, true);
        for i in 0..super::HEAD_BLOCKS {
            let (a, b) = shared.range(i);
            shared.put(i, bytes::Bytes::copy_from_slice(&data[a as usize..=b as usize]));
        }
        let download = tokio::spawn(super::download(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            super::Media::File(format!("{base}/old?test=1")), String::new(), shared.clone(), Some(refresh),
        ));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(asked.load(Ordering::Relaxed), 0, "a held prefetch asked for more");
        let played = tokio::task::spawn_blocking({
            let shared = shared.clone();
            move || {
                let mut out = Vec::new();
                super::StreamReader::new(shared).read_to_end(&mut out).map(|_| out)
            }
        });
        let played = tokio::time::timeout(Duration::from_secs(10), played).await.expect("it didn't play through").unwrap().unwrap();
        server.abort();
        download.abort();
        assert!(played == *data, "it played other bytes than the file's");
        assert!(refreshes.load(Ordering::Relaxed) >= 1);
    }

    /// A real podcast's newest episode played the way an RSS episode is: found past its
    /// tracking redirects, downloaded in `Range` requests, decoded as MP3, seeked.
    /// `cargo test --release -- --ignored feed_file_live --nocapture`
    #[tokio::test]
    #[ignore]
    async fn feed_file_live() {
        let (http, ua) = (reqwest::Client::new(), crate::webmusic::UA);
        let rss = http.get("https://feeds.npr.org/510289/podcast.xml").header("User-Agent", ua).send().await.unwrap().text().await.unwrap();
        let tag = &rss[rss.find("<enclosure").unwrap()..];
        let url = tag[tag.find(" url=\"").unwrap() + 6..].split('"').next().unwrap().replace("&amp;", "&");
        let (file, size) = super::probe_feed(&http, &url, ua).await.unwrap();
        println!("{url}\n  -> {file}: {size} bytes");
        let shared = super::Shared::feed(size, 0, false);
        let t = Instant::now();
        super::download(http, super::Media::Feed(file), ua.to_owned(), shared.clone(), None).await;
        assert!(shared.error().is_none(), "{:?}", shared.error());
        println!("  downloaded in {:?}", t.elapsed());
        let mut d = super::decoder(shared.clone(), true).unwrap();
        let (ch, rate) = (d.channels().get() as usize, d.sample_rate().get() as usize);
        let secs = d.by_ref().count() as f64 / (ch * rate) as f64;
        println!("  {ch} ch {rate} Hz, {secs:.1} s");
        assert!(secs > 60.0, "too short: {secs} s");
        let mut d = super::decoder(shared, true).unwrap();
        let half = Duration::from_secs_f64(secs / 2.0);
        let t = Instant::now();
        d.try_seek(half).unwrap();
        println!("  seek to {:.1} s took {:?}", half.as_secs_f64(), t.elapsed());
        let left = d.count() as f64 / (ch * rate) as f64;
        println!("  {left:.1} s left");
        // Coarse: an estimate from the bitrate.
        assert!((left - (secs - half.as_secs_f64())).abs() < 5.0, "seek off");
    }
}
