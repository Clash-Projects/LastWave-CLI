//! Stream URL resolution: native InnerTube (`VISIONOS` / `ANDROID_VR` / `WEB_REMIX` +
//! in-process QuickJS `.qbc` cipher, ported from Firebird) with `yt-dlp` + `quickjs-ng`
//! (`qjs`) as an optional fallback. Deno is not used.

use std::{
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::{io::AsyncReadExt, process::Command};

use super::cipher::{PlayerCipher, decipher_url_with_bytecode};
use crate::{YtMusic, auth, innertube};

/// Native InnerTube `/player` requests take ~200–350 ms; bound each client attempt.
const NATIVE_TIMEOUT: Duration = Duration::from_secs(8);
/// yt-dlp fallback timeout.
const YTDLP_TIMEOUT: Duration = Duration::from_secs(40);
/// URLs count as stale this long before YouTube's expiry…
const MARGIN: Duration = Duration::from_secs(30 * 60);
/// …or, where the URL doesn't say, this long after they were made.
const LIFETIME: Duration = Duration::from_secs(5 * 60 * 60);

const YOUTUBE_API: &str = "https://www.youtube.com/youtubei/v1";
const MUSIC_API: &str = "https://music.youtube.com/youtubei/v1";
const YOUTUBE_ORIGIN: &str = "https://www.youtube.com";
const WEB_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";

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

/// The page yt-dlp resolves for a song when the native path falls back to it.
pub(crate) fn watch_url(video: &str) -> String {
    format!("https://music.youtube.com/watch?v={video}")
}

/// A stream URL, until when to use it, and any HTTP headers mpv should present.
#[derive(Clone)]
pub(crate) struct Stream {
    pub url: String,
    pub until: Instant,
    pub user_agent: Option<String>,
    pub headers: Vec<(String, String)>,
    pub source: &'static str,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("url", &"<redacted>")
            .field("until", &self.until)
            .field("source", &self.source)
            .finish()
    }
}

impl Stream {
    pub fn fresh(&self) -> bool {
        Instant::now() < self.until
    }
}

struct ClientProfile {
    name: &'static str,
    id: &'static str,
    version: &'static str,
    api_base: &'static str,
    api_key: Option<&'static str>,
    origin: &'static str,
    user_agent: &'static str,
    os_name: Option<&'static str>,
    os_version: Option<&'static str>,
    device_make: Option<&'static str>,
    device_model: Option<&'static str>,
    android_sdk_version: Option<u32>,
    requires_cipher: bool,
}

const NATIVE_CLIENTS: &[ClientProfile] = &[
    ClientProfile {
        name: "VISIONOS",
        id: "101",
        version: "1.02",
        api_base: YOUTUBE_API,
        api_key: None,
        origin: YOUTUBE_ORIGIN,
        user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        os_name: Some("visionOS"),
        os_version: Some("26.5.23O471"),
        device_make: Some("Apple"),
        device_model: Some("RealityDevice17,1"),
        android_sdk_version: None,
        requires_cipher: false,
    },
    ClientProfile {
        name: "ANDROID_VR",
        id: "28",
        version: "1.73.21",
        api_base: YOUTUBE_API,
        api_key: None,
        origin: YOUTUBE_ORIGIN,
        user_agent: "com.google.android.apps.youtube.vr.pico/1.73.21 (Linux; U; Android 10; A8110 Build/QKQ1) gzip",
        os_name: Some("Android"),
        os_version: Some("10"),
        device_make: Some("Pico"),
        device_model: Some("A8110"),
        android_sdk_version: Some(29),
        requires_cipher: false,
    },
    ClientProfile {
        name: "WEB_REMIX",
        id: "67",
        version: "",
        api_base: MUSIC_API,
        api_key: None,
        origin: innertube::ORIGIN,
        user_agent: WEB_USER_AGENT,
        os_name: None,
        os_version: None,
        device_make: None,
        device_model: None,
        android_sdk_version: None,
        requires_cipher: true,
    },
];

/// Resolves the best audio stream for a signed-out request (used by `lastwave doctor` and
/// unit/online tests).
pub(crate) async fn resolve(video: &str, cache_dir: Option<PathBuf>) -> Result<Stream> {
    let paths = lastwave_core::paths::Paths::resolve()?;
    let client = YtMusic::new(&paths)?;
    let cipher_dir =
        cache_dir.as_deref().map_or_else(|| paths.cache.join("ytmusic").join("cipher"), |d| d.join("cipher"));
    let cipher = PlayerCipher::new(cipher_dir);
    resolve_for_client(video, cache_dir, &client, Some(&cipher)).await
}

/// Resolves the best audio stream: native InnerTube (`VISIONOS` → `ANDROID_VR` → `WEB_REMIX`
/// with QuickJS `.qbc` bytecode cipher) first, then `yt-dlp` (`--js-runtimes quickjs,node`)
/// as a fallback when native clients are refused or unavailable.
pub(crate) async fn resolve_for_client(
    video: &str,
    cache_dir: Option<PathBuf>,
    client: &YtMusic,
    cipher: Option<&PlayerCipher>,
) -> Result<Stream> {
    validate_video_id(video)?;
    match resolve_native(video, client, cipher).await {
        Ok(stream) => Ok(stream),
        Err(native_err) => {
            tracing::debug!("native stream resolution for {video} fell back to yt-dlp: {native_err:#}");
            let cookies = auth::playback_export(client)?;
            match resolve_ytdlp(video, cache_dir, cookies).await {
                Ok(stream) => Ok(stream),
                Err(ytdlp_err) => {
                    if native_err.downcast_ref::<BotCheck>().is_some() {
                        return Err(native_err);
                    }
                    Err(ytdlp_err).with_context(|| format!("Native resolution failed ({native_err})"))
                }
            }
        }
    }
}

fn validate_video_id(video: &str) -> Result<()> {
    if video.is_empty() || video.len() > 128 || !video.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        bail!("Invalid YouTube video identity");
    }
    Ok(())
}

async fn resolve_native(video: &str, client: &YtMusic, cipher: Option<&PlayerCipher>) -> Result<Stream> {
    let _ = client.api().ensure_visitor_data().await;
    let mut last_err = anyhow::anyhow!("No InnerTube client succeeded");
    let mut bot_blocked = false;
    for profile in NATIVE_CLIENTS {
        // Unauthenticated WEB_REMIX progressive URLs are cut off at 1 MiB without a PO token;
        // only use WEB_REMIX + QuickJS .qbc when signed in.
        if profile.requires_cipher && !client.signed_in() {
            continue;
        }
        match resolve_with_profile(profile, video, client, cipher).await {
            Ok(stream) => return Ok(stream),
            Err(err) => {
                bot_blocked |= err.downcast_ref::<BotCheck>().is_some();
                tracing::debug!("client {} couldn't resolve {video}: {err:#}", profile.name);
                last_err = err;
            }
        }
    }
    if bot_blocked {
        return Err(BotCheck.into());
    }
    Err(last_err)
}

async fn resolve_with_profile(
    profile: &ClientProfile,
    video: &str,
    client: &YtMusic,
    cipher: Option<&PlayerCipher>,
) -> Result<Stream> {
    let api = client.api();
    let http = api.http_client();
    let version = if profile.version.is_empty() { api.web_version_str() } else { profile.version };
    let player = if profile.requires_cipher
        && let Some(cipher) = cipher
    {
        cipher.player(http).await.ok()
    } else {
        None
    };

    let mut client_ctx = json!({
        "clientName": profile.name,
        "clientVersion": version,
        "userAgent": profile.user_agent,
        "hl": "en",
    });
    if let Some(gl) = api.gl() {
        client_ctx["gl"] = gl.into();
    }
    if let Some(v) = api.visitor_data() {
        client_ctx["visitorData"] = v.into();
    }
    if let Some(os_name) = profile.os_name {
        client_ctx["osName"] = os_name.into();
    }
    if let Some(os_ver) = profile.os_version {
        client_ctx["osVersion"] = os_ver.into();
    }
    if let Some(make) = profile.device_make {
        client_ctx["deviceMake"] = make.into();
    }
    if let Some(model) = profile.device_model {
        client_ctx["deviceModel"] = model.into();
    }
    if let Some(sdk) = profile.android_sdk_version {
        client_ctx["androidSdkVersion"] = sdk.into();
    }

    let mut user_ctx = json!({});
    let signed_in = if profile.name == "WEB_REMIX" { api.signed_in_headers(profile.origin) } else { None };
    if let Some(page_id) = signed_in.as_ref().and_then(|auth| auth.page_id.as_deref()) {
        user_ctx["onBehalfOfUser"] = page_id.into();
    }

    let mut body = json!({
        "context": { "client": client_ctx, "user": user_ctx },
        "videoId": video,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    if let Some(sts) = player.as_ref().map(|p| p.sts) {
        body["playbackContext"] = json!({ "contentPlaybackContext": { "signatureTimestamp": sts } });
    }

    let endpoint = match profile.api_key {
        Some(key) => format!("{}/player?key={key}&prettyPrint=false", profile.api_base),
        None => format!("{}/player?prettyPrint=false", profile.api_base),
    };
    let referer = format!("{}/", profile.origin);
    let mut req = http
        .post(endpoint)
        .timeout(NATIVE_TIMEOUT)
        .header("User-Agent", profile.user_agent)
        .header("Origin", profile.origin)
        .header("Referer", &referer)
        .header("X-YouTube-Client-Name", profile.id)
        .header("X-YouTube-Client-Version", version)
        .json(&body);
    if let Some(v) = api.visitor_data() {
        req = req.header("X-Goog-Visitor-Id", v);
    }
    if let Some(auth) = signed_in {
        for (k, v) in auth.headers {
            req = req.header(k, v);
        }
    } else {
        req = req.header("Cookie", "SOCS=CAI");
    }

    let response = req.send().await.map_err(reqwest::Error::without_url)?;
    let status = response.status();
    if !status.is_success() {
        bail!("InnerTube {} returned HTTP {}", profile.name, status.as_u16());
    }
    let json: Value = response.json().await.map_err(reqwest::Error::without_url)?;
    let url = pick_player_stream(&json, player.as_ref().map(|p| p.bytecode.as_slice()))?;
    let mut stream_headers = vec![("Origin".to_owned(), profile.origin.to_owned()), ("Referer".to_owned(), referer)];
    if let Some(v) = api.visitor_data() {
        stream_headers.push(("X-Goog-Visitor-Id".to_owned(), v));
    }
    let source = if profile.requires_cipher { "WEB_REMIX (rquickjs)" } else { profile.name };
    Ok(Stream {
        until: valid_until(&url),
        url,
        user_agent: Some(profile.user_agent.to_owned()),
        headers: stream_headers,
        source,
    })
}

/// Extracts the best playable audio URL (or HLS manifest fallback) from an InnerTube `/player`
/// JSON response, deciphering `signatureCipher` / `n` via `bytecode` when present.
fn pick_player_stream(response: &Value, bytecode: Option<&[u8]>) -> Result<String> {
    let status = response.pointer("/playabilityStatus/status").and_then(Value::as_str).unwrap_or_default();
    if status != "OK" {
        let reason = response.pointer("/playabilityStatus/reason").and_then(Value::as_str).unwrap_or(status);
        if is_bot_check(reason) {
            return Err(BotCheck.into());
        }
        bail!("InnerTube playability {status}: {reason}");
    }

    let streaming = &response["streamingData"];
    let formats = streaming["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(streaming["formats"].as_array().into_iter().flatten());

    let mut candidates: Vec<(u8, u64, &Value)> = Vec::new();
    for f in formats {
        let mime = f["mimeType"].as_str().unwrap_or_default();
        if !mime.starts_with("audio/") {
            continue;
        }
        let itag = f["itag"].as_u64().unwrap_or(0);
        let tier = match itag {
            774 => 4, // 256 kbps Opus (Premium)
            251 => 3, // ~130–160 kbps Opus
            140 => 2, // 128 kbps AAC-LC
            139 => 1, // 48 kbps HE-AAC
            _ => 0,
        };
        let bitrate = f["averageBitrate"].as_u64().or_else(|| f["bitrate"].as_u64()).unwrap_or(0);
        candidates.push((tier, bitrate, f));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    for (_, _, format) in candidates {
        let resolved = if let Some(url) = format["url"].as_str() {
            match bytecode {
                Some(bc) => decipher_url_with_bytecode(url, bc).ok(),
                None => Some(url.to_owned()),
            }
        } else if let Some(cipher) = format["signatureCipher"].as_str().or_else(|| format["cipher"].as_str()) {
            bytecode.and_then(|bc| decipher_url_with_bytecode(cipher, bc).ok())
        } else {
            None
        };
        if let Some(url) = resolved.filter(|u| valid_stream_url(u)) {
            return Ok(url);
        }
    }

    if let Some(hls) = streaming["hlsManifestUrl"].as_str().filter(|u| valid_stream_url(u)) {
        return Ok(hls.to_owned());
    }
    bail!("No playable audio stream in InnerTube response")
}

fn ytdlp_base_args() -> &'static [&'static str] {
    &[
        "--no-config",
        "--no-playlist",
        "--no-warnings",
        "--quiet",
        "--js-runtimes",
        "quickjs,node",
        "-f",
        "bestaudio/best",
        "-g",
    ]
}

async fn resolve_ytdlp(
    video: &str,
    cache_dir: Option<PathBuf>,
    cookies: Option<auth::PrivateCookieExport>,
) -> Result<Stream> {
    let mut command = Command::new(lastwave_audio::program_path("yt-dlp"));
    command.args(ytdlp_base_args());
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
            bail!("yt-dlp is not installed for fallback stream resolution")
        }
        Err(err) => return Err(err).context("Can't run yt-dlp"),
    };
    let mut stdout_pipe = child.stdout.take().context("No stdout pipe for yt-dlp")?;
    let mut stderr_pipe = child.stderr.take().context("No stderr pipe for yt-dlp")?;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let result = tokio::time::timeout(YTDLP_TIMEOUT, async {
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
        Some(url) if status.success() => Ok(Stream {
            url: url.to_owned(),
            until: valid_until(url),
            user_agent: None,
            headers: Vec::new(),
            source: "yt-dlp (quickjs)",
        }),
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

/// Whether YouTube failed on "Sign in to confirm you're not a bot".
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
        let stream = Stream {
            url: "https://example.com/audio?sig=private".into(),
            until: Instant::now(),
            user_agent: None,
            headers: Vec::new(),
            source: "VISIONOS",
        };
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

    #[test]
    fn ytdlp_fallback_uses_quickjs_and_never_deno() {
        let args = ytdlp_base_args();
        assert!(args.windows(2).any(|w| w == ["--js-runtimes", "quickjs,node"]), "{args:?}");
        assert!(!args.iter().any(|a| a.contains("deno")), "{args:?}");
    }

    #[test]
    fn picks_best_audio_stream_from_visionos_and_hls_fallback() {
        let visionos = json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128000, "url": "https://rr1.googlevideo.com/videoplayback?itag=140" },
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160000, "url": "https://rr1.googlevideo.com/videoplayback?itag=251" }
                ]
            }
        });
        assert_eq!(pick_player_stream(&visionos, None).unwrap(), "https://rr1.googlevideo.com/videoplayback?itag=251");

        let hls_only = json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": {
                "hlsManifestUrl": "https://manifest.googlevideo.com/api/manifest/hls_variant/id/abc.m3u8"
            }
        });
        assert_eq!(
            pick_player_stream(&hls_only, None).unwrap(),
            "https://manifest.googlevideo.com/api/manifest/hls_variant/id/abc.m3u8"
        );

        let bot = json!({
            "playabilityStatus": {
                "status": "LOGIN_REQUIRED",
                "reason": "Sign in to confirm you’re not a bot"
            }
        });
        let err = pick_player_stream(&bot, None).unwrap_err();
        assert!(err.downcast_ref::<BotCheck>().is_some(), "{err:#}");

        let base_js = "var _yt_player={};(function(g){\
            function Ii(a,b,s){return s.split('').reverse().join('');}\
            g.as=function(url){this._n='solved_'+url.split('n=')[1];};\
            g.as.prototype.get=function(k){return k==='n'?this._n:null;};\
        })(_yt_player);";
        let recipe = super::super::cipher::PlayerRecipe {
            sts: Some(20732),
            sig_call: "Ii(1,2,INPUT)".into(),
            n_ctor: "as".into(),
        };
        let bytecode =
            super::super::cipher::compile_bytecode(&super::super::cipher::instrument_player_script(base_js, &recipe))
                .unwrap();
        let web_remix = json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": {
                "adaptiveFormats": [
                    {
                        "itag": 774,
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 256000,
                        "signatureCipher": "s=cba&sp=sig&url=https%3A%2F%2Frr2.googlevideo.com%2Fvideoplayback%3Fitag%3D774%26n%3Draw"
                    }
                ]
            }
        });
        let resolved = pick_player_stream(&web_remix, Some(&bytecode)).unwrap();
        assert!(resolved.contains("sig=abc") && resolved.contains("n=solved_raw"), "{resolved}");
    }

    /// Native InnerTube stream resolution without yt-dlp or Deno. Only from a home connection:
    /// YouTube asks datacenters to sign in.
    #[tokio::test]
    #[ignore = "online"]
    async fn yt_dlp_finds_a_stream() {
        let stream = resolve("d7woYjGWs6k", None).await.unwrap();
        assert!(stream.url.starts_with("https://") && stream.fresh(), "{stream:?}");
        eprintln!("resolve() chose source={}", stream.source);
        assert_eq!(stream.source, "VISIONOS", "expected native VISIONOS, got {:?}", stream.source);

        // Verify the resolved URL + headers actually deliver audio bytes over HTTP (both head and >1 MiB offset).
        let http = reqwest::Client::new();
        for range in ["bytes=0-1023", "bytes=1100000-1101023"] {
            let mut req = http.get(&stream.url).header("Range", range);
            if let Some(ua) = &stream.user_agent {
                req = req.header("User-Agent", ua);
            }
            for (k, v) in &stream.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = req.send().await.unwrap();
            eprintln!("  CDN {range} -> HTTP {}", resp.status());
            assert!(resp.status().is_success(), "stream CDN returned {} on {range}", resp.status());
            let bytes = resp.bytes().await.unwrap();
            assert!(!bytes.is_empty(), "stream CDN returned 0 bytes on {range}");
        }
    }
}
