//! Stream URLs from yt-dlp. YouTube signs its audio URLs with challenges only a JavaScript
//! runtime can solve, which yt-dlp does (with deno). A URL is good for about six hours.

use std::{
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use tokio::{io::AsyncReadExt, process::Command};

use crate::{YtMusic, auth};

/// yt-dlp takes about two seconds; one that takes this long has hung.
const TIMEOUT: Duration = Duration::from_secs(40);
/// URLs count as stale this long before YouTube's expiry…
const MARGIN: Duration = Duration::from_secs(30 * 60);
/// …or, where the URL doesn't say, this long after they were made.
const LIFETIME: Duration = Duration::from_secs(5 * 60 * 60);

/// YouTube asks the connection to prove it isn't a bot. It does so for signed-out requests
/// from addresses it finds suspicious, datacenters always and homes now and then, and it
/// passes by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotCheck;

impl std::fmt::Display for BotCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "YouTube asks this connection to prove it isn't a bot, so songs can't play for now. It usually \
             passes within a few hours; another network helps sooner.",
        )
    }
}

impl std::error::Error for BotCheck {}

/// The page yt-dlp resolves for a song.
pub(crate) fn watch_url(video: &str) -> String {
    format!("https://music.youtube.com/watch?v={video}")
}

/// A stream URL and until when to use it.
#[derive(Clone)]
pub(crate) struct Stream {
    pub url: String,
    pub until: Instant,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream").field("url", &"<redacted>").field("until", &self.until).finish()
    }
}

impl Stream {
    pub fn fresh(&self) -> bool {
        Instant::now() < self.until
    }
}

/// Resolves the best audio stream available to a signed-out request. This does not
/// establish Premium entitlement or expose browser credentials to the child process.
pub(crate) async fn resolve(video: &str, cache_dir: Option<PathBuf>) -> Result<Stream> {
    resolve_with_session(video, cache_dir, None).await
}

/// Resolves with the listener's YouTube-only session snapshot when signed in.
/// yt-dlp selects the best stream YouTube exposes to that session; no Premium
/// format or lossless quality is assumed from the presence of cookies.
pub(crate) async fn resolve_for_client(video: &str, cache_dir: Option<PathBuf>, client: &YtMusic) -> Result<Stream> {
    let cookies = auth::playback_export(client)?;
    resolve_with_session(video, cache_dir, cookies).await
}

async fn resolve_with_session(
    video: &str,
    cache_dir: Option<PathBuf>,
    cookies: Option<auth::PrivateCookieExport>,
) -> Result<Stream> {
    if video.is_empty() || video.len() > 128 || !video.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        bail!("Invalid YouTube video identity");
    }
    let mut command = Command::new(lastwave_audio::program_path("yt-dlp"));
    command.args(["--no-config", "--no-playlist", "--no-warnings", "--quiet", "-f", "bestaudio/best", "-g"]);
    let qjs = lastwave_audio::program_path("qjs");
    if qjs.is_file() {
        command.args(["--js-runtimes", &format!("quickjs:{}", qjs.display())]);
    }
    if let Some(dir) = cache_dir {
        command.arg("--cache-dir").arg(dir);
    }
    if let Some(cookies) = &cookies {
        command.arg("--cookies").arg(cookies.path());
    }
    command.arg(watch_url(video)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            bail!("yt-dlp is not installed; YouTube Music streams come from it")
        }
        Err(err) => return Err(err).context("Can't run yt-dlp"),
    };
    let mut stdout_pipe = child.stdout.take().context("No stdout pipe for yt-dlp")?;
    let mut stderr_pipe = child.stderr.take().context("No stderr pipe for yt-dlp")?;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let result = tokio::time::timeout(TIMEOUT, async {
        tokio::try_join!(child.wait(), stdout_pipe.read_to_end(&mut stdout), stderr_pipe.read_to_end(&mut stderr))
    })
    .await;
    let status = match result {
        Ok(Ok((status, _, _))) => status,
        Ok(Err(err)) => {
            let _ = child.kill().await;
            return Err(err).context("Can't read yt-dlp response");
        }
        Err(_) => {
            // Reap the child before dropping its private cookie file, particularly
            // on Windows where an open child file handle would prevent deletion.
            child.kill().await.context("Couldn't stop timed-out yt-dlp")?;
            bail!("yt-dlp took too long");
        }
    };
    let stdout = String::from_utf8_lossy(&stdout);
    let url = stdout.lines().find(|line| valid_stream_url(line));
    match url {
        Some(url) if status.success() => Ok(Stream { url: url.to_owned(), until: valid_until(url) }),
        _ => {
            let stderr = String::from_utf8_lossy(&stderr);
            if is_bot_check(&stderr) {
                return Err(BotCheck.into());
            }
            // Downloader diagnostics can contain signed media URLs, cookies, or
            // private filesystem paths. Only fixed, actionable categories may escape.
            bail!("{}", resolution_failure(&stderr))
        }
    }
}

fn valid_stream_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && !value.chars().any(char::is_control)
    })
}

fn resolution_failure(stderr: &str) -> &'static str {
    let message = stderr.to_lowercase();
    if message.contains("private video")
        || message.contains("video unavailable")
        || message.contains("video has been removed")
    {
        "This video is unavailable to the current playback session"
    } else if message.contains("requested format is not available") {
        "YouTube did not provide a playable audio format"
    } else if message.contains("timed out")
        || message.contains("unable to download")
        || message.contains("unable to connect")
    {
        "yt-dlp could not reach YouTube; check the network and try again"
    } else {
        "yt-dlp could not resolve this audio; run lastwave doctor and check video availability"
    }
}

/// Whether yt-dlp failed on YouTube's "Sign in to confirm you're not a bot".
fn is_bot_check(stderr: &str) -> bool {
    stderr.contains("confirm you’re not a bot") || stderr.contains("confirm you're not a bot")
}

/// When to stop using a URL, from its `expire` parameter.
fn valid_until(url: &str) -> Instant {
    let expires = url::Url::parse(url)
        .ok()
        .and_then(|url| url.query_pairs().find(|(key, _)| key == "expire").and_then(|(_, v)| v.parse::<u64>().ok()));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let lifetime = match expires {
        Some(expires) => Duration::from_secs(expires.saturating_sub(now)).saturating_sub(MARGIN).min(LIFETIME * 2),
        None => LIFETIME,
    };
    Instant::now() + lifetime
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bot_check_is_told_apart() {
        let stderr = "ERROR: [youtube] plnfIj7dkJE: Sign in to confirm you’re not a bot. Use --cookies-from-browser";
        assert!(is_bot_check(stderr));
        assert!(!is_bot_check("ERROR: [youtube] plnfIj7dkJE: Video unavailable"));
    }

    #[test]
    fn rejects_unsafe_stream_locations_and_redacts_debug_output() {
        assert!(valid_stream_url("https://rr3.googlevideo.com/videoplayback?sig=private"));
        for value in [
            "http://example.com/audio",
            "https://user:secret@example.com/audio",
            "https://example.com/audio\n",
            "httpsomething://example.com/audio",
            "file:///private/audio",
        ] {
            assert!(!valid_stream_url(value), "{value:?}");
        }
        let stream = Stream { url: "https://example.com/audio?sig=private".into(), until: Instant::now() };
        assert!(!format!("{stream:?}").contains("private"));
    }

    #[test]
    fn resolution_errors_never_echo_downloader_secrets() {
        for diagnostic in [
            "ERROR: unable to download https://example.com/audio?sig=private-token",
            "ERROR: private video; cookie=private-token",
            "ERROR: unknown failure at C:/Users/private-token/cookies.txt",
        ] {
            assert!(!resolution_failure(diagnostic).contains("private-token"));
        }
        assert!(resolution_failure("Video unavailable").contains("unavailable"));
        assert!(resolution_failure("Requested format is not available").contains("format"));
    }

    #[test]
    fn urls_are_good_until_shortly_before_they_expire() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let url = format!("https://rr3.googlevideo.com/videoplayback?expire={}&itag=251", now + 6 * 3600);
        let left = valid_until(&url) - Instant::now();
        assert!(
            left > Duration::from_secs(5 * 3600 + 1700) && left <= Duration::from_secs(5 * 3600 + 1800),
            "{left:?}"
        );
        let expired = format!("https://rr3.googlevideo.com/videoplayback?expire={}", now - 10);
        assert!(valid_until(&expired) <= Instant::now() + Duration::from_secs(1));
        assert!(valid_until("https://example.com/a.webm") > Instant::now() + Duration::from_secs(4 * 3600));
    }

    /// With yt-dlp as people install it. Only from a home connection: YouTube asks yt-dlp to sign
    /// in from datacenters, GitHub's included.
    #[tokio::test]
    #[ignore = "online"]
    async fn yt_dlp_finds_a_stream() {
        let stream = resolve("d7woYjGWs6k", None).await.unwrap();
        assert!(stream.url.starts_with("https://") && stream.fresh(), "{stream:?}");
    }
}
