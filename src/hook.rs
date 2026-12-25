//! Where a song's hook starts, for the preview Alt over a song row plays: YouTube's most
//! replayed part, else most of the way in (late in a song is more often the hook than early).

use crate::heatmap::Heatmap;

/// How long a preview plays.
pub const PREVIEW_SECS: u32 = 15;
/// Started this long before it, so its first word isn't clipped.
const LEAD_MS: i32 = 800;

/// What the start was found from, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    MostReplayed,
    Guess,
}

/// Where to start a preview of a song `secs` long, in ms. `heat`: what came back in time.
pub fn start(heat: Option<&Heatmap>, secs: u32) -> (u32, Found) {
    let song_ms = secs as i32 * 1000;
    let (at, found) = match heat.filter(|h| h.fits(secs as f32)).and_then(|h| h.peak) {
        Some(peak) => ((peak * song_ms as f32) as i32, Found::MostReplayed),
        None => (song_ms * 4 / 5, Found::Guess),
    };
    (fit(at - LEAD_MS, secs), found)
}

/// `at` moved back so a whole preview plays before the song ends.
fn fit(at: i32, secs: u32) -> u32 {
    let last = secs.saturating_sub(PREVIEW_SECS) as i32 * 1000;
    at.min(last).max(0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_replayed_part_then_most_of_the_way_in() {
        let heat = Heatmap { points: vec![0.0; 100], secs: 200.0, peak: Some(0.6) };
        assert_eq!(start(Some(&heat), 200), (119_200, Found::MostReplayed));
        // Another cut's graph isn't believed.
        assert_eq!(start(Some(&heat), 300).1, Found::Guess);
        assert_eq!(start(None, 200), (159_200, Found::Guess));
    }

    #[test]
    fn a_whole_preview_fits_before_the_end() {
        assert_eq!(fit(195_000, 200), 185_000);
        assert_eq!(fit(5_000, 10), 0);
        assert_eq!(fit(-300, 200), 0);
    }
}
