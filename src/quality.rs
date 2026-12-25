//! What the playing song's audio is: its codec, bitrate (but for one that keeps
//! every sample) and sample rate, and where it came from, for Song info and the
//! pill on Now Playing.

/// The audio codec of a stream or file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Opus,
    Aac,
    Mp3,
    Flac,
    /// Apple Lossless, in an MP4.
    Alac,
    /// PCM as it is, in a WAV.
    Wav,
    Unknown,
}

impl Codec {
    /// By a file's extension (or a URL's path), for a podcast's file. An .m4a or .mp4
    /// counts as AAC: which of AAC and ALAC it holds, only the file tells.
    pub fn from_ext(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "opus" | "ogg" | "oga" | "webm" | "weba" => Codec::Opus,
            "flac" => Codec::Flac,
            "wav" | "wave" => Codec::Wav,
            "alac" => Codec::Alac,
            "m4a" | "mp4" | "aac" | "m4b" => Codec::Aac,
            "mp3" => Codec::Mp3,
            _ => Codec::Unknown,
        }
    }

    /// Whether it keeps every sample: then it's the sample rate that says how good it is, and
    /// a bitrate says nothing.
    pub fn lossless(self) -> bool {
        matches!(self, Codec::Flac | Codec::Alac | Codec::Wav)
    }

    /// The extension at the end of `url`'s path, before any query.
    pub fn from_url(url: &str) -> Self {
        let path = url.split(['?', '#']).next().unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or_default();
        name.rsplit_once('.').map_or(Codec::Unknown, |(_, ext)| Self::from_ext(ext))
    }

    /// Codec names are the same in every language.
    fn name(self) -> Option<&'static str> {
        match self {
            Codec::Opus => Some("Opus"),
            Codec::Aac => Some("AAC"),
            Codec::Mp3 => Some("MP3"),
            Codec::Flac => Some("FLAC"),
            Codec::Alac => Some("ALAC"),
            Codec::Wav => Some("WAV"),
            Codec::Unknown => None,
        }
    }
}

/// Where the playing audio came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// YouTube Music's stream.
    Stream,
    /// The stream a Premium account gets (the web player's).
    Premium,
    /// A podcast episode's own file, from its RSS feed.
    Podcast,
    /// A stream kept on disk when it last played (Settings › Storage), and whether it was
    /// Premium's.
    Cached { premium: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    pub codec: Codec,
    /// YouTube's format number, where the stream is one of YouTube's.
    pub itag: Option<u32>,
    /// Average bitrate.
    pub kbps: Option<u32>,
    /// The decoder's own rate, before any resampling for the output device. Only known
    /// once it plays.
    pub sample_rate: Option<u32>,
    pub origin: Origin,
}

/// The average bitrate of `bytes` over `duration_ms`, else `fallback_bps` (what the
/// stream's metadata says). `None` where neither is known.
pub fn kbps(bytes: u64, duration_ms: u64, fallback_bps: Option<u64>) -> Option<u32> {
    let avg = (bytes > 0 && duration_ms > 0).then(|| (bytes * 8 + duration_ms / 2) / duration_ms);
    avg.or_else(|| fallback_bps.map(|b| (b + 500) / 1000)).filter(|&k| k > 0).map(|k| k.min(u32::MAX as u64) as u32)
}

impl StreamInfo {
    pub fn new(codec: Codec, itag: Option<u32>, kbps: Option<u32>, origin: Origin) -> Self {
        Self { codec, itag, kbps: kbps.filter(|&k| k > 0), sample_rate: None, origin }
    }

    /// The pill's text. Codec and bitrate, e.g. "Opus · 130 kbps"; for a codec that keeps
    /// every sample, its sample rate instead, e.g. "FLAC · 96 kHz".
    /// `None` when nothing of it is known.
    pub fn short(&self) -> Option<String> {
        join(self.parts(false))
    }

    /// With the sample rate in any case, e.g. "Opus · 130 kbps · 48 kHz".
    pub fn full(&self) -> Option<String> {
        join(self.parts(true))
    }

    /// A bitrate is never shown for a codec that keeps every sample (it says nothing of it).
    fn parts(&self, rate: bool) -> Vec<String> {
        let lossless = self.codec.lossless();
        let mut out: Vec<String> = self.codec.name().map(str::to_owned).into_iter().collect();
        if !lossless {
            out.extend(self.kbps.filter(|&k| k > 0).map(|k| crate::tr!("ui-audio-kbps", kbps = k)));
        }
        if rate || lossless {
            out.extend(self.sample_rate.filter(|&r| r > 0).map(|r| crate::tr!("ui-audio-khz", khz = khz(r))));
        }
        out
    }

    /// Where it came from, in plain words.
    pub fn origin_label(&self) -> String {
        match &self.origin {
            Origin::Stream => crate::tr!("ui-audio-origin-stream").to_owned(),
            Origin::Premium => crate::tr!("ui-audio-origin-premium").to_owned(),
            Origin::Podcast => crate::tr!("ui-audio-origin-podcast").to_owned(),
            Origin::Cached { premium: false } => crate::tr!("ui-audio-origin-cached").to_owned(),
            Origin::Cached { premium: true } => crate::tr!("ui-audio-origin-cached-premium").to_owned(),
        }
    }
}

fn join(parts: Vec<String>) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// 48000 → "48", 44100 → "44.1".
fn khz(rate: u32) -> String {
    format!("{}", rate as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_info_reads_codec_bitrate_and_rate() {
        let mut i = StreamInfo::new(Codec::Opus, Some(251), Some(130), Origin::Stream);
        i.sample_rate = Some(48_000);
        assert_eq!(i.short().as_deref(), Some("Opus · 130 kbps"));
        assert_eq!(i.full().as_deref(), Some("Opus · 130 kbps · 48 kHz"));
        i.sample_rate = Some(44_100);
        i.codec = Codec::Aac;
        assert_eq!(i.full().as_deref(), Some("AAC · 130 kbps · 44.1 kHz"));
        assert_eq!(i.origin_label(), "YouTube Music stream");
    }

    #[test]
    fn what_is_not_known_is_left_out_never_zero() {
        let mut i = StreamInfo::new(Codec::Aac, Some(234), None, Origin::Stream);
        assert_eq!(i.full().as_deref(), Some("AAC"));
        i.sample_rate = Some(44_100);
        assert_eq!(i.full().as_deref(), Some("AAC · 44.1 kHz"));
        assert_eq!(StreamInfo::new(Codec::Mp3, None, Some(0), Origin::Podcast).full().as_deref(), Some("MP3"));
        let mut none = StreamInfo::new(Codec::Unknown, None, None, Origin::Podcast);
        assert_eq!(none.short(), None);
        none.sample_rate = Some(0);
        assert_eq!(none.full(), None);
        assert_eq!(none.origin_label(), "Podcast");
    }

    #[test]
    fn average_bitrate_comes_before_the_metadata_one() {
        // 3 min of 130 kbps: 2_925_000 bytes.
        assert_eq!(kbps(2_925_000, 180_000, Some(160_000)), Some(130));
        assert_eq!(kbps(0, 180_000, Some(160_123)), Some(160));
        assert_eq!(kbps(2_925_000, 0, Some(128_000)), Some(128));
        assert_eq!(kbps(0, 0, None), None);
        assert_eq!(kbps(0, 0, Some(0)), None);
    }

    #[test]
    fn origins_read_in_plain_words() {
        assert_eq!(StreamInfo::new(Codec::Opus, Some(774), Some(256), Origin::Premium).origin_label(), "Premium stream");
        assert_eq!(StreamInfo::new(Codec::Mp3, None, None, Origin::Podcast).origin_label(), "Podcast");
    }

    /// What it is and how it's kept, to the pill's text and Song info's.
    #[test]
    fn each_format_reads_as_what_it_is() {
        use Codec::*;
        for (codec, kbps, rate, pill, full) in [
            (Opus, Some(130), Some(48_000), Some("Opus · 130 kbps"), Some("Opus · 130 kbps · 48 kHz")),
            (Aac, Some(256), Some(44_100), Some("AAC · 256 kbps"), Some("AAC · 256 kbps · 44.1 kHz")),
            (Mp3, None, Some(48_000), Some("MP3"), Some("MP3 · 48 kHz")),
            // One that keeps every sample never shows a bitrate, though its size gives one.
            (Flac, Some(1_411), Some(44_100), Some("FLAC · 44.1 kHz"), Some("FLAC · 44.1 kHz")),
            (Alac, None, None, Some("ALAC"), Some("ALAC")),
            (Wav, Some(2_304), Some(0), Some("WAV"), Some("WAV")),
            // A codec there's no name for here (Vorbis) is never called by another's.
            (Unknown, Some(192), Some(44_100), Some("192 kbps"), Some("192 kbps · 44.1 kHz")),
            (Unknown, None, None, None, None),
        ] {
            let mut i = StreamInfo::new(codec, None, kbps, Origin::Podcast);
            i.sample_rate = rate;
            assert_eq!(i.short().as_deref(), pill, "{codec:?}, {kbps:?} kbps, {rate:?} Hz");
            assert_eq!(i.full().as_deref(), full, "{codec:?}, {kbps:?} kbps, {rate:?} Hz");
        }
    }

    #[test]
    fn codecs_by_extension_and_url() {
        assert_eq!(Codec::from_ext("M4A"), Codec::Aac);
        assert_eq!(Codec::from_ext("webm"), Codec::Opus);
        assert_eq!([Codec::from_ext("flac"), Codec::from_ext("FLAC")], [Codec::Flac; 2]);
        assert_eq!([Codec::from_ext("wav"), Codec::from_ext("Wave")], [Codec::Wav; 2]);
        assert_eq!(Codec::from_ext("alac"), Codec::Alac);
        assert_eq!(Codec::from_url("https://example.com/a/song.flac?token=1"), Codec::Flac);
        assert!(Codec::Flac.lossless() && Codec::Alac.lossless() && Codec::Wav.lossless());
        assert!(![Codec::Opus, Codec::Aac, Codec::Mp3, Codec::Unknown].iter().any(|c| c.lossless()));
        assert_eq!(Codec::from_url("https://host/ep/123.mp3?tracking=1"), Codec::Mp3);
        assert_eq!(Codec::from_url("https://host/episode"), Codec::Unknown);
        assert_eq!(Codec::from_url("https://host.example/ep"), Codec::Unknown);
    }
}
