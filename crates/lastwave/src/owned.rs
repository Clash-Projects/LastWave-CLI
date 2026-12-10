//! Owned-library commands share the same supervised audio process as YouTube Music.
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use lastwave_audio::{
    Mpv, MpvEvent,
    quality::{EqBand, Processing},
};
use lastwave_core::paths::Paths;
use lastwave_os::media::{Command as MediaCommand, Controls, State, Track as MediaTrack};
use lastwave_sources::{PlaybackLocation, Source, SourceConfig};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Subcommand)]
pub enum AudioAction {
    /// List output device IDs and descriptions from mpv
    Devices,
    /// Decode an owned audio file and print observed audio API telemetry
    Inspect { file: PathBuf },
    /// Play an owned audio file with explicit output and processing options
    Play {
        file: PathBuf,
        #[command(flatten)]
        options: AudioOptions,
    },
}

#[derive(Args, Debug, Default)]
pub struct AudioOptions {
    /// Output device ID from `lastwave audio devices`
    #[arg(long)]
    pub device: Option<String>,
    /// Request exclusive/direct output; rejects all processing
    #[arg(long)]
    pub bit_perfect: bool,
    #[arg(long, default_value_t = 100.0)]
    pub volume: f64,
    #[arg(long, default_value_t = 1.0)]
    pub speed: f64,
    #[arg(long)]
    pub normalize: bool,
    #[arg(long)]
    pub skip_silence: bool,
    /// Parametric EQ band as frequency:gain:Q, repeat for multiple bands
    #[arg(long, value_parser=parse_eq)]
    pub eq: Vec<EqBand>,
    /// Pause and exit after this many seconds
    #[arg(long)]
    pub sleep: Option<u64>,
}

fn parse_eq(text: &str) -> std::result::Result<EqBand, String> {
    let fields: Vec<_> = text.split(':').collect();
    if fields.len() != 3 {
        return Err("Use frequency:gain:Q, for example 1000:-3:1".into());
    }
    let number = |n: usize| fields[n].parse::<f64>().map_err(|_| "EQ parameters must be numbers".to_owned());
    let band = EqBand { frequency: number(0)?, gain: number(1)?, q: number(2)? };
    Processing { eq: vec![band.clone()], ..Processing::default() }.arguments().map_err(|e| e.to_string())?;
    Ok(band)
}

impl AudioOptions {
    fn processing(&self) -> Processing {
        Processing {
            volume: self.volume,
            speed: self.speed,
            normalize: self.normalize,
            skip_silence: self.skip_silence,
            eq: self.eq.clone(),
            bit_perfect: self.bit_perfect,
            device: self.device.clone(),
        }
    }
}

pub async fn audio(action: AudioAction) -> Result<()> {
    match action {
        AudioAction::Devices => {
            let (tx, _) = tokio::sync::mpsc::unbounded_channel();
            let mut player = Mpv::spawn(&[], tx).await?;
            let result = player.get("audio-device-list").await;
            player.quit().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        AudioAction::Inspect { file } => inspect(&file).await,
        AudioAction::Play { file, options } => {
            let path = file.canonicalize().context("Audio file not found")?;
            if !path.is_file() {
                bail!("Choose an audio file");
            }
            let metadata = lastwave_sources::track_from_path("local", &path).ok();
            playback(
                path.to_str().context("Audio path is not Unicode")?,
                BTreeMap::new(),
                options,
                metadata.map(PlaybackMetadata::from_catalog).unwrap_or_else(|| PlaybackMetadata {
                    title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                    ..PlaybackMetadata::default()
                }),
            )
        }
    }
}

pub async fn inspect(file: &Path) -> Result<()> {
    let path = file.canonicalize().context("Audio file not found")?;
    let tags = lastwave_sources::track_from_path("local", &path)?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut player = Mpv::spawn(&["--ao=null".into()], tx).await?;
    player.load(path.to_str().context("Audio path is not Unicode")?, false, None, &tags.title).await?;
    let outcome = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some((_, event)) = rx.recv().await {
            match event {
                MpvEvent::PlaybackRestart => return Ok(()),
                MpvEvent::EndFile { reason, .. } if reason == "error" => bail!("Audio could not be decoded"),
                MpvEvent::Exited => bail!("Audio process exited"),
                _ => {}
            }
        }
        bail!("Audio process disconnected")
    })
    .await
    .context("Audio decoding timed out")?;
    if let Err(error) = outcome {
        player.quit().await;
        return Err(error);
    }
    player.set("pause", json!(true)).await?;
    let quality = player.telemetry().await;
    player.quit().await;
    println!("{}", serde_json::to_string_pretty(&json!({"track":tags,"observed":quality}))?);
    Ok(())
}

#[derive(Subcommand)]
pub enum SourceAction {
    /// List configured sources (credentials remain in environment variables)
    List,
    /// Search one configured source
    Search {
        source: String,
        query: String,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Play a track ID returned by search
    Play {
        source: String,
        item: String,
        #[command(flatten)]
        options: AudioOptions,
    },
    /// Scan local folders and print parsed metadata and unreadable-file issues
    Scan { roots: Vec<PathBuf> },
}

#[derive(Default, Deserialize)]
struct SourceFile {
    #[serde(default)]
    sources: Vec<SourceConfig>,
}

fn configured(paths: &Paths) -> Result<Vec<SourceConfig>> {
    let path = paths.config.join("sources.toml");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("Configure owned sources in {}", path.display()))?;
    let file: SourceFile = toml::from_str(&text).context("sources.toml is not valid")?;
    let mut ids = std::collections::HashSet::new();
    for source in &file.sources {
        if !ids.insert(source.id()) {
            bail!("Source IDs must be unique");
        }
    }
    Ok(file.sources)
}

/// Read-only health checks; an absent optional source file does not prevent YouTube use.
pub async fn diagnostics(paths: &Paths, offline: bool) -> lastwave_core::doctor::Section {
    use lastwave_core::doctor::{Check, Expect, Outcome, Section, timed};
    let mut section = Section { title: "OWNED SOURCES", checks: Vec::new() };
    if !paths.config.join("sources.toml").exists() {
        section.checks.push(Check {
            name: "Configuration".into(),
            expect: Expect::Optional,
            outcome: Outcome::Ok("no owned sources configured".into()),
        });
        return section;
    }
    let sources = match configured(paths) {
        Ok(sources) => sources,
        Err(_) => {
            section.checks.push(Check {
                name: "Configuration".into(),
                expect: Expect::Available,
                outcome: Outcome::Failed("sources.toml is unreadable, invalid, or contains duplicate IDs".into()),
            });
            return section;
        }
    };
    for config in sources {
        let name = config.id().to_owned();
        section.checks.push(
            timed(&name, async {
                let source = Source::from_config(config)?;
                if let SourceConfig::Local { roots, .. } = source.config() {
                    if roots.iter().any(|root| !root.is_dir()) {
                        bail!("A configured local folder is unavailable");
                    }
                    return Ok(format!("{} folders available; metadata scan not run", roots.len()));
                }
                if offline {
                    return Ok("configuration and credential variable valid; connection not tested".into());
                }
                let page = source.search("", 0, 1).await?;
                Ok(format!("catalog reachable; {} tracks in probe", page.tracks.len()))
            })
            .await,
        );
    }
    section
}

pub async fn source(paths: &Paths, action: SourceAction) -> Result<()> {
    if let SourceAction::Scan { roots } = &action {
        if roots.is_empty() {
            bail!("Provide at least one local folder");
        }
        let report = lastwave_sources::scan("local", roots)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let sources = configured(paths)?;
    if matches!(action, SourceAction::List) {
        for config in sources {
            println!("{}\t{}", config.id(), config.name());
        }
        return Ok(());
    }
    let id = match &action {
        SourceAction::Search { source, .. } | SourceAction::Play { source, .. } => source,
        _ => unreachable!(),
    };
    let config = sources.into_iter().find(|c| c.id() == id).context("Source ID is not configured")?;
    let source = Source::from_config(config)?;
    match action {
        SourceAction::Search { query, offset, limit, .. } => {
            let page = source.search(&query, offset, limit.clamp(1, 500)).await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"tracks":page.tracks,"next_offset":page.next_offset}))?
            );
            Ok(())
        }
        SourceAction::Play { item, options, .. } => {
            let track = source.track(&item).await?;
            let resolved = source.resolve(&track).await?;
            let location = match resolved.location {
                PlaybackLocation::File(path) => path.to_str().context("Audio path is not Unicode")?.to_owned(),
                PlaybackLocation::Url(url) => url.to_string(),
            };
            playback(&location, resolved.headers, options, PlaybackMetadata::from_catalog(&track)).await
        }
        _ => unreachable!(),
    }
}

#[derive(Clone, Default)]
struct PlaybackMetadata {
    title: String,
    artist: String,
    album: String,
    duration: Duration,
}

impl PlaybackMetadata {
    fn from_catalog(track: &lastwave_sources::CatalogTrack) -> Self {
        Self {
            title: track.title.clone(),
            artist: track.artists.join(", "),
            album: track.album.clone(),
            duration: Duration::from_millis(track.duration_ms.unwrap_or_default()),
        }
    }
}

async fn playback(
    location: &str,
    headers: BTreeMap<String, String>,
    options: AudioOptions,
    metadata: PlaybackMetadata,
) -> Result<()> {
    let args = options.processing().arguments()?;
    let mut fields = Vec::new();
    for (key, value) in headers {
        if key.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
            bail!("Invalid stream authorization header");
        }
        fields.push(format!("{key}: {value}"));
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut player = Mpv::spawn(&args, tx).await?;
    let (media_tx, mut media_rx) = tokio::sync::mpsc::unbounded_channel();
    let controls = Controls::new(move |command| {
        let _ = media_tx.send(command);
    });
    let volume = (options.volume.clamp(0.0, 100.0) * f64::from(u16::MAX) / 100.0).round() as u16;
    let mut state = State {
        track: Some(MediaTrack {
            title: metadata.title.clone(),
            artist: metadata.artist.clone(),
            album: metadata.album.clone(),
            duration: metadata.duration,
            artwork: None,
            link: None,
        }),
        volume,
        ..State::default()
    };
    if let Some(controls) = &controls {
        controls.update(state.clone());
    }
    // Keep the standalone owned-source command aligned with TUI/YouTube playback on suspend.
    // The pause is intentionally not undone on wake: a suspended process cannot prove that the
    // output device and stream are still valid.
    let (power_tx, mut power_events) = tokio::sync::mpsc::unbounded_channel();
    let _power_watch = lastwave_os::power::watch(Arc::new(move |event| {
        let _ = power_tx.send(event);
    }));
    // Authorization stays in private IPC, never in process command lines.
    if !fields.is_empty() {
        player.set("http-header-fields", json!(fields)).await?;
    }
    player.load(location, false, None, "LastWave owned library").await?;
    let deadline = tokio::time::sleep(Duration::from_secs(options.sleep.unwrap_or(u64::from(u32::MAX))));
    tokio::pin!(deadline);
    let outcome = loop {
        tokio::select! {
            signal=tokio::signal::ctrl_c()=>{break signal.context("Cannot listen for Ctrl-C");},
            _=&mut deadline=>break Ok(()),
            Some(command) = media_rx.recv() => {
                let result = match command {
                    MediaCommand::Play => player.set("pause", json!(false)).await,
                    MediaCommand::Pause => player.set("pause", json!(true)).await,
                    MediaCommand::Toggle => player.set("pause", json!(!state.playing)).await,
                    MediaCommand::Seek(position) => player.command(json!(["seek", position.as_secs_f64(), "absolute"])).await.map(drop),
                    MediaCommand::Volume(volume) => {
                        state.volume = volume;
                        player.set("volume", json!(f64::from(volume) * 100.0 / f64::from(u16::MAX))).await
                    }
                    MediaCommand::Next | MediaCommand::Previous => Ok(()),
                };
                if let Err(err) = result {
                    tracing::warn!("owned media control failed: {err:#}");
                }
            }
            Some(lastwave_os::power::Event::Sleep) = power_events.recv()=> {
                player.set("pause", json!(true)).await?;
            }
            Some(lastwave_os::power::Event::Wake) = power_events.recv()=> {}
            event=rx.recv()=>match event {
                Some((_,MpvEvent::PlaybackRestart))=>{
                    state.playing = true;
                    if let Some(controls) = &controls { controls.update(state.clone()); }
                    println!("{}",serde_json::to_string(&player.telemetry().await)?);
                }
                Some((_,MpvEvent::Property { id: lastwave_audio::PAUSE, data })) => {
                    state.playing = !data.as_bool().unwrap_or(false);
                    if let Some(controls) = &controls { controls.update(state.clone()); }
                }
                Some((_,MpvEvent::Property { id: lastwave_audio::TIME_POS, data })) => {
                    state.position = Duration::from_secs_f64(data.as_f64().unwrap_or_default().max(0.0));
                    if let Some(controls) = &controls { controls.update(state.clone()); }
                }
                Some((_,MpvEvent::EndFile{reason,..})) if reason=="eof"=>{
                    state.playing = false;
                    if let Some(controls) = &controls { controls.update(state.clone()); }
                    break Ok(())
                }
                Some((_,MpvEvent::EndFile{reason,..})) if reason=="error"=>break Err(anyhow::anyhow!("Audio playback failed")),
                Some((_,MpvEvent::Exited))|None=>break Err(anyhow::anyhow!("Audio process exited")),
                _=>{}
            }
        }
    };
    player.quit().await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_equalizer_inputs() {
        assert!(parse_eq("1000:-3:1").is_ok());
        for bad in ["", "1000:3", "NaN:3:1", "1000:3:0", "99999:3:1"] {
            assert!(parse_eq(bad).is_err());
        }
    }

    fn diagnostic_paths(name: &str) -> Paths {
        let root = std::env::temp_dir().join(format!("lastwave-doctor-{name}-{}", std::process::id()));
        Paths { config: root.join("config"), data: root.join("data"), cache: root.join("cache"), keychain: false }
    }

    #[tokio::test]
    async fn an_unconfigured_owned_library_is_optional_and_does_not_write() {
        let paths = diagnostic_paths("absent");
        let section = diagnostics(&paths, true).await;
        assert_eq!(section.checks.len(), 1);
        assert!(matches!(section.checks[0].expect, lastwave_core::doctor::Expect::Optional));
        assert!(!paths.config.exists());
    }

    #[tokio::test]
    async fn diagnostics_report_missing_folders_and_redact_malformed_configuration() {
        use lastwave_core::doctor::Outcome;
        let paths = diagnostic_paths("invalid");
        std::fs::create_dir_all(&paths.config).unwrap();
        let file = paths.config.join("sources.toml");
        std::fs::write(&file, "[[sources]]\ntype='local'\nid='test'\nname='Test'\nroots=['missing-fixture-folder']\n")
            .unwrap();
        let section = diagnostics(&paths, true).await;
        assert!(matches!(section.checks[0].outcome, Outcome::Failed(_)));
        std::fs::write(&file, "synthetic-secret-that-must-not-be-printed").unwrap();
        let section = diagnostics(&paths, true).await;
        assert!(!format!("{:?}", section.checks).contains("synthetic-secret"));
        std::fs::remove_dir_all(paths.config.parent().unwrap()).unwrap();
    }
}
