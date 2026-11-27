use std::{
    io,
    os::{fd::AsRawFd, unix::net::UnixStream as StdStream},
};

use tokio::{
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
    process::{Child, Command},
};

pub(in super::super) type Writer = OwnedWriteHalf;
pub(in super::super) type ProcessGuard = ();

pub(in super::super) struct Transport {
    ours: StdStream,
    theirs: StdStream,
}

impl Transport {
    pub fn prepare(_instance: u64) -> io::Result<Self> {
        let (ours, theirs) = StdStream::pair()?;
        Ok(Self { ours, theirs })
    }

    pub fn configure(&self, command: &mut Command) {
        let fd = self.theirs.as_raw_fd();
        command.arg(format!("--input-ipc-client=fd://{fd}"));
        // SAFETY: fcntl is async-signal-safe and the descriptor remains owned by `self`
        // until the parent has spawned mpv. Only the child's copy becomes inheritable.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    pub async fn connect(self, _child: &mut Child) -> io::Result<(OwnedReadHalf, Writer, ProcessGuard)> {
        drop(self.theirs);
        self.ours.set_nonblocking(true)?;
        let (reader, writer) = UnixStream::from_std(self.ours)?.into_split();
        Ok((reader, writer, ()))
    }
}
