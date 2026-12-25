//! Waiting for a signed-in stream YouTube holds back until the ads before it would be over,
//! and giving that up once nobody wants the stream any more.

use std::time::{Duration, SystemTime};

use tokio::time::Instant;

/// When a googlevideo `url` stops working (Unix time, s): its `expire`.
pub fn expires(url: &str) -> Option<u64> {
    let url = url::Url::parse(url).ok()?;
    url.query_pairs().find(|(k, _)| k == "expire")?.1.parse().ok()
}

/// The longest wait for a stream's `available_at` (a 30 s ad, and some): one asking
/// for more is passed over.
const MAX_WAIT: Duration = Duration::from_secs(45);

/// How long to wait at `now` (Unix time, s) before a stream that's `available_at` can
/// be fetched.
fn wait_for(available_at: Option<f64>, now: f64) -> anyhow::Result<Duration> {
    let secs = available_at.map_or(0.0, |at| at - now);
    if !secs.is_finite() || secs <= 0.0 {
        return Ok(Duration::ZERO);
    }
    anyhow::ensure!(secs <= MAX_WAIT.as_secs_f64(), "YouTube holds this stream back for {secs:.0} s");
    Ok(Duration::from_secs_f64(secs))
}

/// How often a held-back stream is asked whether it's open yet.
const PROBE_EVERY: Duration = Duration::from_millis(250);

/// What googlevideo's answer to a probe (`status`; `None` when it failed) means, `left`
/// before the stream's `available_at`: `None` when it's open, else how long to wait
/// before going on. It holds the stream back with 403s only, and opens it 2–4 s before
/// `available_at`.
fn after_probe(status: Option<u16>, left: Duration) -> Option<Duration> {
    match status {
        Some(200 | 206) => None,
        // Held back, or the request got no answer (a dropped connection): asked again.
        Some(403) | None => Some(left.min(PROBE_EVERY)),
        // Not the hold: the rest of the wait, as before.
        Some(_) => Some(left),
    }
}

/// Asked during a wait for a stream: whether what it's for is moot now (the song was
/// skipped), so the wait ends without another request.
pub type Cancel<'a> = &'a (dyn Fn() -> bool + Send + Sync);

/// A wait for a stream ended early: what it was for is moot.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no longer wanted")
    }
}

impl std::error::Error for Cancelled {}

/// Sleeps `d`, looking at `cancel` every `PROBE_EVERY`.
async fn pause(d: Duration, cancel: Cancel<'_>) -> Result<(), Cancelled> {
    let until = Instant::now() + d;
    loop {
        if cancel() {
            return Err(Cancelled);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        tokio::time::sleep(left.min(PROBE_EVERY)).await;
    }
}

/// Waits until googlevideo lets the File stream be fetched: at most until `until`, which
/// is when its ads are over, asking for its first byte every `PROBE_EVERY` meanwhile.
/// `probe` gets what's left of the wait as its timeout, and answers with the status.
async fn wait_until_open<F: Future<Output = Option<u16>>>(until: Instant, cancel: Cancel<'_>, mut probe: impl FnMut(Duration) -> F) -> Result<(), Cancelled> {
    loop {
        if cancel() {
            return Err(Cancelled);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        let status = probe(left).await;
        // What's left after the probe, which may have taken most of it.
        let left = until.saturating_duration_since(Instant::now());
        match after_probe(status, left) {
            Some(d) => pause(d, cancel).await?,
            None => {
                log::info!("the stream opened {:.1} s early", left.as_secs_f64());
                return Ok(());
            }
        }
    }
}

/// How long is left of a stream's `available_at`.
fn held_back(available_at: Option<f64>) -> anyhow::Result<Duration> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let wait = wait_for(available_at, now)?;
    if !wait.is_zero() {
        log::info!("waiting up to {:.1} s for the stream, as YouTube asks", wait.as_secs_f64());
    }
    Ok(wait)
}

/// Waits until the file at `url` may be fetched.
pub async fn wait_for_file(http: &reqwest::Client, url: &str, user_agent: &str, available_at: Option<f64>, cancel: Cancel<'_>) -> anyhow::Result<()> {
    let wait = held_back(available_at)?;
    if !wait.is_zero() {
        let probe = |left| {
            let get = http.get(url).header("User-Agent", user_agent).header(reqwest::header::RANGE, "bytes=0-0").timeout(left);
            async move { get.send().await.ok().map(|r| r.status().as_u16()) }
        };
        wait_until_open(Instant::now() + wait, cancel, probe).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;

    #[test]
    fn a_stream_waits_until_it_is_available_and_no_longer_than_max_wait() {
        let now = 1_796_321_720.25;
        // No ad, or its time is past (the ads count from the second it was asked in).
        assert_eq!(wait_for(None, now).unwrap(), Duration::ZERO);
        assert_eq!(wait_for(Some(1_796_321_720.0), now).unwrap(), Duration::ZERO);
        // A 5.5 s skippable ad: fractions count.
        assert_eq!(wait_for(Some(now + 5.5), now).unwrap(), Duration::from_millis(5500));
        // A 30 s ad.
        assert_eq!(wait_for(Some(now + 30.0), now).unwrap(), Duration::from_secs(30));
        assert_eq!(wait_for(Some(now + MAX_WAIT.as_secs_f64()), now).unwrap(), MAX_WAIT);
        // Longer: this stream is passed over, not waited for.
        assert!(wait_for(Some(now + MAX_WAIT.as_secs_f64() + 1.0), now).is_err());
        assert_eq!(wait_for(Some(f64::NAN), now).unwrap(), Duration::ZERO);
    }

    #[test]
    fn a_held_back_stream_is_asked_again_until_it_opens() {
        let left = Duration::from_millis(4600);
        // Open: no more waiting, whatever the ads would take.
        assert_eq!(after_probe(Some(206), left), None);
        assert_eq!(after_probe(Some(200), left), None);
        // Still held back: asked again soon, but not past `available_at`.
        assert_eq!(after_probe(Some(403), left), Some(PROBE_EVERY));
        assert_eq!(after_probe(Some(403), Duration::from_millis(100)), Some(Duration::from_millis(100)));
        // A connection dropped says nothing: asked again as well.
        assert_eq!(after_probe(None, left), Some(PROBE_EVERY));
        // Some other answer: the rest of the wait, as before probing.
        assert_eq!(after_probe(Some(500), left), Some(left));
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_probe_does_not_make_the_wait_longer() {
        let start = Instant::now();
        let until = start + Duration::from_secs(5);
        let probes = std::sync::atomic::AtomicUsize::new(0);
        // A probe that times out (all it's given: what's left), with no answer.
        let probe = |left| {
            probes.fetch_add(1, Ordering::Relaxed);
            async move {
                tokio::time::sleep(left).await;
                None
            }
        };
        wait_until_open(until, &|| false, probe).await.unwrap();
        // Done at `available_at`, not after another 5 s.
        assert_eq!(Instant::now(), until);
        assert_eq!(probes.load(Ordering::Relaxed), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_skipped_song_stops_the_wait_without_another_probe() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        let start = Instant::now();
        let skipped = Arc::new(AtomicBool::new(false));
        let probes = AtomicUsize::new(0);
        // Held back (403), and skipped as the first answer comes.
        let probe = |_| {
            probes.fetch_add(1, Ordering::Relaxed);
            skipped.store(true, Ordering::Relaxed);
            async { Some(403) }
        };
        let cancel = || skipped.load(Ordering::Relaxed);
        assert!(wait_until_open(start + Duration::from_secs(30), &cancel, probe).await.is_err());
        assert_eq!(probes.load(Ordering::Relaxed), 1);
        assert_eq!(Instant::now(), start);

        // Skipped during the rest of a wait (a server error): it ends within a step.
        let start = Instant::now();
        let skipped = Arc::new(AtomicBool::new(false));
        let later = skipped.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            later.store(true, Ordering::Relaxed);
        });
        let probes = AtomicUsize::new(0);
        let probe = |_| {
            probes.fetch_add(1, Ordering::Relaxed);
            async { Some(500) }
        };
        let cancel = || skipped.load(Ordering::Relaxed);
        assert!(wait_until_open(start + Duration::from_secs(30), &cancel, probe).await.is_err());
        assert_eq!(probes.load(Ordering::Relaxed), 1);
        assert!(Instant::now() - start <= Duration::from_secs(1) + PROBE_EVERY);
        // One that doesn't probe ends too.
        let start = Instant::now();
        assert!(pause(Duration::from_secs(30), &|| true).await.is_err());
        assert_eq!(Instant::now(), start);
    }
}
