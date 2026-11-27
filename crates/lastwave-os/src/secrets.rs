//! The system's store for secrets: Keychain on macOS and per-user DPAPI on Windows.

use std::io;

#[cfg(not(windows))]
use crate::os::secrets as backend;
#[cfg(windows)]
use crate::windows::secrets as backend;

/// Whether this system has a store lastwave can keep secrets in.
pub fn available() -> bool {
    backend::AVAILABLE
}

/// The secret saved under `name`, if any.
pub fn get(name: &str) -> io::Result<Option<Vec<u8>>> {
    backend::get(name)
}

/// Saves `secret` under `name`, replacing what was there.
pub fn set(name: &str, secret: &[u8]) -> io::Result<()> {
    backend::set(name, secret)
}

/// Removes the secret saved under `name`; fine when there is none.
pub fn delete(name: &str) -> io::Result<()> {
    backend::delete(name)
}
