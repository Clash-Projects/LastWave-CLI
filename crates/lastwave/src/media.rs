//! Media keys and the system's Now Playing for `lastwave play` and `lastwave connect`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use lastwave_core::{
    player::{CurrentTrack, PlayerEvent},
    service,
};
use lastwave_os::media::{Command, Controls, State, Track};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

pub enum Event {
    Command(Command),
    Artwork { url: String, bytes: Arc<[u8]> },
}

/// Follows the player and shows it in the system's media controls, where there are any.
pub struct Media {
    controls: Option<Controls>,
    state: State,
    current_uri: Option<String>,
    /// Monotonic anchor for the position in `state` while the player is running.
    position_since: Option<Instant>,
    artwork_url: Option<String>,
    tx: UnboundedSender<Event>,
    http: reqwest::Client,
}

impl Media {
    /// The receiver yields requests from the system and loaded covers, for [`Media::on_event`].
    pub fn new() -> (Self, UnboundedReceiver<Event>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let controls = Controls::new({
            let tx = tx.clone();
            move |command| {
                let _ = tx.send(Event::Command(command));
            }
        });
        let media = Self {
            controls,
            state: State::default(),
            current_uri: None,
            position_since: None,
            artwork_url: None,
            tx,
            http: reqwest::Client::new(),
        };
        (media, rx)
    }

    pub fn on_player(&mut self, event: &PlayerEvent) {
        if self.controls.is_none() {
            return;
        }
        // Position reports are sparse; keep the system controls from rewinding when a volume,
        // artwork, or metadata event arrives between two player reports.
        self.advance_position();
        match event {
            PlayerEvent::Loading { uri, position_ms } => {
                self.state.playing = false;
                self.position_since = None;
                if self.current_uri.as_deref() == Some(uri.as_str()) {
                    self.state.position = Duration::from_millis((*position_ms).into());
                }
            }
            PlayerEvent::TrackChanged { track: current } => {
                self.current_uri = Some(current.uri.clone());
                self.state.track = Some(track(current));
                self.state.position = Duration::ZERO;
                self.state.playing = false;
                self.position_since = None;
                self.load_artwork(current);
            }
            PlayerEvent::Playing { position_ms } => {
                self.state.playing = true;
                self.state.position = Duration::from_millis((*position_ms).into());
                self.position_since = Some(Instant::now());
            }
            PlayerEvent::Paused { position_ms } => {
                self.state.playing = false;
                self.state.position = Duration::from_millis((*position_ms).into());
                self.position_since = None;
            }
            PlayerEvent::Seeked { position_ms } | PlayerEvent::PositionCorrection { position_ms } => {
                self.state.position = Duration::from_millis((*position_ms).into());
                self.position_since = self.state.playing.then(Instant::now);
            }
            PlayerEvent::PositionChanged { position_ms } => {
                self.state.position = Duration::from_millis((*position_ms).into());
                self.position_since = self.state.playing.then(Instant::now);
            }
            PlayerEvent::VolumeChanged { volume } => self.state.volume = *volume,
            PlayerEvent::Stopped => {
                self.state = State { volume: self.state.volume, ..State::default() };
                self.current_uri = None;
                self.position_since = None;
            }
            _ => return,
        }
        if let Some(controls) = &self.controls {
            controls.update(self.state.clone());
        }
    }

    /// Shows a loaded cover; requests from the system go to the player through `control`.
    pub fn on_event(&mut self, event: Event, control: impl FnOnce(Command) -> Result<()>) {
        match event {
            Event::Command(command) => {
                if let Err(err) = control(command) {
                    tracing::warn!("media control {command:?}: {err:#}");
                }
            }
            Event::Artwork { url, bytes } => {
                self.advance_position();
                if self.controls.is_some()
                    && self.artwork_url.as_deref() == Some(url.as_str())
                    && let Some(track) = self.state.track.as_mut()
                {
                    track.artwork = Some(bytes);
                    self.controls.as_ref().unwrap().update(self.state.clone());
                }
            }
        }
    }

    fn advance_position(&mut self) {
        let Some(since) = self.position_since else { return };
        if !self.state.playing {
            self.position_since = None;
            return;
        }
        let duration = self.state.track.as_ref().map_or(Duration::MAX, |track| track.duration);
        self.state.position = self.state.position.saturating_add(since.elapsed()).min(duration);
        self.position_since = Some(Instant::now());
    }

    fn load_artwork(&mut self, current: &CurrentTrack) {
        // A cover still loading for the previous track must not land on this one.
        self.artwork_url = current.cover_url_large.clone();
        let Some(url) = self.artwork_url.clone() else { return };
        let (http, tx) = (self.http.clone(), self.tx.clone());
        tokio::spawn(async move {
            let result = async { http.get(&url).send().await?.error_for_status()?.bytes().await }.await;
            match result {
                Ok(bytes) => {
                    let _ = tx.send(Event::Artwork { url, bytes: Arc::from(bytes.as_ref()) });
                }
                Err(err) => tracing::warn!("artwork {url}: {err}"),
            }
        });
    }
}

fn track(current: &CurrentTrack) -> Track {
    Track {
        title: current.name.clone(),
        artist: current.artists.join(", "),
        album: current.album.clone(),
        duration: Duration::from_millis(current.duration_ms.into()),
        artwork: None,
        link: service::web_link(&current.uri),
    }
}
