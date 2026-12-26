//! Direct InnerTube `/player` call using the visionOS client.
//!
//! As of Oct 2026 this client returns plain (unciphered) stream URLs that need neither
//! signature deobfuscation nor a PO token, and googlevideo serves every byte range for
//! them; the web clients' streams need a PO token or get cut off after 1 MiB, so this
//! is the path for everyone except signed-in Premium accounts (see `webmusic.rs`).
//! Some networks get a YouTube experiment that cuts this client's file URLs off at
//! 1 MiB too (Nov 2026); its HLS segments still play there (`hls_audio`, `hls.rs`).
//! Mirrors yt-dlp's `visionos` client definition; update together if YouTube changes it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::locale::ENGLISH;
use crate::proxy::Over;

pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
pub const IOS_PRODUCER_UA: &str = "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";

/// The audio format a stream is picked in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    /// To play: whichever sounds best, Opus or AAC.
    Play,
    /// A download saved as .m4a: AAC only.
    Aac,
    /// A download saved as .opus: Opus first, AAC where the song has none.
    Opus,
}

pub struct Stream {
    pub url: String,
    pub size: u64,
    pub duration_ms: u64,
    /// dB above YouTube's -14 LUFS loudness target (positive = louder).
    pub loudness_db: Option<f32>,
    /// Opus in WebM; otherwise AAC in MP4.
    pub opus: bool,
    pub itag: u32,
    /// What the format's metadata gives as its bitrate (bps), average first.
    pub bitrate: Option<u64>,
}

/// A format's bitrate (bps) by its metadata: the average one where it gives that.
pub fn bitrate(format: &Value) -> Option<u64> {
    format["averageBitrate"].as_u64().or(format["bitrate"].as_u64()).filter(|&b| b > 0)
}

/// A format's loudness relative to YouTube's target, falling back to the track-level
/// figure in `playerConfig.audioConfig`.
pub fn loudness(resp: &Value, format: &Value) -> Option<f32> {
    format["loudnessDb"].as_f64().map(|v| v as f32).or_else(|| {
        let a = &resp["playerConfig"]["audioConfig"];
        let track = a["trackAbsoluteLoudnessLkfs"].as_f64().or_else(|| a["perceptualLoudnessDb"].as_f64())?;
        Some((track - a["loudnessTargetLkfs"].as_f64().unwrap_or(-14.0)) as f32)
    })
}

/// The audio format with `itag`, in the video's own language. A video with dubbed audio
/// lists each itag once for every language, the dubs first (Arabic leads, alphabetically).
/// The original track says so in its `xtags`; failing that, the default one.
pub fn audio_format(formats: &[Value], itag: u64) -> Option<&Value> {
    audio_format_in(formats, itag, None)
}

/// [`audio_format`], in the audio track picked (yt-rs: its `audioTrack` id) where it has it.
fn audio_format_in<'a>(formats: &'a [Value], itag: u64, track: Option<&str>) -> Option<&'a Value> {
    let same = || formats.iter().filter(move |f| f["itag"] == itag);
    let picked = track.and_then(|t| same().find(|f| f["audioTrack"]["id"] == t));
    picked.or_else(|| same().find(|f| f["xtags"].as_str().is_some_and(is_original))).or_else(|| same().find(|f| f["audioTrack"]["audioIsDefault"] == true)).or_else(|| same().next())
}

/// `xtags` (URL-safe base64 of a protobuf of key/value pairs) holds `acont=original` for a
/// video's original audio track, where a dub has `acont=dubbed` or `acont=dubbed-auto`.
fn is_original(xtags: &str) -> bool {
    use base64::Engine;
    // The pair's key and value, each after its field tag and length.
    const PAIR: &[u8] = b"\x05acont\x12\x08original";
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(xtags.trim_end_matches('=')).is_ok_and(|b| b.windows(PAIR.len()).any(|w| w == PAIR))
}

/// The Android VR client's queue for an album's playlist (`OLAK5uy_…`). Unlike the web
/// clients, which list a track's music video when it has one, it lists the album's songs.
/// Needs no sign-in or PO token. Mirrors Morphe's "Play albums songs" patch
/// (github.com/MorpheApp/morphe-patches, `PlaylistRequest.java`); update together.
pub async fn album_queue(http: &reqwest::Client, playlist_id: &str) -> anyhow::Result<Value> {
    const VERSION: &str = "1.73.21";
    let body = json!({
        "context": {"client": {
            "clientName": "ANDROID_VR",
            "clientVersion": VERSION,
            "deviceMake": "Pico",
            "deviceModel": "A8110",
            "osName": "Android",
            "osVersion": "10",
            "androidSdkVersion": 29,
            // English whatever Settings › Song info says, so the playlist's title says
            // "Album - …" (`album_songs` reads it).
            "hl": ENGLISH.hl,
            "gl": ENGLISH.gl,
        }},
        "playlistId": playlist_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    Ok(http
        .post("https://youtubei.googleapis.com/youtubei/v1/next?prettyPrint=false")
        .header("User-Agent", format!("com.google.android.apps.youtube.vr.pico/{VERSION} (Linux; U; Android 10; A8110 Build/QKQ1) gzip"))
        .header("X-YouTube-Client-Name", "28")
        .header("X-YouTube-Client-Version", VERSION)
        .timeout(std::time::Duration::from_secs(8))
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// Opus (itag 251, about 130-160 kbps) when the song has it and `want` takes it, else AAC.
/// `track`: the audio track picked, where it isn't the video's own.
pub async fn audio_stream(http: &reqwest::Client, video_id: &str, visitor_data: &str, want: Want, track: Option<&str>) -> anyhow::Result<Stream> {
    let resp = player_response(http, video_id, visitor_data).await?;
    pick_audio(&resp, video_id, want, track, "visionOS")
}

/// [`audio_stream`] as iOS Producer, for a Made for Kids song (see [`IOS_PRODUCER`]).
pub async fn ios_producer_audio_stream(http: &reqwest::Client, video_id: &str, visitor_data: &str) -> anyhow::Result<Stream> {
    let resp = player_with(http, video_id, visitor_data, &IOS_PRODUCER).await?;
    pick_audio(&resp, video_id, Want::Aac, None, "iOS Producer")
}

fn pick_audio(resp: &Value, video_id: &str, want: Want, track: Option<&str>, client_label: &str) -> anyhow::Result<Stream> {
    // Opus in WebM (251) when it's wanted; AAC-LC in MP4 (140), HE-AAC (139) as fallbacks.
    let formats = resp["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let itags: &[u64] = if want == Want::Aac { &[140, 139] } else { &[251, 140, 139] };
    itags
        .iter()
        .find_map(|itag| {
            let f = audio_format_in(formats, *itag, track)?;
            log::info!("{client_label}: {video_id} itag {itag} ({} kbps)", f["averageBitrate"].as_u64().or(f["bitrate"].as_u64()).unwrap_or(0) / 1000);
            Some(Stream {
                url: f["url"].as_str()?.to_owned(),
                size: f["contentLength"].as_str()?.parse().ok()?,
                duration_ms: f["approxDurationMs"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0),
                loudness_db: loudness(resp, f),
                opus: *itag == 251,
                itag: *itag as u32,
                bitrate: bitrate(f),
            })
        })
        .ok_or_else(|| anyhow::anyhow!("no audio stream in {client_label} player response"))
}

/// The AAC stream as HLS segments: what plays where YouTube cuts the visionOS player's
/// progressive URLs off at 1 MiB without a PO token (see `hls.rs`).
pub struct HlsStream {
    /// Each segment's start (s) and URL.
    pub segments: Vec<(f64, String)>,
    pub duration_ms: u64,
    pub loudness_db: Option<f32>,
}

/// HLS audio: itag 234, the AAC-LC of itag 140. (233, HE-AAC, needs SBR, which
/// Symphonia's decoder doesn't do.)
pub async fn hls_audio(http: &reqwest::Client, video_id: &str, visitor_data: &str, track: Option<&str>) -> anyhow::Result<HlsStream> {
    let resp = player_response(http, video_id, visitor_data).await?;
    let found = hls_audio_in(http, video_id, &resp, track).await;
    // Its playlists refused (yt-rs): they may be for an address this computer has left.
    if found.as_ref().is_err_and(|e| e.is::<reqwest::Error>()) {
        forget(video_id);
    }
    found
}

async fn hls_audio_in(http: &reqwest::Client, video_id: &str, resp: &Value, track: Option<&str>) -> anyhow::Result<HlsStream> {
    let master_url = resp["streamingData"]["hlsManifestUrl"].as_str().ok_or_else(|| anyhow::anyhow!("no HLS manifest in visionOS player response"))?;
    let get = |url: String| async move {
        // Errors leave the URL out: it carries this computer's address (logs).
        let r = http.get(url).header("User-Agent", UA).timeout(std::time::Duration::from_secs(8)).send().await.and_then(reqwest::Response::error_for_status).map_err(reqwest::Error::without_url)?;
        anyhow::Ok(r.text().await.map_err(reqwest::Error::without_url)?)
    };
    let formats = resp["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let aac = audio_format_in(formats, 140, track);
    let track = aac.and_then(|f| f["audioTrack"]["id"].as_str());
    let master = get(master_url.to_owned()).await?;
    let media_url = hls_audio_playlist(&master, "234", track).ok_or_else(|| anyhow::anyhow!("no AAC audio (234) in the HLS manifest"))?;
    let (segments, listed) = hls_segments(&get(media_url).await?);
    anyhow::ensure!(!segments.is_empty(), "empty HLS audio playlist");
    let duration_ms = aac.and_then(|f| f["approxDurationMs"].as_str()?.parse().ok()).unwrap_or((listed * 1000.0) as u64);
    log::info!("visionOS: {video_id} HLS itag 234 ({} segments)", segments.len());
    Ok(HlsStream { segments, duration_ms, loudness_db: loudness(resp, aac.unwrap_or(&Value::Null)) })
}

/// The URI of an HLS master playlist's audio rendition in `group`: the one of `track`
/// (an `audioTrack` id, see [`audio_format`]) when the video has dubs, which the group
/// lists too, and none of them marked default.
fn hls_audio_playlist(master: &str, group: &str, track: Option<&str>) -> Option<String> {
    let group = format!("GROUP-ID=\"{group}\"");
    // A rendition without a URI plays from the video variants: of no use here.
    let renditions = || master.lines().filter(|l| l.starts_with("#EXT-X-MEDIA:") && l.contains("TYPE=AUDIO") && l.contains(&group) && l.contains("URI=\""));
    let wanted = track.map(|t| format!("YT-EXT-AUDIO-CONTENT-ID=\"{t}\""));
    let l = wanted.and_then(|w| renditions().find(|l| l.contains(&w))).or_else(|| renditions().next())?;
    let uri = &l[l.find("URI=\"")? + 5..];
    Some(uri[..uri.find('"')?].to_owned())
}

/// A media playlist's segments, each one's start (s, the `#EXTINF` durations before it)
/// and URL, and their length in all.
fn hls_segments(media: &str) -> (Vec<(f64, String)>, f64) {
    let (mut out, mut at, mut dur) = (Vec::new(), 0.0, 0.0);
    for line in media.lines().map(str::trim) {
        if let Some(d) = line.strip_prefix("#EXTINF:") {
            dur = d.split(',').next().and_then(|d| d.trim().parse().ok()).unwrap_or(0.0);
        } else if !line.is_empty() && !line.starts_with('#') {
            out.push((at, line.to_owned()));
            at += dur;
            dur = 0.0;
        }
    }
    (out, at)
}

/// A video's H.264 in fragmented MP4, and the VP9 there is over it.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoStream {
    pub url: String,
    pub itag: u32,
    /// Bytes in the whole file, when the player says.
    pub size: Option<u64>,
    pub width: u32,
    pub height: u32,
    /// Last byte of the header.
    pub init_end: u64,
    /// First and last byte of the fragment index.
    pub index: (u64, u64),
    /// The one its URL was made for.
    pub user_agent: String,
    /// The player's HLS master playlist, where the file's URL is refused partway (see
    /// [`hls_video`]); `None` for a stream from elsewhere.
    pub hls: Option<String>,
    /// What YouTube names its quality (yt-rs): 1080 for 1080p.
    pub quality: u32,
    /// The VP9 to play instead (yt-rs), where more than 1080p was asked for: YouTube has no
    /// H.264 over that. It's in the HLS playlist only.
    pub vp9: Option<Taller>,
    /// (yt-rs)
    pub storyboard: Option<Storyboard>,
}

/// A picture over 1080p: how tall it is, and what YouTube names its quality.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taller {
    pub height: u32,
    pub quality: u32,
}

/// The little pictures over a video's seek bar (yt-rs): one every so often, laid out in
/// sheets.
#[derive(Clone, Debug, PartialEq)]
pub struct Storyboard {
    /// A sheet's, with `$M` for its number.
    url: String,
    /// One picture, in pixels.
    pub size: [u32; 2],
    count: u32,
    /// Columns and rows on a sheet.
    grid: [u32; 2],
    /// Seconds from one to the next.
    every: f32,
}

impl Storyboard {
    /// The largest pictures the player's answer lists. Its spec has the sheets' URL, then
    /// each size of them: `width#height#count#columns#rows#ms#name#signature`.
    fn of(resp: &Value) -> Option<Self> {
        let spec = resp["storyboards"]["playerStoryboardSpecRenderer"]["spec"].as_str()?;
        let mut parts = spec.split('|');
        let url = parts.next()?;
        parts.enumerate().filter_map(|(level, part)| {
            let fields: Vec<&str> = part.split('#').collect();
            let &[w, h, count, columns, rows, ms, name, sigh] = fields.as_slice() else { return None };
            let n = |s: &str| s.parse::<u32>().ok().filter(|&n| n > 0);
            // Without an interval, all of them spread over the video: the smallest, which has them so.
            let every = n(ms)? as f32 / 1000.0;
            let url = format!("{}&sigh={sigh}", url.replace("$L", &level.to_string()).replace("$N", name));
            Some(Self { url, size: [n(w)?, n(h)?], count: n(count)?, grid: [n(columns)?, n(rows)?], every })
        }).max_by_key(|s| s.size[0])
    }

    /// The picture at `secs`: its sheet's URL, and its column and row there.
    pub fn at(&self, secs: f32) -> (String, [u32; 2]) {
        let i = ((secs / self.every) as u32).min(self.count - 1);
        let [columns, rows] = self.grid;
        let on = i % (columns * rows);
        (self.url.replace("$M", &(i / (columns * rows)).to_string()), [on % columns, on / columns])
    }

    /// Where column `x`, row `y` is on a sheet. The last sheet is cut off after its last row,
    /// so it goes by the sheet's own size.
    pub fn part(&self, [x, y]: [u32; 2], sheet: egui::Vec2) -> egui::Rect {
        let one = egui::vec2(self.size[0] as f32, self.size[1] as f32) / sheet;
        egui::Rect::from_min_size(egui::pos2(x as f32 * one.x, y as f32 * one.y), one)
    }
}

/// The player plays the video, but has no H.264 of it.
#[derive(Debug)]
pub struct NoH264;

impl std::fmt::Display for NoH264 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no H.264 video in visionOS player response")
    }
}

impl std::error::Error for NoH264 {}

/// The best of `formats` at most `max_height` tall. Of two as tall, the lower frame rate:
/// a 60 fps video takes twice the decoding. Its height is the one YouTube names it by
/// (yt-rs: [`named`]).
pub(crate) fn pick_video(formats: &[Value], max_height: u64) -> Option<&Value> {
    formats
        .iter()
        .filter(|f| plays_h264(f))
        .filter(|f| named(f).is_some_and(|p| p <= max_height))
        .max_by_key(|f| (named(f), std::cmp::Reverse(f["fps"].as_u64())))
}

/// Whether `format` is H.264 in MP4, all this app shows.
pub(crate) fn plays_h264(format: &Value) -> bool {
    format["mimeType"].as_str().is_some_and(|m| m.starts_with("video/mp4") && m.contains("avc1"))
}

/// The quality YouTube names `format` by: 1080 for "1080p60", which is 1920x804 of a film and
/// 1080x1920 of a tall video. One it doesn't name goes by its shorter side.
pub(crate) fn named(format: &Value) -> Option<u64> {
    let label = format["qualityLabel"].as_str().and_then(|l| l.split('p').next()?.parse().ok());
    label.or_else(|| {
        let h = format["height"].as_u64()?;
        Some(format["width"].as_u64().map_or(h, |w| w.min(h)))
    })
}

/// Whether `format` is VP9 in the usual range of colours, not HDR's (yt-rs).
fn is_vp9(format: &Value) -> bool {
    format["mimeType"].as_str().is_some_and(|m| m.starts_with("video/webm") && (m.contains("\"vp9\"") || m.contains("vp09.00")))
}

/// Whether `format` is VP9 over the tallest H.264 there is, and this computer plays it.
pub(crate) fn plays_vp9(format: &Value) -> bool {
    is_vp9(format) && named(format).is_some_and(|p| p > H264_MOST) && crate::video::plays_vp9()
}

/// The tallest YouTube has H.264 of.
const H264_MOST: u64 = 1080;

/// visionOS's file of it, at the URL it came with.
fn picked(formats: &[Value], max_height: u64) -> Option<VideoStream> {
    pick_video(formats, max_height).and_then(|f| video_file(f, f["url"].as_str()?.to_owned(), UA))
}

/// The file `format` describes, at `url` (which `user_agent` is to fetch).
pub(crate) fn video_file(format: &Value, url: String, user_agent: &str) -> Option<VideoStream> {
    let f = format;
    let range = |v: &Value| Some((v["start"].as_str()?.parse().ok()?, v["end"].as_str()?.parse().ok()?));
    let (_, init_end) = range(&f["initRange"])?;
    Some(VideoStream { url, itag: f["itag"].as_u64()? as u32, size: f["contentLength"].as_str().and_then(|n| n.parse().ok()), width: f["width"].as_u64()? as u32, height: f["height"].as_u64()? as u32, init_end, index: range(&f["indexRange"])?, user_agent: user_agent.to_owned(), hls: None, quality: named(f)? as u32, vp9: None, storyboard: None })
}

pub async fn video_stream(http: &reqwest::Client, video_id: &str, visitor_data: &str, max_height: u64) -> anyhow::Result<VideoStream> {
    let resp = player_response(http, video_id, visitor_data).await?;
    let formats = resp["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut stream = picked(formats, max_height).ok_or(NoH264)?;
    stream.hls = resp["streamingData"]["hlsManifestUrl"].as_str().map(str::to_owned);
    stream.vp9 = taller(formats, max_height, plays_vp9);
    stream.storyboard = Storyboard::of(&resp);
    Ok(stream)
}

/// The best of `formats` that `plays`, at most `max_height`.
fn taller(formats: &[Value], max_height: u64, plays: impl Fn(&Value) -> bool) -> Option<Taller> {
    let best = formats.iter().filter(|f| plays(f) && named(f) <= Some(max_height)).max_by_key(|f| named(f))?;
    Some(Taller { height: best["height"].as_u64()? as u32, quality: named(best)? as u32 })
}

/// The visionOS player's answers of late (yt-rs). A video's sound, its picture and what
/// there is to pick from are all in the same one, and so it's asked once for them, and
/// before a video is opened that the pointer rests on.
static ANSWERS: Mutex<VecDeque<Answer>> = Mutex::new(VecDeque::new());
/// How many are kept: each is about 90 KB. And how many of those may be of videos only
/// expected to be opened: the one that plays isn't pushed out by the pointer going over others.
const ANSWERS_KEPT: usize = 8;
const EXPECTED_KEPT: usize = 4;
/// How long: the URLs in them work for 6 hours.
const ANSWER_LASTS: Duration = Duration::from_secs(4 * 3600);

struct Answer {
    /// The video, the visitor ID it was asked with, and the way out it went (`exit`): its URLs
    /// only work from the same address.
    of: (String, String, u32),
    at: SystemTime,
    /// Nothing but `expect` asked for it yet.
    expected: bool,
    /// Empty until it's in: who asks meanwhile waits for it, and gets it if it's a failure too.
    json: Arc<tokio::sync::OnceCell<Result<String, NoAnswer>>>,
}

tokio::task_local! {
    /// The way out the player is being asked by, where it's not the app's (`backend::ask_by`).
    pub static ASKED_BY: u32;
}

/// The way out the player is asked by.
fn exit() -> u32 {
    ASKED_BY.try_with(|by| *by).unwrap_or_else(|_| crate::proxy::exit())
}

/// `video_id`'s answers are asked for again: the URLs in them don't work.
pub fn forget(video_id: &str) {
    ANSWERS.lock().unwrap().retain(|a| a.of.0 != video_id);
}

/// The visionOS player's whole answer for `video_id`, kept from before or asked for.
pub async fn player_response(http: &reqwest::Client, video_id: &str, visitor_data: &str) -> anyhow::Result<Value> {
    Ok(serde_json::from_str(kept_or(false, video_id, visitor_data, || player_with(http, video_id, visitor_data, &VISIONOS)).await?.as_str())?)
}

/// Has that answer here for when the video is opened.
pub async fn expect(http: &reqwest::Client, video_id: &str, visitor_data: &str) -> anyhow::Result<()> {
    kept_or(true, video_id, visitor_data, || player_with(http, video_id, visitor_data, &VISIONOS)).await.map(drop)
}

/// The answer kept for `video_id`, or what `ask` gets.
async fn kept_or<F: Future<Output = Result<Value, NoAnswer>>>(expected: bool, video_id: &str, visitor_data: &str, ask: impl FnOnce() -> F) -> anyhow::Result<String> {
    let of = (video_id.to_owned(), visitor_data.to_owned(), exit());
    let json = {
        let mut answers = ANSWERS.lock().unwrap();
        answers.retain(|a| a.at.elapsed().is_ok_and(|t| t < ANSWER_LASTS));
        let kept = answers.iter().position(|a| a.of == of).and_then(|i| answers.remove(i));
        let mut answer = kept.unwrap_or_else(|| Answer { of, at: SystemTime::now(), expected, json: Arc::default() });
        answer.expected &= expected;
        let json = answer.json.clone();
        answers.push_front(answer);
        let mut room = EXPECTED_KEPT;
        answers.retain(|a| {
            let fits = !a.expected || room > 0;
            room -= usize::from(a.expected && fits);
            fits
        });
        answers.truncate(ANSWERS_KEPT);
        json
    };
    let answer = json.get_or_init(|| async { ask().await.map(|v| v.to_string()) }).await.clone();
    // One that failed is for those who waited for it: the next to ask asks again.
    if answer.is_err() {
        ANSWERS.lock().unwrap().retain(|a| !Arc::ptr_eq(&a.json, &json));
    }
    Ok(answer?)
}

/// The video as HLS segments, each one's start (s) and URL: what plays where
/// YouTube refuses the file's URL past its first minute or so. Its H.264 in the variant as tall as the
/// file (`height`), whose segments are the file's fragments, or else the tallest under it.
/// Or with `vp9` its VP9, `height` tall (yt-rs).
pub async fn hls_video(http: &reqwest::Client, master_url: &str, user_agent: &str, height: u32, vp9: bool) -> anyhow::Result<crate::hls::MediaPlaylist> {
    let get = |url: String| async move {
        let r = http.get(url).header("User-Agent", user_agent).timeout(std::time::Duration::from_secs(8)).send().await.and_then(reqwest::Response::error_for_status).map_err(reqwest::Error::without_url)?;
        let base = r.url().clone();
        anyhow::Ok((base, r.text().await.map_err(reqwest::Error::without_url)?))
    };
    let (base, master) = get(master_url.to_owned()).await?;
    let codec = if vp9 { "vp09.00" } else { "avc1" };
    let (uri, tall, bandwidth) = hls_video_variant(&master, codec, height).filter(|(_, tall, _)| !vp9 || *tall == height).ok_or_else(|| anyhow::anyhow!("no {codec} video in the HLS manifest"))?;
    let (base, media) = get(base.join(&uri)?.into()).await?;
    let playlist = crate::hls::media_playlist(&base, &media)?;
    log::info!("video: HLS {tall}p in {codec}, {} segments", playlist.segments.len());
    Ok(crate::hls::MediaPlaylist { bandwidth, ..playlist })
}

/// The URI of the variant in `codec` in an HLS master playlist that's `height` tall, or else the
/// tallest under it; of two as tall, the lower frame rate (as [`pick_video`]). With its height, and
/// the most bits a second it takes.
fn hls_video_variant(master: &str, codec: &str, height: u32) -> Option<(String, u32, u32)> {
    let attr = |l: &str, name: &str| {
        let v = &l[l.find(&format!("{name}="))? + name.len() + 1..];
        Some(v.split(',').next()?.trim_matches('"').to_owned())
    };
    let mut lines = master.lines().map(str::trim);
    let mut best: Option<(u32, std::cmp::Reverse<u32>, String, u32)> = None;
    while let Some(l) = lines.next() {
        let Some(inf) = l.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
        let Some(uri) = lines.next().filter(|u| !u.is_empty() && !u.starts_with('#')) else { continue };
        // CODECS lists the audio after a comma inside its quotes.
        let codecs = inf.find("CODECS=\"").map(|at| &inf[at + 8..]).and_then(|c| c.split('"').next()).unwrap_or_default();
        if !codecs.split(',').any(|c| c.starts_with(codec)) {
            continue;
        }
        let Some(h) = attr(inf, "RESOLUTION").and_then(|r| r.split_once('x')?.1.parse::<u32>().ok()).filter(|&h| h <= height) else { continue };
        let fps = attr(inf, "FRAME-RATE").and_then(|f| f.parse::<f64>().ok()).map_or(0, |f| f.round() as u32);
        // The file's own height first, then the tallest; of the same, the lower frame rate.
        let key = (if h == height { u32::MAX } else { h }, std::cmp::Reverse(fps));
        if best.as_ref().is_none_or(|(bh, bf, ..)| key > (*bh, *bf)) {
            best = Some((key.0, key.1, uri.to_owned(), attr(inf, "BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0)));
        }
    }
    best.map(|(h, _, uri, bandwidth)| (uri, if h == u32::MAX { height } else { h }, bandwidth))
}

/// A client the player is asked as, with the profile yt-dlp uses for it
/// (`yt_dlp/extractor/youtube/_base.py`).
struct Client {
    name: &'static str,
    /// `X-YouTube-Client-Name`.
    id: &'static str,
    version: &'static str,
    ua: &'static str,
    model: &'static str,
    os: &'static str,
    os_version: &'static str,
}

const VISIONOS: Client = Client { name: "VISIONOS", id: "101", version: "1.02", ua: UA, model: "RealityDevice17,1", os: "visionOS", os_version: "26.5.23O471" };

/// What plays Made for Kids songs, which visionOS says aren't available (#497): direct
/// AAC files, with no PO token or cipher.
const IOS_PRODUCER: Client = Client { name: "IOS_PRODUCER", id: "92", version: "0.147.945", ua: IOS_PRODUCER_UA, model: "iPhone16,2", os: "iPhone", os_version: "18.3.2.22D82" };

async fn player_with(http: &reqwest::Client, video_id: &str, visitor_data: &str, client: &Client) -> Result<Value, NoAnswer> {
    let body = json!({
        "context": {"client": {
            "clientName": client.name,
            "clientVersion": client.version,
            "deviceMake": "Apple",
            "deviceModel": client.model,
            "userAgent": client.ua,
            "osName": client.os,
            "osVersion": client.os_version,
            // English: why a song can't play is matched as English text (`ui::responses`).
            "hl": ENGLISH.hl,
            "gl": ENGLISH.gl,
            "visitorData": visitor_data,
        }},
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let sent = http
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", client.ua)
        .header("X-YouTube-Client-Name", client.id)
        .header("X-YouTube-Client-Version", client.version)
        .header("X-Goog-Visitor-Id", visitor_data)
        .header("Origin", "https://www.youtube.com")
        .timeout(std::time::Duration::from_secs(8))
        .json(&body)
        .send()
        .await;
    let over = Over::of(sent.as_ref().ok().and_then(reqwest::Response::remote_addr));
    let failed = |e: reqwest::Error| {
        let failed = Failed { over, error: Arc::new(e.without_url()) };
        log::info!("{} player: {video_id} failed ({over}): {:#}", client.name, anyhow::Error::from(failed.clone()));
        NoAnswer::Failed(failed)
    };
    let answer = sent.map_err(failed)?;
    if let Err(e) = answer.error_for_status_ref() {
        let kind = answer.headers().get("content-type").map_or("no content type", |t| content_type(t.to_str().unwrap_or_default())).to_owned();
        let said = error_page(&answer.text().await.unwrap_or_default());
        log::info!("{} player: {video_id} HTTP {} ({over}), {kind}: {said}", client.name, e.status().map_or(0, |s| s.as_u16()));
        return Err(NoAnswer::Failed(Failed { over, error: Arc::new(e.without_url()) }));
    }
    let resp: Value = answer.json().await.map_err(failed)?;

    let status = &resp["playabilityStatus"];
    if status["status"] != "OK" {
        let refused = Refused {
            status: status["status"].as_str().unwrap_or("UNPLAYABLE").to_owned(),
            reason: status["reason"].as_str().unwrap_or("no reason given").to_owned(),
            over,
        };
        log::info!("{} player: {video_id} {refused} ({over})", client.name);
        return Err(NoAnswer::Refused(refused));
    }
    log::info!("{} player: {video_id} OK ({over})", client.name);
    Ok(resp)
}

/// A `Content-Type` header, for the log: its `type/subtype`, or "other" for what isn't one.
fn content_type(header: &str) -> &str {
    let kind = header.split(';').next().unwrap_or_default().trim();
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b));
    if kind.len() <= 40 && kind.split_once('/').is_some_and(|(a, b)| plain(a) && plain(b)) { kind } else { "other" }
}

/// An error page, for the log: how long it is, and the API's own name for the error if it
/// gives one, such as PERMISSION_DENIED. None of its text, which may repeat the request's
/// address or cookies.
fn error_page(body: &str) -> String {
    let json = serde_json::from_str::<Value>(body).unwrap_or_default();
    let status = json["error"]["status"].as_str().filter(|s| (1..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'));
    format!("{}{} bytes", status.map(|s| format!("{s}, ")).unwrap_or_default(), body.len())
}

/// Why there's no video in the player's answer, for each who waited for it.
#[derive(Clone, Debug)]
enum NoAnswer {
    Failed(Failed),
    Refused(Refused),
}

impl From<NoAnswer> for anyhow::Error {
    fn from(why: NoAnswer) -> Self {
        match why {
            NoAnswer::Failed(e) => e.into(),
            NoAnswer::Refused(e) => e.into(),
        }
    }
}

/// The player's request got no answer, or an HTTP error for one. `over`: what it went over.
#[derive(Clone, Debug)]
pub struct Failed {
    pub over: Over,
    pub error: Arc<reqwest::Error>,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.error.status().is_some() { "YouTube's player answered with an error" } else { "YouTube's player didn't answer" })
    }
}

impl std::error::Error for Failed {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.error)
    }
}

/// The player's `playabilityStatus` when it won't play the video: `status` is
/// LOGIN_REQUIRED, UNPLAYABLE, ERROR and so on, `reason` the words it gives, `over` what
/// the answer came over.
#[derive(Clone, Debug)]
pub struct Refused {
    pub status: String,
    pub reason: String,
    pub over: Over,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.status, self.reason)
    }
}

impl std::error::Error for Refused {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_text_of_an_error_page_is_logged() {
        let denied = r#"{"error": {"code": 403, "message": "Your IP 203.0.113.7", "status": "PERMISSION_DENIED"}}"#;
        assert_eq!(error_page(denied), format!("PERMISSION_DENIED, {} bytes", denied.len()));
        for body in [
            "<title>Sorry 203.0.113.7</title>",
            r#"{"error": {"status": "Your IP 203.0.113.7"}}"#,
            r#"{"error": {"status": "SID=ABCDEF"}}"#,
            r#"{"error": {"status": ""}}"#,
            r#"{"error": "DENIED"}"#,
            "[1]",
            "",
        ] {
            assert_eq!(error_page(body), format!("{} bytes", body.len()));
        }
        assert_eq!(content_type("text/html; charset=utf-8"), "text/html");
        assert_eq!(content_type("application/vnd.api+json;ip=203.0.113.7"), "application/vnd.api+json");
        for header in ["", "text", "text/", "a/b/c", "SID=AbCdEf/x", "text/html 203.0.113.7", "2001:db8::17/x", &format!("text/{}", "x".repeat(40))] {
            assert_eq!(content_type(header), "other", "{header}");
        }
    }

    #[test]
    fn hls_audio_rendition_and_segments() {
        let master = "#EXTM3U\n\
            #EXT-X-MEDIA:URI=\"https://m/itag/233/index.m3u8\",TYPE=AUDIO,GROUP-ID=\"233\",NAME=\"Default\"\n\
            #EXT-X-MEDIA:URI=\"https://m/itag/234/index.m3u8\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"Default\",DEFAULT=YES\n\
            #EXT-X-STREAM-INF:BANDWIDTH=149344,CODECS=\"avc1.4D400C,mp4a.40.2\",AUDIO=\"234\"\n\
            https://m/video.m3u8\n";
        assert_eq!(hls_audio_playlist(master, "234", None).as_deref(), Some("https://m/itag/234/index.m3u8"));
        // A track the manifest doesn't name: the group's first.
        assert_eq!(hls_audio_playlist(master, "234", Some("en.4")).as_deref(), Some("https://m/itag/234/index.m3u8"));
        assert_eq!(hls_audio_playlist(master, "140", None), None);
        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:7\n#EXTINF:7.0,\nhttps://s/0\n#EXTINF:7.0,\nhttps://s/1\n#EXTINF:5.04,\nhttps://s/2\n#EXT-X-ENDLIST\n";
        assert_eq!(hls_segments(media), (vec![(0.0, "https://s/0".to_owned()), (7.0, "https://s/1".to_owned()), (14.0, "https://s/2".to_owned())], 19.04));
        // A duration that doesn't read counts as 0 s: the song still plays.
        let odd = "#EXTM3U\n#EXTINF:7.0,\nhttps://s/0\n#EXTINF:abc,\nhttps://s/1\n#EXTINF:5.0,\nhttps://s/2\n#EXT-X-ENDLIST\n";
        assert_eq!(hls_segments(odd), (vec![(0.0, "https://s/0".to_owned()), (7.0, "https://s/1".to_owned()), (7.0, "https://s/2".to_owned())], 12.0));
    }

    #[test]
    fn video_is_the_tallest_h264_within_the_limit() {
        let format = |itag: u64, mime: &str, height: u64| json!({"itag": itag, "mimeType": mime, "height": height, "width": height * 16 / 9, "url": format!("u{itag}"), "contentLength": "90000", "initRange": {"start": "0", "end": "740"}, "indexRange": {"start": "741", "end": "2000"}});
        let formats = [format(137, "video/mp4; codecs=\"avc1.640028\"", 1080), format(136, "video/mp4; codecs=\"avc1.4D401F\"", 720), format(135, "video/mp4; codecs=\"avc1.4D401E\"", 480), format(247, "video/webm; codecs=\"vp9\"", 720), format(398, "video/mp4; codecs=\"av01.0.05M.08\"", 720)];
        let v = picked(&formats, 720).unwrap();
        assert_eq!((v.url.as_str(), v.height, v.init_end, v.index), ("u136", 720, 740, (741, 2000)));
        assert_eq!((v.itag, v.size, v.quality), (136, Some(90000), 720));
        assert_eq!(picked(&formats, 480).unwrap().url, "u135");
        assert_eq!(picked(&formats, 100), None);
        assert_eq!(picked(&formats[3..], 1080), None);
        // The 30 fps one of the same height, whichever comes first.
        let at = |itag: u64, fps: u64| {
            let mut f = format(itag, "video/mp4; codecs=\"avc1.4D401F\"", 720);
            f["fps"] = json!(fps);
            f
        };
        assert_eq!(picked(&[at(298, 60), at(136, 30)], 720).unwrap().url, "u136");
        assert_eq!(picked(&[at(136, 30), at(298, 60)], 720).unwrap().url, "u136");
    }

    #[test]
    fn the_seek_bars_pictures_are_found_on_their_sheets() {
        // As aqz-KE-bpKQ's spec has it, its signatures cut short.
        let of = |spec: &str| Storyboard::of(&json!({"storyboards": {"playerStoryboardSpecRenderer": {"spec": spec}}}));
        let board = of("https://i.ytimg.com/sb/x/storyboard3_L$L/$N.jpg?sqp=a|48#27#100#10#10#0#default#rs$A|80#45#128#10#10#5000#M$M#rs$B|160#90#128#5#5#5000#M$M#rs$C").unwrap();
        assert_eq!(board.size, [160, 90]);
        let sheet = |n: u32| format!("https://i.ytimg.com/sb/x/storyboard3_L2/M{n}.jpg?sqp=a&sigh=rs$C");
        assert_eq!(board.at(0.0), (sheet(0), [0, 0]));
        assert_eq!(board.at(34.0), (sheet(0), [1, 1]));
        assert_eq!(board.at(125.0), (sheet(1), [0, 0]));
        // Past the last: the last.
        assert_eq!(board.at(9000.0), (sheet(5), [2, 0]));
        // The last sheet has one row.
        assert_eq!(board.part([2, 0], egui::vec2(800.0, 90.0)), egui::Rect::from_min_max(egui::pos2(0.4, 0.0), egui::pos2(0.6, 1.0)));
        assert_eq!(of("https://x/$L/$N|48#27#100#10#10#0#default#rs$A"), None);
        assert_eq!(Storyboard::of(&json!({})), None);
    }

    #[test]
    fn hls_video_is_the_files_height_in_h264() {
        // Shaped as D8VEhcPeSlc's manifest has it: H.264 then VP9, one height twice.
        let master = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=248387,CODECS=\"avc1.4D400D,mp4a.40.5\",RESOLUTION=426x182,FRAME-RATE=24,AUDIO=\"233\"\n\
            https://m/182a\n\
            #EXT-X-STREAM-INF:BANDWIDTH=332946,CODECS=\"avc1.4D400D,mp4a.40.2\",RESOLUTION=426x182,FRAME-RATE=24,AUDIO=\"234\"\n\
            https://m/182b\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1058465,CODECS=\"avc1.4D401E,mp4a.40.2\",RESOLUTION=854x364,FRAME-RATE=24,AUDIO=\"234\"\n\
            https://m/364\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1506662,CODECS=\"avc1.4D401F,mp4a.40.2\",RESOLUTION=1280x544,FRAME-RATE=60,AUDIO=\"234\"\n\
            https://m/544-60\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1506662,CODECS=\"avc1.4D401F,mp4a.40.2\",RESOLUTION=1280x544,FRAME-RATE=24,AUDIO=\"234\"\n\
            https://m/544\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1304800,CODECS=\"vp09.00.31.08,mp4a.40.2\",RESOLUTION=1280x720,FRAME-RATE=24,AUDIO=\"234\"\n\
            https://m/vp9\n";
        assert_eq!(hls_video_variant(master, "avc1", 544), Some(("https://m/544".to_owned(), 544, 1506662)));
        assert_eq!(hls_video_variant(master, "avc1", 364), Some(("https://m/364".to_owned(), 364, 1058465)));
        // No variant that tall: the tallest under it, never VP9's.
        assert_eq!(hls_video_variant(master, "avc1", 720), Some(("https://m/544".to_owned(), 544, 1506662)));
        assert_eq!(hls_video_variant(master, "avc1", 200), Some(("https://m/182a".to_owned(), 182, 248387)));
        assert_eq!(hls_video_variant(master, "avc1", 100), None);
        assert_eq!(hls_video_variant(master, "vp09.00", 720), Some(("https://m/vp9".to_owned(), 720, 1304800)));
    }

    #[test]
    fn a_dubbed_videos_hls_plays_its_own_track() {
        // Shaped as a dubbed video's manifest has it (0e3GPea1Tyg): the dubs first, none default.
        let master = "#EXTM3U\n\
            #EXT-X-MEDIA:URI=\"https://m/234/ar\",TYPE=AUDIO,GROUP-ID=\"234\",LANGUAGE=\"ar\",NAME=\"Arabic - dubbed\",YT-EXT-AUDIO-CONTENT-ID=\"ar.3\",DEFAULT=NO\n\
            #EXT-X-MEDIA:URI=\"https://m/234/en\",TYPE=AUDIO,GROUP-ID=\"234\",LANGUAGE=\"en-US\",NAME=\"American English - original\",YT-EXT-AUDIO-CONTENT-ID=\"en-US.4\",DEFAULT=NO\n";
        assert_eq!(hls_audio_playlist(master, "234", Some("en-US.4")).as_deref(), Some("https://m/234/en"));
        assert_eq!(hls_audio_playlist(master, "234", None).as_deref(), Some("https://m/234/ar"));
        // One without a URI, first: skipped.
        let uriless = format!("#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"Muxed\"\n{master}");
        assert_eq!(hls_audio_playlist(&uriless, "234", None).as_deref(), Some("https://m/234/ar"));
    }

    #[test]
    fn a_dubbed_video_plays_its_original_track() {
        // xtags as YouTube sends them for 0e3GPea1Tyg: acont=dubbed:lang=ar, acont=original:lang=en-US.
        let (dub, original) = ("Cg8KBWFjb250EgZkdWJiZWQKCgoEbGFuZxICYXI", "ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw");
        assert!(is_original(original) && !is_original(dub) && !is_original("not base64!"));
        let f = |itag: u64, xtags: Option<&str>, id: &str, default: bool| {
            let mut f = json!({"itag": itag, "url": format!("https://a/{itag}/{id}"), "audioTrack": {"id": id, "audioIsDefault": default}});
            if let Some(x) = xtags {
                f["xtags"] = json!(x);
            }
            f
        };
        let dubbed = [f(140, Some(dub), "ar.3", false), f(140, Some(original), "en-US.4", true), f(251, Some(dub), "ar.3", true), f(251, Some(original), "en-US.4", false)];
        assert_eq!(audio_format(&dubbed, 140).unwrap()["url"], "https://a/140/en-US.4");
        // The original even where a dub is marked default.
        assert_eq!(audio_format(&dubbed, 251).unwrap()["url"], "https://a/251/en-US.4");
        // The one picked, and the original for one it hasn't got.
        assert_eq!(audio_format_in(&dubbed, 251, Some("ar.3")).unwrap()["url"], "https://a/251/ar.3");
        assert_eq!(audio_format_in(&dubbed, 251, Some("vi.3")).unwrap()["url"], "https://a/251/en-US.4");
        // Without xtags, the default track.
        let untagged = [f(140, None, "ar.3", false), f(140, None, "en.4", true)];
        assert_eq!(audio_format(&untagged, 140).unwrap()["url"], "https://a/140/en.4");
        // A song with one track: its only format, as before.
        let song = [json!({"itag": 140, "url": "https://a/140"})];
        assert_eq!(audio_format(&song, 140).unwrap()["url"], "https://a/140");
        assert_eq!(audio_format(&song, 251), None);
    }

    #[test]
    fn a_tall_video_goes_by_its_width() {
        let f = |w: u64, h: u64| json!({"mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": w, "height": h, "fps": 30});
        let picked = |formats: &[Value], most| pick_video(formats, most).map(|f| (f["width"].as_u64().unwrap(), f["height"].as_u64().unwrap()));
        let tall = [f(1080, 1920), f(720, 1280), f(480, 854)];
        assert_eq!(picked(&tall, 1080), Some((1080, 1920)));
        assert_eq!(picked(&tall, 720), Some((720, 1280)));
        // One wider than 16:9 still goes by its height.
        assert_eq!(picked(&[f(1920, 800), f(1280, 534)], 720), Some((1280, 534)));
    }

    /// A film's 1440p is 1072 lines tall, as CHARGE's (UXqq0ZvbOnk) is: it goes by its name.
    #[test]
    fn a_wide_film_goes_by_youtubes_names() {
        let f = |label: &str, w: u64, h: u64, codec: &str| json!({"mimeType": format!("video/x; codecs=\"{codec}\""), "qualityLabel": label, "width": w, "height": h, "fps": 24});
        let film = [f("2160p", 3840, 1608, "vp9"), f("1440p", 2560, 1072, "vp9"), f("1080p", 1920, 804, "vp9")];
        let over = |f: &Value| named(f) > Some(H264_MOST);
        let at = |most| taller(&film, most, over).map(|t| (t.height, t.quality));
        assert_eq!([at(2160), at(1440), at(1080)], [Some((1608, 2160)), Some((1072, 1440)), None]);
        let tall = [f("1440p60", 1440, 2560, "vp9")];
        assert_eq!(taller(&tall, 2160, over), Some(Taller { height: 2560, quality: 1440 }));
    }

    /// Everyone who asks at once gets the one answer, a failure too, and only then is it asked
    /// for again. Another way out has answers of its own.
    #[tokio::test]
    async fn one_answer_does_for_all_who_ask() {
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let ask = |ok: bool| {
            let asked = &asked;
            move || async move {
                asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await;
                if ok { Ok(json!({"n": 1})) } else { Err(NoAnswer::Refused(Refused { status: "ERROR".into(), reason: "gone".into(), over: Over::V4 })) }
            }
        };
        let count = || asked.swap(0, std::sync::atomic::Ordering::Relaxed);
        let of = |ok| kept_or(false, "shared-answer", "visitor", ask(ok));
        let (a, b, c) = tokio::join!(of(false), of(false), of(false));
        assert!([a, b, c].iter().all(|r| r.as_ref().unwrap_err().is::<Refused>()));
        assert_eq!(count(), 1);
        let (a, b) = tokio::join!(of(true), of(true));
        assert_eq!((a.unwrap(), b.unwrap(), count()), ("{\"n\":1}".into(), "{\"n\":1}".into(), 1));
        of(true).await.unwrap();
        assert_eq!(count(), 0);
        ASKED_BY.scope(7_000, of(true)).await.unwrap();
        ASKED_BY.scope(7_000, of(true)).await.unwrap();
        assert_eq!(count(), 1);
        // The pointer going over others doesn't push it out.
        for i in 0..20 {
            kept_or(true, &format!("pointed-at-{i}"), "visitor", ask(true)).await.unwrap();
        }
        count();
        of(true).await.unwrap();
        assert_eq!(count(), 0);
        forget("shared-answer");
        of(true).await.unwrap();
        assert_eq!(count(), 1);
    }

    #[test]
    fn pick_audio_prefers_opus_then_aac() {
        let resp = json!({
            "streamingData": {
                "adaptiveFormats": [
                    {"itag": 139, "url": "https://a/139", "contentLength": "1126625", "approxDurationMs": "182000"},
                    {"itag": 251, "url": "https://a/251", "contentLength": "2200000", "approxDurationMs": "182000"}
                ]
            }
        });
        let opus = pick_audio(&resp, "seTbuUPzwFw", Want::Play, None, "visionOS").unwrap();
        assert_eq!((opus.url.as_str(), opus.size, opus.opus), ("https://a/251", 2_200_000, true));
        let aac = pick_audio(&resp, "seTbuUPzwFw", Want::Aac, None, "iOS Producer").unwrap();
        assert_eq!((aac.url.as_str(), aac.size, aac.opus), ("https://a/139", 1_126_625, false));
    }
}
