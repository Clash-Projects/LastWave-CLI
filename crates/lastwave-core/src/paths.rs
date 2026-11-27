use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use etcetera::BaseStrategy;

const APP: &str = "lastwave";

/// Where lastwave keeps its files: the XDG layout, on macOS as well.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// Sign-ins go to protected OS storage instead of plaintext files (`credentials = "keychain"`).
    pub keychain: bool,
}

impl Paths {
    pub fn resolve() -> Result<Self> {
        let base = etcetera::choose_base_strategy().context("Home directory not found")?;
        Ok(Self {
            config: base.config_dir().join(APP),
            data: base.data_dir().join(APP),
            cache: base.cache_dir().join(APP),
            keychain: cfg!(windows),
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The YouTube Music sign-in: youtube.com's cookies, borrowed from a browser, as a
    /// `cookies.txt`.
    pub fn ytmusic_cookies(&self) -> Secret {
        self.secret("ytmusic-cookies", self.data.join("ytmusic").join("cookies.txt"))
    }

    fn secret(&self, name: &'static str, file: PathBuf) -> Secret {
        if self.keychain { Secret::Keychain { name, file } } else { Secret::File(file) }
    }

    /// Open view, selection and last track, restored on the next start.
    pub fn state_file(&self) -> PathBuf {
        self.data.join("state.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.cache.join("lastwave.log")
    }

    /// When lastwave last asked GitHub for a new release, and the answer.
    pub fn update_check(&self) -> PathBuf {
        self.cache.join("update-check.json")
    }
}

/// Where a sign-in is kept.
#[derive(Debug, Clone)]
pub enum Secret {
    /// A file only the user can read.
    File(PathBuf),
    /// The system's keychain, under `name`. A `file` from before moves over when read.
    Keychain { name: &'static str, file: PathBuf },
}

impl Secret {
    pub fn read(&self) -> Result<Option<Vec<u8>>> {
        match self {
            Secret::File(path) => read_file(path),
            Secret::Keychain { name, file } => {
                // A file wins: it was written by a login, or before the switch to the keychain.
                if let Some(bytes) = read_file(file)? {
                    lastwave_os::secrets::set(name, &bytes).context("Saving to the keychain failed")?;
                    fs::remove_file(file).with_context(|| format!("{} can't be removed", file.display()))?;
                    return Ok(Some(bytes));
                }
                lastwave_os::secrets::get(name).context("Reading from the keychain failed")
            }
        }
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        match self {
            Secret::File(path) => {
                write_private(path, bytes).with_context(|| format!("{} is not writable", path.display()))
            }
            Secret::Keychain { name, file } => {
                lastwave_os::secrets::set(name, bytes).context("Saving to the keychain failed")?;
                // An older plaintext login must never overwrite the newly saved protected value.
                match fs::remove_file(file) {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                    Err(err) => Err(err).context("Removing the previous plaintext sign-in failed"),
                }
            }
        }
    }

    /// Forgets the secret wherever it is kept, a file from before the keychain included; fine
    /// when there is none.
    pub fn delete(&self) -> Result<()> {
        let file = self.file();
        match fs::remove_file(file) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).with_context(|| format!("{} can't be removed", file.display())),
        }
        if let Secret::Keychain { name, .. } = self {
            lastwave_os::secrets::delete(name).context("Removing it from the keychain failed")?;
        }
        Ok(())
    }

    /// The file the secret is kept in, or was before it moved to the keychain.
    pub fn file(&self) -> &Path {
        match self {
            Secret::File(path) | Secret::Keychain { file: path, .. } => path,
        }
    }
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("{} is not readable", path.display())),
    }
}

/// Writes a file only the current user can read, creating parent directories as needed.
pub fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lastwave-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keeps_a_secret_in_a_private_file() {
        let dir = scratch("secret");
        let secret = Secret::File(dir.join("token.json"));
        assert_eq!(secret.read().unwrap(), None);
        secret.write(b"{}").unwrap();
        assert_eq!(secret.read().unwrap().as_deref(), Some(&b"{}"[..]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("token.json")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        secret.delete().unwrap();
        assert_eq!(secret.read().unwrap(), None);
        secret.delete().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn tightens_permissions_when_replacing_an_existing_secret() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("secret-permissions");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cookies.txt");
        fs::write(&path, b"old fixture").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"new fixture").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_new_protected_login_replaces_stale_plaintext() {
        let dir = scratch("dpapi-replace");
        let name: &'static str = format!("test-{}-replace", std::process::id()).leak();
        let file = dir.join("cookies.txt");
        let secret = Secret::Keychain { name, file: file.clone() };
        write_private(&file, b"stale synthetic login").unwrap();
        secret.write(b"fresh synthetic login").unwrap();
        assert!(!file.exists());
        let read = secret.read().unwrap();
        secret.delete().unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(read.as_deref(), Some(b"fresh synthetic login".as_slice()));
    }

    #[cfg(windows)]
    #[test]
    fn migrates_a_plaintext_secret_into_native_windows_protection() {
        let dir = scratch("dpapi-migration");
        let name: &'static str = format!("test-{}-migration", std::process::id()).leak();
        let file = dir.join("cookies.txt");
        let secret = Secret::Keychain { name, file: file.clone() };
        struct Cleanup(Secret, PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.delete();
                let _ = fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(secret.clone(), dir);
        write_private(&file, b"synthetic migration fixture").unwrap();
        assert!(secret.read().unwrap().as_deref() == Some(b"synthetic migration fixture".as_slice()));
        assert!(!file.exists(), "plaintext is removed only after native storage succeeds");
        assert!(lastwave_os::secrets::get(name).unwrap().as_deref() == Some(b"synthetic migration fixture".as_slice()));
        secret.delete().unwrap();
        assert!(secret.read().unwrap().is_none());
    }

    /// Writes to the login keychain: run it by hand with
    /// `cargo test -p lastwave-core -- --ignored`.
    #[test]
    #[ignore = "uses the login keychain"]
    fn moves_a_file_into_the_keychain() {
        let dir = scratch("keychain");
        let name: &'static str = format!("test-{}", std::process::id()).leak();
        let file = dir.join("token.json");
        write_private(&file, b"from a file").unwrap();
        let secret = Secret::Keychain { name, file: file.clone() };
        assert_eq!(secret.read().unwrap().as_deref(), Some(&b"from a file"[..]));
        assert!(!file.exists(), "the file is gone once in the keychain");
        assert_eq!(lastwave_os::secrets::get(name).unwrap().as_deref(), Some(&b"from a file"[..]));
        secret.write(b"updated").unwrap();
        assert_eq!(secret.read().unwrap().as_deref(), Some(&b"updated"[..]));
        lastwave_os::secrets::delete(name).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
