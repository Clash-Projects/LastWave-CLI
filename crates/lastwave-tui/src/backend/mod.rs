//! YouTube Music catalog and playback boundary. Offline sample data and test fakes
//! use a synthetic The service identity that is never a compiled live provider.

#[cfg(test)]
pub mod fake;

#[cfg(feature = "ytmusic")]
pub mod ytmusic;

use anyhow::{Result, bail};
use futures::stream::BoxStream;
pub use lastwave_core::service::Service;
use lastwave_core::{
    artist::ArtistPage,
    catalog::{AlbumInfo, ArtistInfo, Page, PlaylistInfo, SearchResults, ShowInfo, Track, User},
    config::Config,
    home::Home,
    lyrics::{Lyrics, LyricsQuery},
    paths::Paths,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::{app::AppEvent, playback::Repeat, views::TrackSource};

/// The services this build has.
pub const COMPILED: &[Service] = &[
    #[cfg(feature = "ytmusic")]
    Service::YouTubeMusic,
];

/// Build flavor used in diagnostics; development builds never self-update.
pub const VARIANT: Option<&str> = if cfg!(feature = "ytmusic") { Some("ytmusic") } else { None };

/// Runs `$body` with `$inner` bound to the service's own value inside `$value`, an `&` of one of
/// the enums below, whichever service it is. With no service built in, the `match` has no arms
/// and never returns.
macro_rules! dispatch {
    ($value:expr, $enum:ident, $inner:ident => $body:expr) => {
        match *$value {
            #[cfg(feature = "ytmusic")]
            $enum::YouTubeMusic(ref $inner) => $body,
            #[cfg(test)]
            $enum::Fake(ref $inner) => $body,
        }
    };
}

// ── URIs ─────────────────────────────────────────────────────────────────────────────────────
//
// What a URI looks like is known for every service, built in or not: the demo shows the service's
// sample in any build.

/// Whether a player can play `uri` by itself: a song or an episode, not a marker such as the
/// ones The service keeps between the pages of a context.
pub fn is_playable(uri: &str) -> bool {
    match Service::of(uri) {
        Some(Service::Demo) => uri.starts_with("demo:track:") || uri.starts_with("demo:episode:"),
        Some(Service::YouTubeMusic) => uri.starts_with("ytmusic:track:"),
        None => false,
    }
}

/// Whether `uri` is a song, which liking adds to the service's liked songs.
pub fn is_track(uri: &str) -> bool {
    Service::of(uri).is_some_and(|service| uri[service.key().len()..].starts_with(":track:"))
}

/// Whether `uri` is a podcast episode.
pub fn is_episode(uri: &str) -> bool {
    uri.starts_with("demo:episode:")
}

/// Liked Songs as a context to play from. the service's names the user; `None` without one.
pub fn liked_context(service: Service, user: Option<&str>) -> Option<String> {
    match service {
        Service::Demo => Some(format!("demo:user:{}:collection", user?)),
        // The "Liked Music" playlist, the same for everyone signed in.
        Service::YouTubeMusic => Some("ytmusic:playlist:LM".into()),
    }
}

/// Whether `uri` is one of the contexts [`liked_context`] gives.
pub fn is_liked_context(uri: &str) -> bool {
    match Service::of(uri) {
        Some(Service::Demo) => uri.ends_with(":collection"),
        Some(Service::YouTubeMusic) => uri == "ytmusic:playlist:LM",
        None => false,
    }
}

/// The address of `uri` on the service's website, to share; the URI itself where it has none.
pub fn web_link(uri: &str) -> String {
    let mut parts = uri.split(':');
    let (Some(service), Some(kind), Some(id)) = (parts.next().and_then(Service::from_key), parts.next(), parts.next())
    else {
        return uri.to_owned();
    };
    match (service, kind) {
        (Service::Demo, _) => uri.to_owned(),
        (Service::YouTubeMusic, "track") => format!("https://music.youtube.com/watch?v={id}"),
        (Service::YouTubeMusic, "playlist") => format!("https://music.youtube.com/playlist?list={id}"),
        (Service::YouTubeMusic, "album") => format!("https://music.youtube.com/browse/{id}"),
        (Service::YouTubeMusic, "artist") => format!("https://music.youtube.com/channel/{id}"),
        (Service::YouTubeMusic, _) => uri.to_owned(),
    }
}

// ── What a service offers ────────────────────────────────────────────────────────────────────
//
// Playing, browsing and the library work alike everywhere; the interface hides the rest where
// the service it plays from lacks it.

// ── Signing in and starting ──────────────────────────────────────────────────────────────────

/// A service the user is signed in to, ready to start.
pub enum Account {
    #[cfg(feature = "ytmusic")]
    YouTubeMusic(ytmusic::Account),
}

/// What a service's player starts with.
pub struct Launch {
    pub paths: Paths,
    /// Where the last session left the volume, if anywhere.
    pub volume: Option<u16>,
    pub tx: UnboundedSender<AppEvent>,
}

impl Account {
    /// Checks that the user is signed in to `service`, which this build must have.
    pub async fn open(service: Service, paths: &Paths, _config: &Config) -> Result<Self> {
        match service {
            #[cfg(feature = "ytmusic")]
            Service::YouTubeMusic => Ok(Account::YouTubeMusic(ytmusic::Account::open(paths)?)),
            #[allow(unreachable_patterns)]
            other => bail!("{} isn't built into this lastwave", other.name()),
        }
    }

    /// Starts the service's player in the background, which reports with
    /// [`AppEvent::PlayerReady`] once it is up, and returns what the loader asks for the rest.
    pub fn start(self, launch: Launch) -> Catalog {
        match self {
            #[cfg(feature = "ytmusic")]
            Account::YouTubeMusic(account) => Catalog::YouTubeMusic(account.start(launch)),
        }
    }
}

// ── Playing ──────────────────────────────────────────────────────────────────────────────────

/// lastwave's own player for a service. Commands return at once; what they lead to comes back as
/// [`AppEvent::Player`] events.
pub enum Player {
    #[cfg(feature = "ytmusic")]
    YouTubeMusic(ytmusic::Controller),
    /// Stands in for either service in tests.
    #[cfg(test)]
    Fake(fake::Fake),
}

impl Player {
    pub fn service(&self) -> Service {
        match *self {
            #[cfg(feature = "ytmusic")]
            Player::YouTubeMusic(_) => Service::YouTubeMusic,
            #[cfg(test)]
            Player::Fake(ref fake) => fake.service(),
        }
    }

    /// Plays `context_uri`, at `track_uri` if given.
    pub fn play(&self, context_uri: String, track_uri: Option<String>) -> Result<()> {
        dispatch!(self, Player, player => player.play(context_uri, track_uri))
    }

    /// Continues a track from the last session at `position_ms`, in its context if known.
    pub fn resume(&self, context: Option<String>, track: String, position_ms: u32) -> Result<()> {
        dispatch!(self, Player, player => player.resume(context, track, position_ms))
    }

    pub fn play_shuffled(&self, context_uri: String) -> Result<()> {
        dispatch!(self, Player, player => player.play_shuffled(context_uri))
    }

    /// Plays or pauses; with nothing loaded, takes over what plays elsewhere, if anything.
    pub fn toggle(&self, has_track: bool) -> Result<()> {
        dispatch!(self, Player, player => player.toggle(has_track))
    }

    pub fn pause(&self) -> Result<()> {
        dispatch!(self, Player, player => player.pause())
    }

    /// Resumes without toggling against a delayed player-state report.
    pub fn unpause(&self) -> Result<()> {
        dispatch!(self, Player, player => player.unpause())
    }

    pub fn next(&self) -> Result<()> {
        dispatch!(self, Player, player => player.next())
    }

    pub fn previous(&self) -> Result<()> {
        dispatch!(self, Player, player => player.previous())
    }

    pub fn seek(&self, position_ms: u32) -> Result<()> {
        dispatch!(self, Player, player => player.seek(position_ms))
    }

    /// From 0 to 65535.
    pub fn set_volume(&self, volume: u16) -> Result<()> {
        dispatch!(self, Player, player => player.set_volume(volume))
    }

    pub fn shuffle(&self, on: bool) -> Result<()> {
        dispatch!(self, Player, player => player.shuffle(on))
    }

    pub fn repeat(&self, mode: Repeat) -> Result<()> {
        dispatch!(self, Player, player => player.repeat(mode))
    }

    /// Empties the queue; the rest of the context stays.
    pub fn clear_queue(&self) -> Result<()> {
        dispatch!(self, Player, player => player.clear_queue())
    }

    /// Adds a track after the ones queued before.
    pub fn add_to_queue(&self, uri: &str) -> Result<()> {
        dispatch!(self, Player, player => player.add_to_queue(uri))
    }

    pub fn shutdown(&self) {
        dispatch!(self, Player, player => player.shutdown())
    }

    // What only some services can do; the others say so, or do nothing.

    /// Jumps ahead to `uri` in what plays next, where the player keeps that list itself.
    /// `false` where it doesn't: the app gets there with the queue's commands instead.
    pub fn skip_to(&self, uri: &str) -> Result<bool> {
        match self {
            #[cfg(feature = "ytmusic")]
            Player::YouTubeMusic(player) => player.skip_to(uri),
            #[allow(unreachable_patterns)]
            _ => Ok(false),
        }
    }

    /// Plays every song at about the same loudness, or as loud as it is.
    pub fn set_normalize(&self, normalize: bool) {
        dispatch!(self, Player, player => player.set_normalize(normalize))
    }

    /// The account the player plays for, where the service needs it to name the user's own
    /// contexts, like the service's Liked Songs.
    pub fn user(&self) -> Option<String> {
        None
    }

    /// Drops the connection to the service for a fresh one, as after the computer slept, where
    /// the player has one to lose.
    pub fn reconnect(&self) {}
}

// ── Browsing ─────────────────────────────────────────────────────────────────────────────────

/// Some of the tracks asked for in the queue; see [`crate::loader::DataEvent::QueueTracks`].
pub struct Found {
    pub asked: Vec<String>,
    pub tracks: Vec<Track>,
    /// Whether the service was asked at all.
    pub reached: bool,
}

/// What a service has to show and do besides playing: its catalog, the user's library, and
/// for some, the account's other devices. Cheap to clone.
#[derive(Clone)]
pub enum Catalog {
    #[cfg(feature = "ytmusic")]
    YouTubeMusic(ytmusic::Catalog),
    #[cfg(test)]
    Fake(fake::Catalog),
}

impl Catalog {
    pub fn service(&self) -> Service {
        match *self {
            #[cfg(feature = "ytmusic")]
            Catalog::YouTubeMusic(_) => Service::YouTubeMusic,
            #[cfg(test)]
            Catalog::Fake(ref fake) => fake.service(),
        }
    }

    /// Whether the service knows who listens. Without, it browses and plays, but has no
    /// library, likes or user to show.
    pub fn signed_in(&self) -> bool {
        match self {
            #[cfg(feature = "ytmusic")]
            Catalog::YouTubeMusic(catalog) => catalog.signed_in(),
            #[allow(unreachable_patterns)]
            _ => true,
        }
    }

    pub async fn me(&self) -> Result<User> {
        dispatch!(self, Catalog, catalog => catalog.me().await)
    }

    /// Home, or the Home of the chip with this ID, for services with chips.
    pub async fn home(&self, chip: Option<&str>) -> Result<Home> {
        dispatch!(self, Catalog, catalog => catalog.home(chip).await)
    }

    pub async fn artist(&self, uri: &str) -> Result<ArtistPage> {
        dispatch!(self, Catalog, catalog => catalog.artist(uri).await)
    }

    pub async fn search(&self, query: &str) -> Result<SearchResults> {
        dispatch!(self, Catalog, catalog => catalog.search(query).await)
    }

    /// The songs of a list, in pages as they arrive, in order. Every page but the last has
    /// `next_offset`; a failed one ends the list.
    pub fn tracks(&self, source: TrackSource) -> BoxStream<'static, Result<Page<Track>>> {
        dispatch!(self, Catalog, catalog => catalog.tracks(source))
    }

    pub async fn playlists(&self) -> Result<Vec<PlaylistInfo>> {
        dispatch!(self, Catalog, catalog => catalog.playlists().await)
    }

    pub async fn liked_count(&self) -> Result<u32> {
        dispatch!(self, Catalog, catalog => catalog.liked_count().await)
    }

    pub async fn saved_albums(&self) -> Result<Vec<AlbumInfo>> {
        dispatch!(self, Catalog, catalog => catalog.saved_albums().await)
    }

    pub async fn followed_artists(&self) -> Result<Vec<ArtistInfo>> {
        dispatch!(self, Catalog, catalog => catalog.followed_artists().await)
    }

    pub async fn saved_shows(&self) -> Result<Vec<ShowInfo>> {
        dispatch!(self, Catalog, catalog => catalog.saved_shows().await)
    }

    /// `None` when the song has no lyrics anywhere, LRCLIB included.
    pub async fn lyrics(&self, query: LyricsQuery<'_>) -> Result<Option<Lyrics>> {
        dispatch!(self, Catalog, catalog => catalog.lyrics(query).await)
    }

    /// Which `uris` are in the library, a batch at a time.
    pub fn check_saved(&self, uris: Vec<String>) -> BoxStream<'static, Result<Vec<(String, bool)>>> {
        dispatch!(self, Catalog, catalog => catalog.check_saved(uris))
    }

    /// Likes, saves or follows `uri`, or undoes it.
    pub async fn set_saved(&self, uri: &str, saved: bool) -> Result<()> {
        dispatch!(self, Catalog, catalog => catalog.set_saved(uri, saved).await)
    }

    pub async fn add_to_playlist(&self, playlist_id: &str, uris: &[String]) -> Result<()> {
        dispatch!(self, Catalog, catalog => catalog.add_to_playlist(playlist_id, uris).await)
    }

    /// Adds `uri` to the queue of the device that plays.
    pub async fn add_to_queue(&self, uri: &str) -> Result<()> {
        dispatch!(self, Catalog, catalog => catalog.add_to_queue(uri).await)
    }

    /// Details of tracks in the queue, a batch at a time.
    pub fn queue_tracks(&self, uris: Vec<String>) -> BoxStream<'static, Found> {
        dispatch!(self, Catalog, catalog => catalog.queue_tracks(uris))
    }

    /// The service's own list of what plays next, for when the player hasn't said.
    pub async fn upcoming(&self) -> Result<Vec<Track>> {
        dispatch!(self, Catalog, catalog => catalog.upcoming().await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_songs_and_episodes_from_markers() {
        assert!(is_playable("demo:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert!(is_playable("demo:episode:1"));
        assert!(!is_playable("demo:delimiter"));
        assert!(is_playable("ytmusic:track:dQw4w9WgXcQ"));
        assert!(!is_playable("ytmusic:album:MPREb_1"));
        assert!(is_track("demo:track:1") && is_track("ytmusic:track:1"));
        assert!(!is_track("demo:episode:1") && !is_track("ytmusic:playlist:LM") && !is_track("track:1"));
    }

    #[test]
    fn builds_web_links() {
        assert_eq!(web_link("demo:track:abc"), "demo:track:abc");
        assert_eq!(web_link("demo:album:abc"), "demo:album:abc");
        assert_eq!(web_link("ytmusic:track:dQw4w9WgXcQ"), "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(web_link("ytmusic:playlist:PL1"), "https://music.youtube.com/playlist?list=PL1");
        assert_eq!(web_link("ytmusic:album:MPREb_1"), "https://music.youtube.com/browse/MPREb_1");
        assert_eq!(web_link("ytmusic:artist:UC1"), "https://music.youtube.com/channel/UC1");
        assert_eq!(web_link("local:file"), "local:file");
    }

    #[test]
    fn liked_songs_are_a_context_of_their_own() {
        let demo = liked_context(Service::Demo, Some("sam")).unwrap();
        assert_eq!(demo, "demo:user:sam:collection");
        assert!(is_liked_context(&demo));
        assert_eq!(liked_context(Service::Demo, None), None);
        assert!(is_liked_context(&liked_context(Service::YouTubeMusic, None).unwrap()));
        assert!(!is_liked_context("demo:playlist:37i9dQZF1EYkqdzj48dyYq"));
    }
}
