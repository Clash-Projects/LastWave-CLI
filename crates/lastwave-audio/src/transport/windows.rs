use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};

use tokio::{
    io::{ReadHalf, WriteHalf},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    process::{Child, Command},
    time::{Instant, sleep},
};
use windows_sys::Win32::{
    Foundation::ERROR_PIPE_BUSY,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Threading::CREATE_NO_WINDOW,
    },
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_INTERVAL: Duration = Duration::from_millis(20);

pub(in super::super) type Writer = WriteHalf<NamedPipeClient>;

/// The non-inheritable handle is deliberately owned by the parent, never by mpv.
/// Windows closes it on normal drop, abrupt exit, and forced parent termination.
pub(in super::super) struct ProcessGuard(OwnedHandle);

impl ProcessGuard {
    fn new() -> io::Result<Self> {
        // SAFETY: null security/name arguments create a new unnamed, non-inheritable job.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful CreateJobObjectW returned a newly owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: zero initialization is valid for this plain Windows information struct.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: pointer/length refer to a live correctly sized information struct.
        let success = unsafe {
            SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        };
        if success == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }

    fn attach(&self, child: &Child) -> io::Result<()> {
        let process = child.raw_handle().ok_or_else(|| io::Error::other("mpv exited before job assignment"))?;
        // SAFETY: both handles remain owned/live across this call. Refuse playback if
        // Windows disallows assignment, including an incompatible enclosing job.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub(in super::super) struct Transport {
    endpoint: String,
    process: ProcessGuard,
}

impl Transport {
    pub fn prepare(instance: u64) -> io::Result<Self> {
        // Besides preventing collisions, a random suffix makes this local control pipe
        // difficult to preempt. No endpoint or process handle is persisted.
        let endpoint = format!(r"\\.\pipe\lastwave-{}-{instance}-{:032x}", std::process::id(), rand::random::<u128>());
        Ok(Self { endpoint, process: ProcessGuard::new()? })
    }

    pub fn configure(&self, command: &mut Command) {
        command.arg(format!("--input-ipc-server={}", self.endpoint)).creation_flags(CREATE_NO_WINDOW);
    }

    pub async fn connect(self, child: &mut Child) -> io::Result<(ReadHalf<NamedPipeClient>, Writer, ProcessGuard)> {
        // Attach before the first await, while the child handle still has kill_on_drop.
        // Any assignment or connection failure drops the job and kills/reaps the child.
        self.process.attach(child)?;
        let stream = open_pipe(&self.endpoint, CONNECT_TIMEOUT, || match child.try_wait()? {
            Some(status) => Err(io::Error::other(format!("mpv exited during startup ({status})"))),
            None => Ok(()),
        })
        .await?;
        let (reader, writer) = tokio::io::split(stream);
        Ok((reader, writer, self.process))
    }
}

async fn open_pipe(
    endpoint: &str,
    timeout: Duration,
    mut check_child: impl FnMut() -> io::Result<()>,
) -> io::Result<NamedPipeClient> {
    let deadline = Instant::now() + timeout;
    loop {
        match ClientOptions::new().open(endpoint) {
            Ok(stream) => return Ok(stream),
            Err(err) if err.kind() == io::ErrorKind::NotFound || err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                check_child()?;
                if Instant::now() >= deadline {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "mpv did not open its IPC pipe"));
                }
                sleep(RETRY_INTERVAL).await;
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::windows::named_pipe::ServerOptions,
    };

    #[tokio::test]
    async fn named_pipe_reads_and_writes_concurrently() {
        let transport = Transport::prepare(1).unwrap();
        let mut server = ServerOptions::new().first_pipe_instance(true).create(&transport.endpoint).unwrap();
        let client = open_pipe(&transport.endpoint, Duration::from_secs(1), || Ok(())).await.unwrap();
        server.connect().await.unwrap();
        let (mut reader, mut writer) = tokio::io::split(client);
        let exchange = async {
            let write = writer.write_all(b"request\n");
            let read = async {
                let mut response = [0; 6];
                reader.read_exact(&mut response).await.unwrap();
                response
            };
            let service = async {
                let mut request = [0; 8];
                server.read_exact(&mut request).await.unwrap();
                assert_eq!(&request, b"request\n");
                server.write_all(b"reply\n").await.unwrap();
            };
            let (sent, response, ()) = tokio::join!(write, read, service);
            sent.unwrap();
            assert_eq!(&response, b"reply\n");
        };
        tokio::time::timeout(Duration::from_secs(2), exchange).await.unwrap();
    }

    #[tokio::test]
    async fn absent_pipe_times_out_and_child_failure_stops_retries() {
        let transport = Transport::prepare(2).unwrap();
        let error = open_pipe(&transport.endpoint, Duration::from_millis(40), || Ok(())).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let error =
            open_pipe(&transport.endpoint, Duration::from_secs(1), || Err(io::Error::other("child already exited")))
                .await
                .unwrap_err();
        assert_eq!(error.to_string(), "child already exited");
    }
}
