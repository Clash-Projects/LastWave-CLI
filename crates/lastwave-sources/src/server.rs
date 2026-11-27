use std::{collections::BTreeMap, time::Duration};

use anyhow::{Result, anyhow, bail};
use md5::{Digest, Md5};
use reqwest::{Client, RequestBuilder, redirect::Policy};
use serde_json::Value;
use url::Url;

use crate::{
    CatalogPage, CatalogTrack, PlaybackLocation, ResolvedTrack, SourceConfig, SourceFormat, TrackId, catalog_text,
};

const MAX_RESPONSE: usize = 8 * 1024 * 1024;

enum Credentials {
    Subsonic { username: String, password: String },
    Jellyfin { user_id: String, token: String },
}

pub(crate) struct Server {
    id: String,
    base: Url,
    client: Client,
    credentials: Credentials,
}

impl Server {
    pub fn new(config: &SourceConfig) -> Result<Self> {
        let (id, endpoint, credentials) = match config {
            SourceConfig::Subsonic { id, url, username, password_env, .. } => {
                if username.trim().is_empty() {
                    bail!("Subsonic username is empty");
                }
                (id, url, Credentials::Subsonic { username: username.clone(), password: secret(password_env)? })
            }
            SourceConfig::Jellyfin { id, url, user_id, token_env, .. } => {
                if user_id.trim().is_empty() {
                    bail!("Jellyfin user ID is empty");
                }
                let token = secret(token_env)?;
                if token.chars().any(char::is_control) {
                    bail!("Jellyfin token contains invalid control characters");
                }
                (id, url, Credentials::Jellyfin { user_id: user_id.clone(), token })
            }
            SourceConfig::Local { .. } => bail!("Local source is not a network server"),
        };
        let base = validate_base(endpoint)?;
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .redirect(Policy::none())
            .user_agent("LastWave-CLI/0.1")
            .build()?;
        Ok(Self { id: id.clone(), base, client, credentials })
    }

    fn endpoint(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        {
            let mut path = url.path_segments_mut().map_err(|_| anyhow!("Invalid source base URL"))?;
            path.pop_if_empty();
            for segment in segments {
                path.push(segment);
            }
        }
        Ok(url)
    }

    fn subsonic_url(&self, operation: &str) -> Result<Url> {
        let Credentials::Subsonic { username, password } = &self.credentials else {
            bail!("Source protocol mismatch");
        };
        let salt = format!("{:032x}", rand::random::<u128>());
        let mut hash = Md5::new();
        hash.update(password.as_bytes());
        hash.update(salt.as_bytes());
        let token = format!("{:x}", hash.finalize());
        let mut url = self.endpoint(&["rest", operation])?;
        url.query_pairs_mut().extend_pairs([
            ("u", username.as_str()),
            ("t", &token),
            ("s", &salt),
            ("v", "1.16.1"),
            ("c", "lastwave"),
            ("f", "json"),
        ]);
        Ok(url)
    }

    async fn json(&self, request: RequestBuilder) -> Result<Value> {
        // reqwest errors can embed URL query credentials, so expose only redacted context.
        let mut response = request
            .send()
            .await
            .map_err(|_| anyhow!("Source request failed; check connection and server configuration"))?;
        if !response.status().is_success() {
            bail!("Source returned HTTP {}", response.status().as_u16());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| anyhow!("Source response body could not be read"))? {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                bail!("Source response exceeds 8 MiB; use a smaller page");
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| anyhow!("Source returned invalid JSON"))
    }

    pub async fn search(&self, query: &str, offset: u32, limit: u32) -> Result<CatalogPage> {
        match &self.credentials {
            Credentials::Subsonic { .. } => {
                let mut url = self.subsonic_url("search3.view")?;
                url.query_pairs_mut().extend_pairs([
                    ("query", query),
                    ("songOffset", &offset.to_string()),
                    ("songCount", &limit.to_string()),
                    ("artistCount", "0"),
                    ("albumCount", "0"),
                ]);
                let json = self.json(self.client.get(url)).await?;
                let response = subsonic_response(&json)?;
                let songs = response.pointer("/searchResult3/song").and_then(Value::as_array);
                let tracks: Vec<_> = songs.into_iter().flatten().filter_map(|song| self.subsonic_track(song)).collect();
                // The server paginates raw items, including entries whose metadata we cannot
                // display. Counting parsed tracks would hide later, healthy pages.
                let next_offset = next_page(offset, songs.map_or(0, Vec::len), limit, None);
                Ok(CatalogPage { tracks, next_offset })
            }
            Credentials::Jellyfin { user_id, token } => {
                let mut url = self.endpoint(&["Items"])?;
                url.query_pairs_mut().extend_pairs([
                    ("UserId", user_id.as_str()),
                    ("SearchTerm", query),
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Audio"),
                    ("Fields", "MediaSources"),
                    ("StartIndex", &offset.to_string()),
                    ("Limit", &limit.to_string()),
                ]);
                let json =
                    self.json(self.client.get(url).header("Authorization", jellyfin_authorization(token))).await?;
                let items = json
                    .get("Items")
                    .and_then(Value::as_array)
                    .ok_or_else(|| anyhow!("Jellyfin catalog did not contain Items"))?;
                let tracks: Vec<_> = items.iter().filter_map(|item| self.jellyfin_track(item)).collect();
                let next_offset =
                    next_page(offset, items.len(), limit, json.get("TotalRecordCount").and_then(Value::as_u64));
                Ok(CatalogPage { tracks, next_offset })
            }
        }
    }

    pub fn resolve(&self, track: &CatalogTrack) -> Result<ResolvedTrack> {
        if track.id.item.is_empty() || track.id.item.len() > 512 || track.id.item.chars().any(char::is_control) {
            bail!("Invalid server track identity");
        }
        let (url, headers) = match &self.credentials {
            Credentials::Subsonic { .. } => {
                let mut url = self.subsonic_url("stream.view")?;
                // The protocol's raw format requests the original file, never a transcode.
                url.query_pairs_mut().extend_pairs([("id", track.id.item.as_str()), ("format", "raw")]);
                (url, BTreeMap::new())
            }
            Credentials::Jellyfin { user_id, token } => {
                let mut url = self.endpoint(&["Audio", &track.id.item, "stream"])?;
                url.query_pairs_mut().extend_pairs([("static", "true"), ("UserId", user_id.as_str())]);
                (url, BTreeMap::from([("Authorization".into(), jellyfin_authorization(token))]))
            }
        };
        Ok(ResolvedTrack { location: PlaybackLocation::Url(url), headers, format: track.format.clone() })
    }

    pub async fn track(&self, item: &str) -> Result<CatalogTrack> {
        let track = match &self.credentials {
            Credentials::Subsonic { .. } => {
                let mut url = self.subsonic_url("getSong.view")?;
                url.query_pairs_mut().append_pair("id", item);
                let json = self.json(self.client.get(url)).await?;
                let response = subsonic_response(&json)?;
                response.get("song").and_then(|song| self.subsonic_track(song))
            }
            Credentials::Jellyfin { user_id, token } => {
                let mut url = self.endpoint(&["Items", item])?;
                url.query_pairs_mut().append_pair("UserId", user_id);
                let json =
                    self.json(self.client.get(url).header("Authorization", jellyfin_authorization(token))).await?;
                self.jellyfin_track(&json)
            }
        }
        .ok_or_else(|| anyhow!("Source track metadata is missing or invalid"))?;
        if track.id.item != item {
            bail!("Source returned a different track identity");
        }
        Ok(track)
    }

    fn subsonic_track(&self, song: &Value) -> Option<CatalogTrack> {
        Some(CatalogTrack {
            id: TrackId { provider: self.id.clone(), item: song.get("id")?.as_str()?.into() },
            title: catalog_text(song.get("title")?.as_str()?),
            artists: song.get("artist").and_then(Value::as_str).map(|s| vec![catalog_text(s)]).unwrap_or_default(),
            album: text(song, "album"),
            duration_ms: song.get("duration").and_then(Value::as_u64).and_then(|d| d.checked_mul(1000)),
            format: SourceFormat {
                codec: song.get("contentType").and_then(Value::as_str).map(str::to_owned),
                sample_rate: number(song, "samplingRate"),
                bit_depth: number(song, "bitDepth"),
                channels: number(song, "channelCount"),
                bitrate_kbps: number(song, "bitRate"),
            },
            local_path: None,
        })
    }

    fn jellyfin_track(&self, item: &Value) -> Option<CatalogTrack> {
        let audio = item.pointer("/MediaSources/0/MediaStreams").and_then(Value::as_array).and_then(|streams| {
            streams.iter().find(|stream| stream.get("Type").and_then(Value::as_str) == Some("Audio"))
        });
        Some(CatalogTrack {
            id: TrackId { provider: self.id.clone(), item: item.get("Id")?.as_str()?.into() },
            title: catalog_text(item.get("Name")?.as_str()?),
            artists: item
                .get("Artists")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(catalog_text).collect())
                .unwrap_or_default(),
            album: text(item, "Album"),
            duration_ms: item.get("RunTimeTicks").and_then(Value::as_u64).map(|d| d / 10_000),
            format: audio
                .map(|a| SourceFormat {
                    codec: a.get("Codec").and_then(Value::as_str).map(str::to_owned),
                    sample_rate: number(a, "SampleRate"),
                    bit_depth: number(a, "BitDepth"),
                    channels: number(a, "Channels"),
                    bitrate_kbps: number::<u32>(a, "BitRate").map(|n| n / 1000),
                })
                .unwrap_or_default(),
            local_path: None,
        })
    }
}

fn number<T: TryFrom<u64>>(value: &Value, key: &str) -> Option<T> {
    value.get(key)?.as_u64()?.try_into().ok()
}

fn next_page(offset: u32, received: usize, limit: u32, total: Option<u64>) -> Option<u32> {
    // Empty/overflowing pages cannot make forward progress, even when the server's
    // advertised total is stale. Never hand callers the same offset indefinitely.
    let received = u32::try_from(received).ok().filter(|n| *n > 0)?;
    let next = offset.checked_add(received)?;
    total.map_or(received == limit, |count| u64::from(next) < count).then_some(next)
}
fn text(value: &Value, key: &str) -> String {
    catalog_text(value.get(key).and_then(Value::as_str).unwrap_or_default())
}

// Jellyfin 12 disables legacy X-Emby headers. Its MediaBrowser parameter parser URL-decodes
// quoted values, so encode tokens to preserve reserved characters without header injection.
fn jellyfin_authorization(token: &str) -> String {
    let token: String = url::form_urlencoded::byte_serialize(token.as_bytes()).collect();
    format!(
        "MediaBrowser Client=\"LastWave CLI\", Device=\"Terminal\", DeviceId=\"lastwave-cli\", Version=\"0.1.0\", Token=\"{token}\""
    )
}

fn subsonic_response(json: &Value) -> Result<&Value> {
    let response = json.get("subsonic-response").ok_or_else(|| anyhow!("Subsonic response envelope is missing"))?;
    if response.get("status").and_then(Value::as_str) != Some("ok") {
        let code = response.pointer("/error/code").and_then(Value::as_u64).unwrap_or(0);
        bail!("Subsonic request rejected (code {code}); check account and API access");
    }
    Ok(response)
}

fn secret(env: &str) -> Result<String> {
    if env.is_empty() || !env.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        bail!("Credential environment-variable name is invalid");
    }
    std::env::var(env)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow!("Credential environment variable {env} is not set"))
}

fn validate_base(endpoint: &str) -> Result<Url> {
    let mut url = Url::parse(endpoint).map_err(|_| anyhow!("Invalid source URL"))?;
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        bail!("Source URL must not contain credentials, query parameters or a fragment");
    }
    let loopback = match url.host() {
        Some(url::Host::Domain(host)) => host == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        bail!("Use HTTPS for a source server; HTTP is allowed only on loopback");
    }
    if url.host_str().is_none() {
        bail!("Source URL needs a host");
    }
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
    };

    fn mock(body: &str, status: &str) -> (Url, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/music/", listener.local_addr().unwrap())).unwrap();
        let body = body.to_owned();
        let status = status.to_owned();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let read = socket.read(&mut chunk).unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let _ = sender.send(String::from_utf8(request).unwrap());
            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        (url, receiver)
    }

    fn test_server(base: Url, credentials: Credentials) -> Server {
        Server {
            id: "private-library".into(),
            base,
            credentials,
            client: Client::builder().timeout(Duration::from_secs(3)).redirect(Policy::none()).build().unwrap(),
        }
    }

    #[tokio::test]
    async fn subsonic_uses_salted_auth_pagination_and_original_streams() {
        let (base, requests) = mock(
            r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"song/one","title":"A Song","artist":"Artist","album":"Album","duration":123,"contentType":"audio/flac","samplingRate":96000,"bitDepth":24}]}}}"#,
            "200 OK",
        );
        let server = test_server(
            base,
            Credentials::Subsonic { username: "listener".into(), password: "private-password".into() },
        );
        let page = server.search("A Song", 5, 1).await.unwrap();
        assert_eq!(page.next_offset, Some(6));
        assert_eq!(page.tracks[0].duration_ms, Some(123000));
        assert_eq!(page.tracks[0].format.bit_depth, Some(24));
        let request = requests.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(!request.contains("private-password"));
        let path = request.lines().next().unwrap().split_whitespace().nth(1).unwrap();
        let requested = Url::parse(&format!("http://localhost{path}")).unwrap();
        assert_eq!(requested.path(), "/music/rest/search3.view");
        let params: BTreeMap<_, _> = requested.query_pairs().into_owned().collect();
        assert_eq!(params["songOffset"], "5");
        assert_eq!(params["songCount"], "1");
        let expected = format!("{:x}", Md5::digest(format!("private-password{}", params["s"]).as_bytes()));
        assert_eq!(params["t"], expected);
        let resolved = server.resolve(&page.tracks[0]).unwrap();
        let debug = format!("{resolved:?}");
        assert!(!debug.contains(&params["t"]));
        let PlaybackLocation::Url(stream) = resolved.location else {
            panic!("expected server URL");
        };
        let stream_params: BTreeMap<_, _> = stream.query_pairs().into_owned().collect();
        assert_eq!(stream.path(), "/music/rest/stream.view");
        assert_eq!(stream_params["id"], "song/one");
        assert_eq!(stream_params["format"], "raw");
    }

    #[tokio::test]
    async fn malformed_subsonic_metadata_does_not_hide_the_next_page() {
        let (base, _) = mock(
            r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"missing-title"},{"id":"good","title":"Good"}]}}}"#,
            "200 OK",
        );
        let server = test_server(base, Credentials::Subsonic { username: "user".into(), password: "password".into() });
        let page = server.search("", 10, 2).await.unwrap();
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.next_offset, Some(12));
    }

    #[tokio::test]
    async fn empty_jellyfin_page_terminates_despite_an_advertised_total() {
        let (base, _) = mock(r#"{"Items":[],"TotalRecordCount":200}"#, "200 OK");
        let server = test_server(base, Credentials::Jellyfin { user_id: "user".into(), token: "token".into() });
        let page = server.search("", 10, 20).await.unwrap();
        assert!(page.tracks.is_empty());
        assert_eq!(page.next_offset, None);
    }

    #[test]
    fn pagination_never_repeats_or_wraps_an_offset() {
        assert_eq!(next_page(10, 0, 20, Some(100)), None);
        assert_eq!(next_page(u32::MAX, 1, 1, None), None);
        assert_eq!(next_page(0, 2, 2, None), Some(2));
        assert_eq!(next_page(0, 1, 2, None), None);
        assert_eq!(next_page(0, 1, 2, Some(1)), None);
    }

    #[tokio::test]
    async fn jellyfin_keeps_token_in_headers_and_parses_source_format() {
        let (base, requests) = mock(
            r#"{"Items":[{"Id":"song/one","Name":"A Song","Artists":["First","Second"],"Album":"Album","RunTimeTicks":1234500000,"MediaSources":[{"MediaStreams":[{"Type":"Audio","Codec":"flac","SampleRate":192000,"BitDepth":24,"Channels":2,"BitRate":1234000}]}]}],"TotalRecordCount":2}"#,
            "200 OK",
        );
        let server =
            test_server(base, Credentials::Jellyfin { user_id: "listener".into(), token: "private-token".into() });
        let page = server.search("song", 0, 1).await.unwrap();
        assert_eq!(page.next_offset, Some(1));
        assert_eq!(page.tracks[0].duration_ms, Some(123450));
        assert_eq!(page.tracks[0].artists, vec!["First", "Second"]);
        assert_eq!(page.tracks[0].format.sample_rate, Some(192000));
        let request = requests.recv_timeout(Duration::from_secs(2)).unwrap();
        let request_line = request.lines().next().unwrap();
        assert!(!request_line.contains("private-token"));
        assert!(request.to_lowercase().contains("authorization: mediabrowser "));
        assert!(request.contains("Token=\"private-token\""));
        assert!(!request.to_lowercase().contains("x-emby-token:"));
        assert!(request_line.starts_with("GET /music/Items?"));
        assert!(request_line.contains("UserId=listener"));
        let resolved = server.resolve(&page.tracks[0]).unwrap();
        assert!(resolved.headers["Authorization"].contains("Token=\"private-token\""));
        assert!(!format!("{resolved:?}").contains("private-token"));
        let PlaybackLocation::Url(stream) = resolved.location else {
            panic!("expected server URL");
        };
        assert_eq!(stream.path(), "/music/Audio/song%2Fone/stream");
        assert!(stream.query_pairs().any(|(key, value)| key == "static" && value == "true"));
    }

    #[tokio::test]
    async fn network_errors_and_auth_rejections_do_not_expose_secrets() {
        let (base, _) = mock(
            r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"secret server detail"}}}"#,
            "200 OK",
        );
        let server = test_server(
            base,
            Credentials::Subsonic { username: "listener".into(), password: "private-password".into() },
        );
        let error = server.search("song", 0, 1).await.unwrap_err().to_string();
        assert!(error.contains("code 40"));
        assert!(!error.contains("secret server detail"));
        assert!(!error.contains("private-password"));
        let (base, _) = mock("{}", "401 Unauthorized");
        let server =
            test_server(base, Credentials::Jellyfin { user_id: "listener".into(), token: "private-token".into() });
        assert_eq!(server.search("song", 0, 1).await.unwrap_err().to_string(), "Source returned HTTP 401");
    }

    #[tokio::test]
    async fn stable_item_lookups_preserve_identity_and_encode_path_segments() {
        let (base, requests) = mock(
            r#"{"subsonic-response":{"status":"ok","song":{"id":"one","title":"Selected","artist":"Artist"}}}"#,
            "200 OK",
        );
        let source =
            test_server(base, Credentials::Subsonic { username: "listener".into(), password: "password".into() });
        assert_eq!(source.track("one").await.unwrap().title, "Selected");
        let request = requests.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(request.starts_with("GET /music/rest/getSong.view?"));
        assert!(request.lines().next().unwrap().contains("id=one"));
        let (base, requests) = mock(r#"{"Id":"one/two","Name":"Selected","Artists":["Artist"]}"#, "200 OK");
        let source = test_server(base, Credentials::Jellyfin { user_id: "user".into(), token: "token".into() });
        assert_eq!(source.track("one/two").await.unwrap().id.item, "one/two");
        assert!(
            requests
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .starts_with("GET /music/Items/one%2Ftwo?UserId=user ")
        );
        let (base, _) = mock(r#"{"Id":"wrong","Name":"Wrong track"}"#, "200 OK");
        let source = test_server(base, Credentials::Jellyfin { user_id: "user".into(), token: "token".into() });
        assert!(source.track("expected").await.unwrap_err().to_string().contains("different track identity"));
    }

    #[test]
    fn requires_secure_clean_server_urls_and_explicit_credentials() {
        for endpoint in [
            "http://example.com",
            "https://user:password@example.com",
            "https://example.com/?token=secret",
            "https://example.com/#fragment",
            "file:///music",
        ] {
            assert!(validate_base(endpoint).is_err());
        }
        assert!(validate_base("https://music.example.com/base").is_ok());
        assert!(validate_base("http://127.0.0.1:8096").is_ok());
        assert!(validate_base("http://[::1]:8096").is_ok());
        assert!(validate_base("http://[2001:db8::1]:8096").is_err());
        assert!(secret("LASTWAVE_MISSING_TEST_CREDENTIAL_1930758").is_err());
        assert!(secret("bad-name").is_err());
    }
}
