//! Platform IPC and mpv lifetime management.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(super) use unix::{ProcessGuard, Transport, Writer};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::{ProcessGuard, Transport, Writer};

#[cfg(not(any(unix, windows)))]
compile_error!("mpv transport requires Unix or Windows");
