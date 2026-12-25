//! How this copy was installed (an app bundle, a portable folder, a Flatpak), starting it
//! again, and GitHub's API, which yt-dlp's releases are asked of.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The version this was built as: the release workflow's (`YTM_VERSION`), which for a
/// nightly is the version it leads up to with its build number
/// (`0.4.1-nightly.20261126` from Cargo.toml's 0.4.0), or Cargo.toml's.
pub fn build_version() -> String {
    option_env!("YTM_VERSION").filter(|v| !v.is_empty()).unwrap_or(env!("CARGO_PKG_VERSION")).to_owned()
}

/// Whether this copy runs from the AppImage, which marks it with `appimage.txt` beside
/// the binary inside it.
pub fn appimage() -> bool {
    static APPIMAGE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *APPIMAGE.get_or_init(|| cfg!(target_os = "linux") && std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("appimage.txt").exists())).unwrap_or(false))
}

/// Whether this copy runs as a Flatpak. Flatpak owns it, so like the .deb it never
/// replaces itself, and there's no package to download either: Flatpak updates it.
pub fn flatpak() -> bool {
    static FLATPAK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FLATPAK.get_or_init(|| cfg!(target_os = "linux") && in_flatpak(Path::new("/.flatpak-info"), std::env::var_os("YTM_UPDATE_FLATPAK").is_some()))
}

/// Every Flatpak sandbox has `/.flatpak-info` (`info`), outside one nothing does.
/// `FLATPAK_ID` isn't asked: it's set in the sandbox too, but can be passed on to
/// programs started outside it. `pretend` is the dev hook.
fn in_flatpak(info: &Path, pretend: bool) -> bool {
    pretend || info.is_file()
}

/// The `.app` bundle a binary is in (`X.app/Contents/MacOS/ytm-rs`).
pub(crate) fn bundle_of(exe: &Path) -> Option<&Path> {
    exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app"))
}

/// The portable build's folder: the download ships a `portable.txt` beside the exe
/// (on macOS inside the app bundle, where code signing allows it), which keeps
/// settings in `data` next to it (next to the bundle) and has updates replace it in place.
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if let Some(app) = bundle_of(&exe) {
        // Opened without being moved out of quarantine, macOS runs the app from a
        // random read-only copy; there's no folder beside it to keep data in.
        if app.to_string_lossy().contains("/AppTranslocation/") {
            return None;
        }
        if !app.join("Contents/Resources/portable.txt").exists() {
            return None;
        }
        return app.parent().map(Path::to_path_buf);
    }
    let dir = exe.parent()?.to_path_buf();
    dir.join("portable.txt").exists().then_some(dir)
}

/// `--after=<pid>`: wait for that process to exit first (see [`wait_for_predecessor`]).
const AFTER_FLAG: &str = "--after=";

/// A relaunch (`--after=<pid>`) waits for the copy that started it to exit, so the two
/// never run at once. Before anything else, even the single-instance handoff.
pub fn wait_for_predecessor() {
    let pid = std::env::args_os().skip(1).find_map(|a| a.to_str()?.strip_prefix(AFTER_FLAG)?.parse().ok());
    if let Some(pid) = pid {
        wait_for_exit(pid);
    }
}

/// Start `exe` once this process has exited: it waits for this one
/// ([`wait_for_predecessor`]), so this process can take as long as it needs to close.
pub fn start_after_exit(exe: &Path) -> bool {
    start_after_exit_with_args(exe, &[])
}

/// Start again with extra arguments, after this process exits.
pub fn start_after_exit_with_args(exe: &Path, args: &[&str]) -> bool {
    let after = format!("{AFTER_FLAG}{}", std::process::id());
    #[cfg(target_os = "macos")]
    if let Some(app) = bundle_of(exe) {
        // Through Launch Services; `-n` starts a new copy while this one is still up.
        return spawn(Command::new("open").arg("-n").arg(app).arg("--args").arg(&after).args(args));
    }
    spawn(Command::new(exe).arg(after).args(args))
}

/// Wait for process `pid` to exit, however long it takes: going ahead early would run
/// two copies at once (or hand off to one that's closing).
#[cfg(windows)]
fn wait_for_exit(pid: u32) {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetProcessTimes, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: out-params of the right types, and a handle opened, waited on and closed
    // here. One that can't be opened belongs to a process that has already exited.
    unsafe {
        let started = |h: HANDLE| {
            let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
            let _ = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user);
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
        };
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            // One started after this process has the id only because ours has exited.
            if started(h) <= started(GetCurrentProcess()) {
                let _ = WaitForSingleObject(h, INFINITE);
            }
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(unix)]
fn wait_for_exit(pid: u32) {
    // Started straight from it (always, but for `open` on macOS), this process is its
    // child until it exits: as a zombie it would still answer `kill`. Through `open`,
    // it's gone once `kill` can't find it.
    let child = cfg!(not(target_os = "macos")) || std::os::unix::process::parent_id() == pid;
    // SAFETY: signal 0 only checks that the process exists.
    let alive = || if child { std::os::unix::process::parent_id() == pid } else { unsafe { libc::kill(pid as libc::pid_t, 0) == 0 } };
    while alive() {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Start a program that outlives this process; false if it couldn't be.
fn spawn(cmd: &mut Command) -> bool {
    cmd.stdin(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group, so it isn't taken down with this one.
        cmd.process_group(0);
    }
    cmd.spawn().inspect_err(|e| log::warn!("update: couldn't start {}: {e}", cmd.get_program().display())).is_ok()
}

/// GitHub's API turned a request down for its rate limit.
#[derive(Debug)]
pub(crate) struct RateLimited;

impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("GitHub's rate limit")
    }
}

impl std::error::Error for RateLimited {}

/// A GitHub token for a higher API rate limit. Not `GITHUB_TOKEN`: plenty of people have
/// one of those set for other tools, with more access than this needs.
const TOKEN_VAR: &str = "YTM_GITHUB_TOKEN";

/// GET `url`, with the token in `YTM_GITHUB_TOKEN` if it's for GitHub's API (never for a
/// download or another feed). A refusal for the rate limit is a [`RateLimited`] error.
pub(crate) async fn github_api(http: &reqwest::Client, url: &str) -> anyhow::Result<reqwest::Response> {
    let token = std::env::var(TOKEN_VAR).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty() && url.starts_with("https://api.github.com/"));
    let mut req = http.get(url).timeout(Duration::from_secs(60));
    if let Some(t) = &token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await?;
    let status = resp.status();
    if rate_limited(status, resp.headers()) {
        return Err(RateLimited.into());
    }
    if status == reqwest::StatusCode::UNAUTHORIZED && token.is_some() {
        anyhow::bail!("GitHub didn't accept the token in {TOKEN_VAR}");
    }
    // A secondary limit can come without its headers: the body says so.
    if status == reqwest::StatusCode::FORBIDDEN {
        if resp.text().await.unwrap_or_default().contains("rate limit") {
            return Err(RateLimited.into());
        }
        anyhow::bail!("{status} from {url}");
    }
    Ok(resp.error_for_status()?)
}

/// Whether this is a refusal for GitHub's rate limit: `retry-after` for a secondary limit,
/// `x-ratelimit-remaining` at 0, or a 429.
fn rate_limited(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap) -> bool {
    let is = |name: &str, want: fn(&str) -> bool| headers.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v| want(v.trim()));
    status == reqwest::StatusCode::TOO_MANY_REQUESTS || (status == reqwest::StatusCode::FORBIDDEN && (is("retry-after", |_| true) || is("x-ratelimit-remaining", |v| v == "0")))
}

/// A release asset's SHA-256 as GitHub's API gives it (`"digest": "sha256:<hex>"`), in
/// lowercase hex.
pub(crate) fn asset_sha256(asset: &serde_json::Value) -> Option<String> {
    asset["digest"].as_str()?.strip_prefix("sha256:").map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;
    use reqwest::header::HeaderMap;
    use serde_json::json;

    #[test]
    fn a_rate_limit_is_told_by_its_headers() {
        let refused = |status, pairs: &[(&'static str, &str)]| rate_limited(status, &pairs.iter().map(|(k, v)| (reqwest::header::HeaderName::from_static(k), v.parse().unwrap())).collect::<HeaderMap>());
        assert!(refused(StatusCode::FORBIDDEN, &[("x-ratelimit-remaining", "0")]) && refused(StatusCode::FORBIDDEN, &[("retry-after", "120")]));
        assert!(refused(StatusCode::TOO_MANY_REQUESTS, &[]));
        // Another 403, or requests left: not by the headers (the body may still say so).
        assert!(!refused(StatusCode::FORBIDDEN, &[]) && !refused(StatusCode::FORBIDDEN, &[("x-ratelimit-remaining", "12")]));
        assert!(!refused(StatusCode::NOT_FOUND, &[("x-ratelimit-remaining", "0")]));
    }

    #[test]
    fn a_download_is_checked_against_the_assets_hash() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(asset_sha256(&json!({ "digest": format!("sha256:{}", abc.to_uppercase()) })).as_deref(), Some(abc));
        // Releases from before GitHub hashed assets, and another kind of hash.
        assert_eq!(asset_sha256(&json!({ "digest": null })), None);
        assert_eq!(asset_sha256(&json!({ "digest": "sha512:00" })), None);
    }

    #[test]
    fn a_flatpak_is_known_by_its_info_file() {
        let dir = std::env::temp_dir().join(format!("ytm-flatpak-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let info = dir.join(".flatpak-info");
        assert!(!in_flatpak(&info, false));
        assert!(in_flatpak(&info, true));
        std::fs::write(&info, "[Application]
name=io.github.grapedjuice.ytm-rs
").unwrap();
        assert!(in_flatpak(&info, false));
        // A folder by that name isn't the file.
        std::fs::remove_file(&info).unwrap();
        std::fs::create_dir(&info).unwrap();
        assert!(!in_flatpak(&info, false));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
