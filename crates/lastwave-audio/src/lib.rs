//! mpv as a child process, driven over its JSON IPC.
//!
//! Unix uses an inherited socketpair; Windows uses an asynchronous named pipe and a
//! kill-on-close Job Object. Transport details stay outside the command/queue protocol.

pub mod quality;
mod transport;

use std::{
    collections::HashMap,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc::UnboundedSender, oneshot},
};

/// Waits this long for mpv to answer a command.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// Properties observed, by the ID mpv reports them with.
pub const TIME_POS: u64 = 1;
pub const PAUSE: u64 = 2;
pub const DURATION: u64 = 3;

/// Counts the mpvs started, so the events of one that is gone can be told apart.
static INSTANCES: AtomicU64 = AtomicU64::new(0);

/// Events come with the instance of the mpv that sent them.
pub type Events = UnboundedSender<(u64, MpvEvent)>;

#[derive(Debug, Clone, PartialEq)]
pub enum MpvEvent {
    /// An observed property changed.
    Property { id: u64, data: Value },
    /// A playlist entry starts loading.
    StartFile { entry: u64 },
    /// An entry stopped: `eof`, `stop`, `quit`, `error` or `redirect`.
    EndFile { entry: u64, reason: String, error: Option<String> },
    /// Playback (re)started after loading or seeking.
    PlaybackRestart,
    /// mpv is gone.
    Exited,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

/// Resolves `name` next to the running `lastwave` executable when bundled together, falling
/// back to bare `name` on `PATH`.
pub fn program_path(name: &str) -> std::path::PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    program_path_in(name, exe_dir.as_deref())
}

fn program_path_in(name: &str, dir: Option<&std::path::Path>) -> std::path::PathBuf {
    if let Some(dir) = dir {
        let candidate = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if candidate.is_file() {
            return candidate;
        }
    }
    std::path::PathBuf::from(name)
}

pub struct Mpv {
    /// Which mpv this is, as its events say.
    pub instance: u64,
    child: Child,
    writer: transport::Writer,
    /// Keeps Windows mpv attached to a kill-on-close job for this player's lifetime.
    _process: transport::ProcessGuard,
    pending: Pending,
    next_id: u64,
    /// `loadfile` takes options as its fourth argument since mpv 0.38, as its third before.
    pub legacy_loadfile: bool,
}

impl Mpv {
    /// Used by diagnostic samplers; the child remains owned and supervised here.
    pub fn process_id(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn spawn(args: &[String], events: Events) -> Result<Mpv> {
        let instance = INSTANCES.fetch_add(1, Ordering::Relaxed) + 1;
        let transport = transport::Transport::prepare(instance).context("Can't prepare mpv IPC")?;
        let mut command = Command::new(program_path("mpv"));
        command
            .args([
                "--idle=yes",
                "--no-video",
                // Neither the user's mpv.conf nor scripts like mpv-mpris, which would add a second
                // media player to the system's controls.
                "--no-config",
                "--load-scripts=no",
                // Streams come resolved by yt-dlp. mpv's own yt-dlp hook only plays `ytdl://`
                // URLs, as a fallback; it can't be turned on later, so it is on but kept away
                // from the resolved URLs.
                "--ytdl=yes",
                "--ytdl-format=bestaudio/best",
                // A Lua pattern; mpv's option parser would take `%` for its own quoting.
                "--script-opts=ytdl_hook-exclude=googlevideo",
                "--no-input-terminal",
                "--audio-display=no",
                "--audio-client-name=lastwave",
                // Mixers name the stream by the window title: the song, as `load` sets it,
                // instead of the stream's URL with " - mpv".
                "--title=${media-title}",
                "--prefetch-playlist=yes",
                "--gapless-audio=weak",
                "--keep-open=no",
                "--msg-level=all=error",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        transport.configure(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                bail!("mpv is not installed; LastWave plays audio through it")
            }
            Err(err) => return Err(err).context("Can't start mpv"),
        };
        // mpv only prints errors; the last one explains a failed start.
        let last_error: Arc<Mutex<Option<String>>> = Arc::default();
        if let Some(stderr) = child.stderr.take() {
            let last_error = last_error.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    // Network errors may contain signed stream URLs or authorization data.
                    let _ = line;
                    tracing::warn!("mpv reported an audio or input error");
                    *last_error.lock().unwrap() = Some("mpv reported an audio or input error".into());
                }
            });
        }
        let (reader, writer, process) = match transport.connect(&mut child).await {
            Ok(connection) => connection,
            Err(err) => {
                let _ = child.kill().await;
                let reason = last_error.lock().unwrap().take();
                return Err(err).context(reason.unwrap_or_else(|| "Can't connect to mpv IPC".into()));
            }
        };
        let pending: Pending = Arc::default();
        tokio::spawn(read(reader, pending.clone(), instance, events));
        let mut mpv = Mpv { instance, child, writer, _process: process, pending, next_id: 0, legacy_loadfile: false };
        let version = match mpv.get("mpv-version").await {
            Ok(version) => version,
            Err(err) => {
                let _ = tokio::time::timeout(Duration::from_secs(1), mpv.child.wait()).await;
                let reason = last_error.lock().unwrap().take();
                return Err(err.context(reason.unwrap_or_else(|| "mpv didn't start".into())));
            }
        };
        mpv.legacy_loadfile = version.as_str().is_some_and(older_than_0_38);
        for (id, name) in [(TIME_POS, "time-pos"), (PAUSE, "pause"), (DURATION, "duration")] {
            mpv.command(json!(["observe_property", id, name])).await?;
        }
        Ok(mpv)
    }

    /// Sends a command and waits for its answer.
    pub async fn command(&mut self, command: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut line = serde_json::to_vec(&json!({ "command": command, "request_id": id }))?;
        line.push(b'\n');
        if let Err(err) = self.writer.write_all(&line).await {
            self.pending.lock().unwrap().remove(&id);
            return Err(err).context("mpv is gone");
        }
        match tokio::time::timeout(REPLY_TIMEOUT, rx).await {
            Ok(Ok(result)) => {
                result.with_context(|| format!("mpv command {} failed", command[0].as_str().unwrap_or("unknown")))
            }
            Ok(Err(_)) => bail!("mpv is gone"),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                bail!("mpv didn't answer command {}", command[0].as_str().unwrap_or("unknown"))
            }
        }
    }

    pub async fn get(&mut self, name: &str) -> Result<Value> {
        self.command(json!(["get_property", name])).await
    }

    pub async fn set(&mut self, name: &str, value: Value) -> Result<()> {
        self.command(json!(["set_property", name, value])).await.map(drop)
    }

    /// Loads a URL, replacing what plays or appended to the playlist, maybe starting at
    /// `start` seconds, with `title` for the song. Returns the playlist entry's ID.
    pub async fn load(&mut self, url: &str, append: bool, start: Option<f64>, title: &str) -> Result<u64> {
        self.load_with_headers(url, append, start, title, None, &[]).await
    }

    /// Like [`Mpv::load`], passing an explicit HTTP `User-Agent` and extra request headers
    /// when a stream CDN binds URLs to the client that resolved them.
    pub async fn load_with_headers(
        &mut self,
        url: &str,
        append: bool,
        start: Option<f64>,
        title: &str,
        user_agent: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Result<u64> {
        let mode = if append { "append" } else { "replace" };
        let options = load_options_with_headers(start, title, user_agent, headers);
        let command = if self.legacy_loadfile {
            json!(["loadfile", url, mode, options])
        } else {
            json!(["loadfile", url, mode, -1, options])
        };
        let reply = self.command(command).await?;
        reply["playlist_entry_id"].as_u64().context("mpv didn't say which entry it loaded")
    }

    /// Asks mpv to quit, and makes sure it does.
    pub async fn quit(mut self) {
        let _ = tokio::time::timeout(Duration::from_millis(500), self.command(json!(["quit"]))).await;
        if tokio::time::timeout(Duration::from_secs(1), self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
    }
}

/// The options of a `loadfile`: where to start, and the title mixers and the window show. mpv
/// takes `%<bytes>%` before a value as its quoting, so a title may have commas and `=`.
#[cfg(test)]
fn load_options(start: Option<f64>, title: &str) -> String {
    load_options_with_headers(start, title, None, &[])
}

fn load_options_with_headers(
    start: Option<f64>,
    title: &str,
    user_agent: Option<&str>,
    headers: &[(&str, &str)],
) -> String {
    let mut options = format!("force-media-title=%{}%{title}", title.len());
    if let Some(start) = start.filter(|s| *s > 0.0) {
        options.push_str(&format!(",start={start:.3}"));
    }
    if let Some(ua) = user_agent.filter(|ua| !ua.is_empty() && !ua.chars().any(char::is_control)) {
        options.push_str(&format!(",user-agent=%{}%{ua}", ua.len()));
    }
    let fields: Vec<String> = headers
        .iter()
        .filter(|(k, v)| {
            !k.is_empty() && !v.is_empty() && !k.chars().any(char::is_control) && !v.chars().any(char::is_control)
        })
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();
    if !fields.is_empty() {
        let joined = fields.join(",");
        options.push_str(&format!(",http-header-fields=%{}%{joined}", joined.len()));
    }
    options
}

async fn read(reader: impl AsyncRead + Unpin, pending: Pending, instance: u64, events: Events) {
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(id) = message["request_id"].as_u64().filter(|_| message.get("event").is_none()) {
            if let Some(reply) = pending.lock().unwrap().remove(&id) {
                let result = match message["error"].as_str() {
                    Some("success") => Ok(message.get("data").cloned().unwrap_or(Value::Null)),
                    error => Err(anyhow::anyhow!("{}", error.unwrap_or("no answer"))),
                };
                let _ = reply.send(result);
            }
            continue;
        }
        if let Some(event) = parse_event(&message) {
            let _ = events.send((instance, event));
        }
    }
    pending.lock().unwrap().clear();
    let _ = events.send((instance, MpvEvent::Exited));
}

fn parse_event(message: &Value) -> Option<MpvEvent> {
    let entry = message["playlist_entry_id"].as_u64().unwrap_or(0);
    Some(match message["event"].as_str()? {
        "property-change" => MpvEvent::Property {
            id: message["id"].as_u64()?,
            data: message.get("data").cloned().unwrap_or(Value::Null),
        },
        "start-file" => MpvEvent::StartFile { entry },
        "end-file" => MpvEvent::EndFile {
            entry,
            reason: message["reason"].as_str().unwrap_or_default().to_owned(),
            error: message["file_error"].as_str().map(str::to_owned),
        },
        "playback-restart" => MpvEvent::PlaybackRestart,
        _ => return None,
    })
}

/// Whether an `mpv-version` such as `mpv v0.37.0` or `mpv 0.35.1` is older than 0.38.
fn older_than_0_38(version: &str) -> bool {
    let number = version.split_whitespace().nth(1).unwrap_or_default().trim_start_matches('v');
    let mut parts = number.split(['.', '-', '+']).map(|p| p.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) < (0, 38),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_mpv_takes_options_where() {
        assert!(older_than_0_38("mpv 0.35.1"));
        assert!(older_than_0_38("mpv v0.37.0-dirty"));
        assert!(!older_than_0_38("mpv v0.41.0"));
        assert!(!older_than_0_38("mpv v0.38.0-123-gabcdef"));
        assert!(!older_than_0_38("mpv git-2026"), "builds from git are new");
    }

    #[test]
    fn quotes_the_title_for_mpv() {
        assert_eq!(load_options(None, "Song – Artist"), "force-media-title=%15%Song – Artist");
        assert_eq!(
            load_options(Some(12.5), "A, B=C – D"),
            "force-media-title=%12%A, B=C – D,start=12.500",
            "commas and = stay in the title"
        );
        assert_eq!(load_options(Some(0.0), "x"), "force-media-title=%1%x");
    }

    #[test]
    fn finds_sibling_tool_before_falling_back_to_name() {
        let dir = std::env::temp_dir().join(format!("lastwave-audio-tool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let expected_name = format!("mpv{}", std::env::consts::EXE_SUFFIX);
        let sibling = dir.join(&expected_name);
        std::fs::write(&sibling, b"").unwrap();
        assert_eq!(program_path_in("mpv", Some(&dir)), sibling);
        assert_eq!(program_path_in("yt-dlp", Some(&dir)), std::path::PathBuf::from("yt-dlp"));
        assert_eq!(program_path_in("mpv", None), std::path::PathBuf::from("mpv"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quotes_user_agent_and_headers_with_commas_for_mpv() {
        let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) (KHTML, like Gecko)";
        let headers = [("Origin", "https://www.youtube.com"), ("Referer", "https://www.youtube.com/")];
        let opts = load_options_with_headers(Some(3.0), "Song", Some(ua), &headers);
        assert!(opts.contains(&format!("user-agent=%{}%{ua}", ua.len())), "{opts}");
        assert!(opts.contains("http-header-fields=%"), "{opts}");
        assert!(opts.contains("Origin: https://www.youtube.com"), "{opts}");
        assert!(opts.contains("Referer: https://www.youtube.com/"), "{opts}");
    }

    #[test]
    fn parses_mpv_events() {
        let event =
            json!({ "event": "end-file", "reason": "error", "playlist_entry_id": 3, "file_error": "loading failed" });
        assert_eq!(
            parse_event(&event),
            Some(MpvEvent::EndFile { entry: 3, reason: "error".into(), error: Some("loading failed".into()) })
        );
        let event = json!({ "event": "property-change", "id": 1, "name": "time-pos", "data": 1.5 });
        assert_eq!(parse_event(&event), Some(MpvEvent::Property { id: 1, data: json!(1.5) }));
        assert_eq!(parse_event(&json!({ "event": "audio-reconfig" })), None);
    }

    #[cfg(windows)]
    async fn real_mpv() -> Option<Mpv> {
        let (events, _) = tokio::sync::mpsc::unbounded_channel();
        match Mpv::spawn(&["--ao=null".into()], events).await {
            Ok(mpv) => Some(mpv),
            Err(err) if format!("{err:#}").contains("not installed") => {
                assert!(std::env::var_os("LASTWAVE_REQUIRE_MPV").is_none(), "{err:#}");
                eprintln!("skipped: {err:#}");
                None
            }
            Err(err) => panic!("{err:#}"),
        }
    }

    #[cfg(windows)]
    fn process_handle(pid: u32) -> std::os::windows::io::OwnedHandle {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        // SAFETY: request only wait access to the known test child's process ID.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
        // SAFETY: successful OpenProcess returned a newly owned handle.
        unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle) }
    }

    #[cfg(windows)]
    async fn assert_process_exits(process: &std::os::windows::io::OwnedHandle) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                // SAFETY: this test owns a process handle with SYNCHRONIZE access.
                if unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } == WAIT_OBJECT_0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("mpv was left running");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_mpv_roundtrip_and_drop_leave_no_process() {
        let Some(mut mpv) = real_mpv().await else { return };
        let process = process_handle(mpv.child.id().unwrap());
        assert!(mpv.get("mpv-version").await.unwrap().as_str().unwrap().starts_with("mpv "));
        mpv.set("pause", json!(true)).await.unwrap();
        assert_eq!(mpv.get("pause").await.unwrap(), json!(true));
        mpv.set("pause", json!(false)).await.unwrap();
        assert_eq!(mpv.get("pause").await.unwrap(), json!(false));
        drop(mpv);
        assert_process_exits(&process).await;
    }

    /// Runs in a separate test process only when invoked by the parent-crash test.
    #[cfg(windows)]
    #[tokio::test]
    async fn windows_job_parent_helper() {
        let Some(path) = std::env::var_os("LASTWAVE_TEST_MPV_PARENT_PID_FILE") else { return };
        let mpv = real_mpv().await.expect("parent test already checked mpv");
        std::fs::write(path, mpv.child.id().unwrap().to_string()).unwrap();
        std::future::pending::<()>().await;
        drop(mpv);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_forced_parent_exit_leaves_no_mpv() {
        // Prove this host can start mpv before creating the disposable parent.
        let Some(mpv) = real_mpv().await else { return };
        mpv.quit().await;
        let root = std::env::temp_dir().join(format!(
            "lastwave-mpv-parent-{}-{:032x}",
            std::process::id(),
            rand::random::<u128>()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("mpv.pid");
        let mut parent = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::windows_job_parent_helper", "--nocapture"])
            .env("LASTWAVE_TEST_MPV_PARENT_PID_FILE", &path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let pid = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let Ok(text) = std::fs::read_to_string(&path)
                    && let Ok(pid) = text.parse::<u32>()
                {
                    break pid;
                }
                assert!(parent.try_wait().unwrap().is_none(), "helper exited before reporting mpv");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("helper did not start mpv");
        let process = process_handle(pid);
        // TerminateProcess bypasses the helper's Rust destructors and mpv.quit().
        parent.kill().await.unwrap();
        assert_process_exits(&process).await;
        std::fs::remove_dir_all(root).unwrap();
    }
}
