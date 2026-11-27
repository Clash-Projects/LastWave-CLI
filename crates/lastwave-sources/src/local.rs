use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use lofty::{
    config::ParseOptions,
    file::{AudioFile, FileType, TaggedFileExt},
    probe::Probe,
    tag::{Accessor, ItemKey},
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{CatalogTrack, SourceFormat, TrackId, catalog_text, validate_id};

#[derive(Clone, Debug, Serialize)]
pub struct ScanIssue {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ScanReport {
    pub tracks: Vec<CatalogTrack>,
    pub issues: Vec<ScanIssue>,
}

/// Recursively scans explicit folders. Directory symlinks are not followed, preventing cycles.
/// Corrupt/unreadable tracks are reported individually without hiding healthy files.
pub fn scan(provider: &str, roots: &[PathBuf]) -> Result<ScanReport> {
    validate_id(provider)?;
    let mut report = ScanReport::default();
    let mut pending: Vec<_> = roots.to_vec();
    let mut seen = HashSet::new();
    while let Some(path) = pending.pop() {
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) => {
                report.issues.push(ScanIssue { path, message: error.to_string() });
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let canonical = match path.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                report.issues.push(ScanIssue { path, message: error.to_string() });
                continue;
            }
        };
        if !seen.insert(canonical.clone()) {
            continue;
        }
        if meta.is_dir() {
            match fs::read_dir(&path) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => pending.push(entry.path()),
                            Err(error) => {
                                report.issues.push(ScanIssue { path: path.clone(), message: error.to_string() })
                            }
                        }
                    }
                }
                Err(error) => report.issues.push(ScanIssue { path, message: error.to_string() }),
            }
        } else if meta.is_file() && supported(&path) {
            match track_from_path(provider, &canonical) {
                Ok(track) => report.tracks.push(track),
                Err(error) => report.issues.push(ScanIssue { path, message: error.to_string() }),
            }
        }
        if seen.len() > 200_000 {
            bail!("Source scan exceeds 200000 entries; select narrower folders");
        }
    }
    report.tracks.sort_by(|a, b| {
        (&a.artists, &a.album, &a.title, &a.id.item).cmp(&(&b.artists, &b.album, &b.title, &b.id.item))
    });
    Ok(report)
}

fn supported(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "flac" | "wav" | "mp3" | "m4a" | "mp4" | "ogg" | "opus" | "aac" | "aiff" | "aif" | "ape" | "wv"
        )
    })
}

pub fn track_from_path(provider: &str, path: &Path) -> Result<CatalogTrack> {
    validate_id(provider)?;
    let path = path.canonicalize().context("Audio file is unavailable")?;
    if !path.is_file() {
        bail!("Audio path is not a file");
    }
    let tagged = Probe::open(&path)?
        .options(ParseOptions::new().read_cover_art(false))
        .guess_file_type()?
        .read()
        .context("Audio metadata is unreadable")?;
    let properties = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let title = tag
        .and_then(|t| t.title())
        .map(|t| t.into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    let artists = tag.map(|t| t.get_strings(ItemKey::TrackArtist).map(catalog_text).collect()).unwrap_or_default();
    let album = tag.and_then(|t| t.album()).map(|a| catalog_text(&a)).unwrap_or_default();
    let item = format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()));
    Ok(CatalogTrack {
        id: TrackId { provider: provider.into(), item },
        title: catalog_text(&title),
        artists,
        album,
        duration_ms: u64::try_from(properties.duration().as_millis()).ok().filter(|d| *d > 0),
        format: SourceFormat {
            // Container-only formats (WAV, MP4, MPEG) do not establish the codec.
            codec: match tagged.file_type() {
                FileType::Flac => Some("flac"),
                FileType::Opus => Some("opus"),
                FileType::Vorbis => Some("vorbis"),
                FileType::Aac => Some("aac"),
                FileType::Ape => Some("ape"),
                FileType::WavPack => Some("wavpack"),
                _ => None,
            }
            .map(str::to_owned),
            sample_rate: properties.sample_rate(),
            bit_depth: properties.bit_depth(),
            channels: properties.channels(),
            bitrate_kbps: properties.audio_bitrate(),
        },
        local_path: Some(path),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlaybackLocation, Source, SourceConfig};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "lastwave-sources-{}-{:032x}",
                std::process::id(),
                rand::random::<u128>()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wav(path: &Path, sample_rate: u32, depth: u16) {
        let channels = 2u16;
        let block = channels * depth / 8;
        let data_size = sample_rate / 10 * u32::from(block);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * u32::from(block)).to_le_bytes());
        bytes.extend_from_slice(&block.to_le_bytes());
        bytes.extend_from_slice(&depth.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.resize(bytes.len() + data_size as usize, 0);
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn scans_unicode_audio_once_and_reports_corrupt_files() {
        let fixture = Fixture::new();
        let audio = fixture.0.join("夜の音.wav");
        wav(&audio, 96000, 24);
        fs::write(fixture.0.join("broken.flac"), b"not an audio file").unwrap();
        fs::write(fixture.0.join("notes.txt"), b"not audio").unwrap();
        let report = scan("local", &[fixture.0.clone(), fixture.0.clone()]).unwrap();
        assert_eq!(report.tracks.len(), 1);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.tracks[0].title, "夜の音");
        assert_eq!(report.tracks[0].format.sample_rate, Some(96000));
        assert_eq!(report.tracks[0].format.bit_depth, Some(24));
        assert_eq!(report.tracks[0].duration_ms, Some(100));
        assert_eq!(track_from_path("other", &audio).unwrap().id.item, report.tracks[0].id.item);
        assert_ne!(track_from_path("other", &audio).unwrap().id, report.tracks[0].id);
    }

    #[test]
    fn a_skipped_symlink_does_not_hide_its_real_target() {
        let fixture = Fixture::new();
        let audio = fixture.0.join("song.wav");
        let alias = fixture.0.join("alias.wav");
        wav(&audio, 44100, 16);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&audio, &alias).unwrap();
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_file(&audio, &alias) {
            if error.raw_os_error() == Some(1314) {
                eprintln!("symlink regression requires Windows Developer Mode or symlink privilege");
                return;
            }
            panic!("{error}");
        }
        // Roots are popped from the end, so visit the excluded alias first.
        let report = scan("local", &[audio.clone(), alias]).unwrap();
        assert_eq!(report.tracks.len(), 1);
        assert_eq!(report.tracks[0].local_path, Some(audio.canonicalize().unwrap()));
    }

    #[test]
    fn reads_embedded_title_artist_and_album_instead_of_the_filename() {
        let fixture = Fixture::new();
        let audio = fixture.0.join("filename.wav");
        wav(&audio, 44100, 16);
        let mut info = b"INFO".to_vec();
        for (key, text) in [(b"INAM", "Tagged Song"), (b"IART", "Named Artist"), (b"IPRD", "Named Album")] {
            let size = text.len() + 1;
            info.extend_from_slice(key);
            info.extend_from_slice(&(size as u32).to_le_bytes());
            info.extend_from_slice(text.as_bytes());
            info.push(0);
            if size % 2 == 1 {
                info.push(0);
            }
        }
        let mut bytes = fs::read(&audio).unwrap();
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&(info.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&info);
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        fs::write(&audio, bytes).unwrap();
        let track = track_from_path("local", &audio).unwrap();
        assert_eq!(track.title, "Tagged Song");
        assert_eq!(track.artists, vec!["Named Artist"]);
        assert_eq!(track.album, "Named Album");
    }

    #[tokio::test]
    async fn resolves_only_files_within_the_configured_source_and_checks_stable_ids() {
        let fixture = Fixture::new();
        let other = Fixture::new();
        wav(&fixture.0.join("song.wav"), 44100, 16);
        wav(&other.0.join("outside.wav"), 192000, 24);
        let source = Source::from_config(SourceConfig::Local {
            id: "owned".into(),
            name: "My Music".into(),
            roots: vec![fixture.0.clone()],
        })
        .unwrap();
        let page = source.search("song", 0, 10).await.unwrap();
        assert_eq!(page.tracks.len(), 1);
        let track = source.track(&page.tracks[0].id.item).await.unwrap();
        let resolved = source.resolve(&track).await.unwrap();
        assert!(matches!(resolved.location, PlaybackLocation::File(_)));
        let outside = track_from_path("owned", &other.0.join("outside.wav")).unwrap();
        assert!(source.resolve(&outside).await.is_err());
        let mut changed = track.clone();
        changed.id.provider = "other".into();
        assert!(source.resolve(&changed).await.is_err());
        changed = track;
        changed.id.item = "forged-id".into();
        assert!(source.resolve(&changed).await.is_err());
        assert!(source.search("", 0, 0).await.is_err());
        assert!(source.track("missing").await.is_err());
    }
}
