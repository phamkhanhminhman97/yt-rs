//! yt-rs is a fork of Aeri (ytm-rs) that also browses and plays YouTube's videos
//! (`tube.rs`, `ui/tube.rs`). What sets a copy of it apart from Aeri on the same
//! computer is here, so the two never share settings, sign-ins or updates.

/// The data folder's name and the credential store's service: Aeri's are `ytm-rs`.
pub const NAME: &str = "yt-rs";

/// The window's title.
pub const TITLE: &str = "yt-rs";

/// The launch agent that opens the app at sign-in (macOS), and its label.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const LAUNCH_AGENT: &str = "io.github.phamkhanhminhman97.yt-rs";

/// Aeri's releases never take this copy's place: it's built from source, and updated by
/// merging Aeri's changes into it.
pub const SELF_UPDATE: bool = false;

/// The tallest a video plays at until another height is picked: Aeri's is 720, for music
/// videos beside their lyrics. Here the video is what's watched.
pub const VIDEO_QUALITY: u32 = 1080;
