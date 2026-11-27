// Without a service, the commands for one have nothing to hand their arguments to, and stop
// at the first service they would go through.
#![cfg_attr(not(feature = "ytmusic"), allow(unused_variables, unreachable_code, clippy::never_loop))]

mod doctor;
#[cfg(feature = "ytmusic")]
mod headless;
#[cfg(target_os = "linux")]
mod launcher;
#[cfg(feature = "ytmusic")]
mod media;
#[cfg(target_os = "linux")]
mod omarchy;
mod owned;
#[cfg(feature = "ytmusic")]
mod prompt;
mod style;
mod update;
#[cfg(feature = "ytmusic")]
mod ytmusic;

use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, builder::PossibleValuesParser};
use lastwave_core::{config::Config, paths::Paths, service::Service};
use lastwave_tui::SERVICES;
use tracing_subscriber::{filter::Targets, fmt, prelude::*};

#[derive(Parser)]
#[command(name = "lastwave", version = version(), about = about())]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Play, inspect or select output for your owned audio
    Audio {
        #[command(subcommand)]
        action: owned::AudioAction,
    },
    /// Browse your local, Subsonic or Jellyfin libraries
    Source {
        #[command(subcommand)]
        action: owned::SourceAction,
    },
    /// Sign in to your music services, or to the one named
    Login {
        /// The service; every one in use when left out
        #[arg(value_parser = PossibleValuesParser::new(Service::ALL.map(Service::key)))]
        service: Option<String>,
        /// Sign in again, even where already signed in
        #[arg(long)]
        force: bool,
        /// Only check, quietly: exit with 0 when signed in, 1 when not
        #[arg(long, conflicts_with = "force")]
        check: bool,
    },
    /// Sign out of YouTube Music; it browses and plays without an account then
    #[cfg(feature = "ytmusic")]
    Logout {
        #[arg(value_parser = PossibleValuesParser::new([Service::YouTubeMusic.key()]))]
        service: String,
    },
    /// Check what each of your music services can reach
    Doctor {
        /// Check installed tools, saved sign-in, devices and source configuration without network requests
        #[arg(long)]
        offline: bool,
    },
    /// Update lastwave to the latest release
    #[cfg_attr(not(feature = "ytmusic"), command(hide = true))]
    Update,
    /// Play a song, album, playlist or artist directly in lastwave
    Play {
        /// YouTube Music URI or URL, such as https://music.youtube.com/watch?v=d7woYjGWs6k
        uri: String,
        /// Shuffle
        #[arg(short, long)]
        shuffle: bool,
    },
    /// Try the interface with a built-in sample library, no account needed (nothing plays)
    Demo,
    /// Add lastwave to the desktop's app menu, with its icon
    #[cfg(target_os = "linux")]
    Launcher {
        #[command(subcommand)]
        action: launcher::Action,
    },
    /// Make lastwave part of Omarchy: a bar widget, the theme's colors, menu entries and a launcher
    #[cfg(target_os = "linux")]
    Omarchy {
        #[command(subcommand)]
        action: omarchy::Action,
    },
}

/// The version and the music services built in, like `0.1.0 (ytmusic)`. The installer reads
/// them from `lastwave --version`.
fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let services: Vec<&str> = SERVICES.iter().map(|service| service.key()).collect();
        let services = if services.is_empty() { "demo only".to_owned() } else { services.join(", ") };
        format!("{} ({services})", env!("CARGO_PKG_VERSION"))
    });
    &VERSION
}

/// Describe the music sources built into this binary.
fn about() -> &'static str {
    static ABOUT: LazyLock<String> = LazyLock::new(|| {
        let names: Vec<&str> = SERVICES.iter().map(|service| service.name()).collect();
        let names = if names.is_empty() { "Music".to_owned() } else { names.join(" and ") };
        format!("{names} in your terminal")
    });
    &ABOUT
}

fn main() -> Result<()> {
    // Identify the application to PulseAudio on Linux.
    // SAFETY: no other threads exist yet, so nothing can read the environment concurrently.
    unsafe {
        std::env::set_var("PULSE_PROP_application.name", "lastwave");
        std::env::set_var("PULSE_PROP_application.icon_name", "audio-x-generic");
        std::env::set_var("PULSE_PROP_media.role", "music");
    }
    limit_malloc_arenas();
    // The main thread belongs to the OS integration; lastwave itself runs on another one.
    lastwave_os::run_main(|| tokio::runtime::Runtime::new()?.block_on(run()))
}

/// glibc gives each thread that allocates its own heap arena and holds on to memory freed in
/// it; across tokio's worker pool that adds up to tens of megabytes. Two arenas are plenty.
///
/// glibc also raises its mmap threshold to the largest block freed so far, up to 32 MB. After
/// the first big cover, every image buffer and response body was carved from the arenas, which
/// only shrink when trimmed. A fixed threshold keeps large blocks in their own mappings, which
/// go back to the system as soon as they are freed.
fn limit_malloc_arenas() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: called before any other thread exists.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
    }
}

async fn run() -> Result<()> {
    // Select the workspace TLS provider explicitly.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let cli = Cli::parse();
    let mut paths = Paths::resolve()?;
    paths.keychain = Config::load(&paths)?.keychain()?;
    init_logging(&paths, matches!(cli.command, None | Some(Command::Demo)))?;
    match cli.command {
        Some(Command::Audio { action }) => owned::audio(action).await,
        Some(Command::Source { action }) => owned::source(&paths, action).await,
        Some(Command::Login { service, check: true, .. }) => {
            if !signed_in(&paths, service.as_deref()).await? {
                std::process::exit(1);
            }
            Ok(())
        }
        Some(Command::Login { service, force, .. }) => login(&paths, service.as_deref(), force).await,
        #[cfg(feature = "ytmusic")]
        Some(Command::Logout { .. }) => ytmusic::logout(&paths),
        Some(Command::Doctor { offline }) => {
            let enabled = Config::load(&paths)?.enabled_services(SERVICES);
            doctor::run(&paths, &enabled, offline).await
        }
        Some(Command::Update) => update::run().await,
        Some(Command::Play { uri, shuffle }) => play(&paths, &uri, shuffle).await,
        Some(Command::Demo) => update::restart_if_asked(lastwave_tui::demo(&paths).await?),
        #[cfg(target_os = "linux")]
        Some(Command::Launcher { action }) => launcher::run(action),
        #[cfg(target_os = "linux")]
        Some(Command::Omarchy { action }) => omarchy::run(action),
        None => update::restart_if_asked(lastwave_tui::run(&paths).await?),
    }
}

/// The services a command is about: the one `named`, which must be built in, or else every
/// one in use.
fn services(paths: &Paths, named: Option<&str>) -> Result<Vec<Service>> {
    let Some(key) = named else {
        let enabled = Config::load(paths)?.enabled_services(SERVICES);
        if enabled.is_empty() {
            bail!("{}", lastwave_tui::no_service(paths));
        }
        return Ok(enabled);
    };
    let service = Service::from_key(key).with_context(|| format!("“{key}” is not a music service lastwave knows"))?;
    if !SERVICES.contains(&service) {
        bail!("This lastwave was built without {}.", service.name());
    }
    Ok(vec![service])
}

/// Logs go to stderr for CLI commands; the TUI owns the screen, so it logs to a file.
fn init_logging(paths: &Paths, tui: bool) -> Result<()> {
    let logs = tracing_subscriber::registry().with(log_filter(std::env::var("LASTWAVE_LOG").ok().as_deref()));
    if tui {
        std::fs::create_dir_all(&paths.cache)?;
        std::fs::File::create(paths.log_file())?;
        // Append mode: the TUI also redirects stderr into this file.
        let file = std::fs::OpenOptions::new().append(true).open(paths.log_file())?;
        logs.with(fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(file))).init();
    } else {
        logs.with(fmt::layer().with_writer(std::io::stderr)).init();
    }
    Ok(())
}

/// Signs in to the service `named`, or to every one in use; YouTube Music, which plays
/// without an account too, only when asked to or when the user says yes.
async fn login(paths: &Paths, named: Option<&str>, force: bool) -> Result<()> {
    let services = services(paths, named)?;
    for &service in &services {
        if services.len() > 1 {
            println!("\n  {}", style::bold(service.name()));
        }
        let signed_in: bool = match service {
            #[cfg(feature = "ytmusic")]
            Service::YouTubeMusic => {
                if services.len() == 1 {
                    println!();
                }
                ytmusic::login(paths, force, services.len() > 1).await?
            }
            #[allow(unreachable_patterns)]
            other => bail!("{} isn't built into this lastwave", other.name()),
        };
        // Nothing to test after a sign-in that was called off.
        if !signed_in && services.len() == 1 {
            return Ok(());
        }
    }
    println!("  Done. Test everything with {}\n", style::bold("lastwave doctor"));
    Ok(())
}

/// Whether the service `named`, or every one in use, has a sign-in saved, wherever it keeps
/// it: files or the keychain. Nothing goes online, so the installer can ask in passing.
async fn signed_in(paths: &Paths, named: Option<&str>) -> Result<bool> {
    for service in services(paths, named)? {
        let signed_in: bool = match service {
            #[cfg(feature = "ytmusic")]
            Service::YouTubeMusic => ytmusic::signed_in(paths)?,
            #[allow(unreachable_patterns)]
            other => bail!("{} isn't built into this lastwave", other.name()),
        };
        if !signed_in {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Plays a URI or link of a service without the interface.
async fn play(paths: &Paths, input: &str, shuffle: bool) -> Result<()> {
    // Something that isn't any service's goes to the one built in, to say what's wrong with it.
    match link_service(input).or(SERVICES.first().copied()) {
        #[cfg(feature = "ytmusic")]
        Some(Service::YouTubeMusic) => ytmusic::play(paths, input, shuffle).await,
        #[allow(unreachable_patterns)]
        Some(other) => bail!("{} isn't built into this lastwave", other.name()),
        None => bail!("{}", lastwave_tui::no_service(paths)),
    }
}

/// The service of a URI, or of a link to its website; YouTube's own play on YouTube Music.
fn link_service(input: &str) -> Option<Service> {
    let youtube = ["music.youtube.com/", "www.youtube.com/", "youtube.com/", "m.youtube.com/", "youtu.be/"];
    let site = input.strip_prefix("https://").or_else(|| input.strip_prefix("http://"));
    if site.is_some_and(|site| youtube.iter().any(|host| site.starts_with(host))) {
        Some(Service::YouTubeMusic)
    } else {
        Service::of(input)
    }
}

/// What `LASTWAVE_LOG` asks for, with the same syntax as before, such as `info,lastwave_ytmusic=debug`,
/// without EnvFilter's regexes; errors only when it's unset or unreadable. Empty directives, as in
/// a trailing comma, are left out: `Targets` reads one as errors only for everything, so
/// `info,` logged errors only.
fn log_filter(spec: Option<&str>) -> Targets {
    let errors = || Targets::new().with_default(tracing::Level::ERROR);
    let directives: Vec<&str> = spec.unwrap_or_default().split(',').map(str::trim).filter(|d| !d.is_empty()).collect();
    if directives.is_empty() { errors() } else { directives.join(",").parse().unwrap_or_else(|_| errors()) }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn log_filters_leave_out_empty_directives() {
        use tracing::Level;
        let on = |spec, target, level| log_filter(spec).would_enable(target, &level);
        assert!(on(None, "lastwave", Level::ERROR) && !on(None, "lastwave", Level::WARN));
        assert!(on(Some(""), "lastwave", Level::ERROR), "empty is unset");
        assert!(on(Some("info,"), "lastwave", Level::INFO), "a trailing comma keeps info");
        assert!(on(Some(" info , lastwave_ytmusic=debug"), "lastwave_ytmusic", Level::DEBUG));
        assert!(!on(Some("info,lastwave_ytmusic=debug"), "lastwave", Level::DEBUG));
        assert!(on(Some("=not a level"), "lastwave", Level::ERROR), "unreadable is unset");
    }

    #[test]
    fn links_go_to_their_service() {
        assert_eq!(link_service("https://music.youtube.com/watch?v=dQw4w9WgXcQ"), Some(Service::YouTubeMusic));
        assert_eq!(link_service("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), Some(Service::YouTubeMusic));
        assert_eq!(link_service("https://youtu.be/dQw4w9WgXcQ"), Some(Service::YouTubeMusic));
        assert_eq!(link_service("ytmusic:album:MPREb_1"), Some(Service::YouTubeMusic));
        assert_eq!(link_service("https://example.com/"), None);
    }

    #[test]
    fn says_which_services_are_built_in() {
        assert!(version().starts_with(env!("CARGO_PKG_VERSION")));
        assert_eq!(version().contains("ytmusic"), cfg!(feature = "ytmusic"));
        Cli::command().debug_assert();
    }
}
