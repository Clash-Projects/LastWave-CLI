//! User-configured owned music sources. Network credentials are kept out of durable IDs.

mod local;
mod matching;
mod server;

pub use local::{ScanIssue, ScanReport, scan, track_from_path};
pub use matching::{MatchDecision, conservative_match};

use std::{collections::BTreeMap, fmt, path::PathBuf};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use url::Url;

/// Credentials name environment variables rather than storing secrets in source configuration.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SourceConfig {
    Local { id: String, name: String, roots: Vec<PathBuf> },
    Subsonic { id: String, name: String, url: String, username: String, password_env: String },
    Jellyfin { id: String, name: String, url: String, user_id: String, token_env: String },
}

impl fmt::Debug for SourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Local { .. } => "local",
            Self::Subsonic { .. } => "subsonic",
            Self::Jellyfin { .. } => "jellyfin",
        };
        f.debug_struct("SourceConfig")
            .field("type", &kind)
            .field("id", &self.id())
            .field("name", &self.name())
            .finish_non_exhaustive()
    }
}

impl SourceConfig {
    pub fn id(&self) -> &str {
        match self {
            Self::Local { id, .. } | Self::Subsonic { id, .. } | Self::Jellyfin { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Local { name, .. } | Self::Subsonic { name, .. } | Self::Jellyfin { name, .. } => name,
        }
    }
}

/// Source identity always includes the configured instance; equal IDs on different servers differ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackId {
    pub provider: String,
    pub item: String,
}

/// Metadata declared by the file parser/server. Live output telemetry is a separate record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFormat {
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub bitrate_kbps: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogTrack {
    pub id: TrackId,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub format: SourceFormat,
    /// A local path is not used for a network item and never contains server credentials.
    pub local_path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct CatalogPage {
    pub tracks: Vec<CatalogTrack>,
    pub next_offset: Option<u32>,
}

#[derive(Clone)]
pub enum PlaybackLocation {
    File(PathBuf),
    Url(Url),
}

impl fmt::Debug for PlaybackLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Url(_) => f.write_str("Url(<redacted>)"),
        }
    }
}

/// Ephemeral playback material: never serialize this into session files, logs or cache keys.
#[derive(Clone)]
pub struct ResolvedTrack {
    pub location: PlaybackLocation,
    pub headers: BTreeMap<String, String>,
    pub format: SourceFormat,
}

impl fmt::Debug for ResolvedTrack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedTrack")
            .field("location", &self.location)
            .field("headers", &"<redacted>")
            .field("format", &self.format)
            .finish()
    }
}

pub struct Source {
    config: SourceConfig,
    server: Option<server::Server>,
}

impl Source {
    pub fn from_config(config: SourceConfig) -> Result<Self> {
        validate_id(config.id())?;
        let server = match &config {
            SourceConfig::Local { roots, .. } => {
                if roots.is_empty() {
                    bail!("A local source needs at least one configured folder");
                }
                None
            }
            _ => Some(server::Server::new(&config)?),
        };
        Ok(Self { config, server })
    }

    pub fn config(&self) -> &SourceConfig {
        &self.config
    }

    /// Local metadata parsing runs on a blocking worker; paginated network catalogs stay async.
    pub async fn search(&self, query: &str, offset: u32, limit: u32) -> Result<CatalogPage> {
        if !(1..=500).contains(&limit) {
            bail!("Page size must be between 1 and 500");
        }
        if let Some(server) = &self.server {
            return server.search(query, offset, limit).await;
        }
        let SourceConfig::Local { id, roots, .. } = &self.config else { unreachable!() };
        let (id, roots) = (id.clone(), roots.clone());
        let report = tokio::task::spawn_blocking(move || scan(&id, &roots)).await??;
        if report.tracks.is_empty() && !report.issues.is_empty() {
            bail!("No readable audio files found; check source folders with the scan command");
        }
        let query = query.to_lowercase();
        let mut matches = report.tracks.into_iter().filter(|t| {
            query.is_empty()
                || format!("{} {} {}", t.title, t.artists.join(" "), t.album).to_lowercase().contains(&query)
        });
        let tracks: Vec<_> = matches.by_ref().skip(offset as usize).take(limit as usize).collect();
        let next_offset = matches.next().map(|_| offset.saturating_add(limit));
        Ok(CatalogPage { tracks, next_offset })
    }

    pub async fn resolve(&self, track: &CatalogTrack) -> Result<ResolvedTrack> {
        if track.id.provider != self.config.id() {
            bail!("Track belongs to another source instance");
        }
        if let Some(server) = &self.server {
            return server.resolve(track);
        }
        let SourceConfig::Local { id, roots, .. } = &self.config else { unreachable!() };
        let path =
            track.local_path.as_ref().ok_or_else(|| anyhow::anyhow!("Local track has no file path"))?.canonicalize()?;
        let allowed = roots.iter().filter_map(|r| r.canonicalize().ok()).any(|root| path.starts_with(root));
        if !allowed {
            bail!("Local track is outside the configured source folders");
        }
        let fresh = track_from_path(id, &path)?;
        if fresh.id != track.id {
            bail!("Local track identity changed");
        }
        Ok(ResolvedTrack { location: PlaybackLocation::File(path), headers: BTreeMap::new(), format: fresh.format })
    }

    /// Looks up a durable item ID within this configured source instance.
    pub async fn track(&self, item: &str) -> Result<CatalogTrack> {
        if item.is_empty() || item.len() > 512 || item.chars().any(char::is_control) {
            bail!("Invalid source track identity");
        }
        if let Some(server) = &self.server {
            return server.track(item).await;
        }
        let SourceConfig::Local { id, roots, .. } = &self.config else { unreachable!() };
        let (id, roots, item) = (id.clone(), roots.clone(), item.to_owned());
        tokio::task::spawn_blocking(move || {
            scan(&id, &roots)?
                .tracks
                .into_iter()
                .find(|track| track.id.item == item)
                .ok_or_else(|| anyhow::anyhow!("Local track was not found in the configured folders"))
        })
        .await?
    }
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 80 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)) {
        bail!("Source ID must use 1–80 letters, numbers, underscores or hyphens");
    }
    Ok(())
}

/// Catalog text is shown in terminals; remote/file tags must not inject control sequences.
fn catalog_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}
