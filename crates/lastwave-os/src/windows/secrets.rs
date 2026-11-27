//! Per-user DPAPI protection for sign-ins, encrypted before they touch disk.

use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};

use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
};

pub const AVAILABLE: bool = true;
const ENTROPY: &[u8] = b"LastWave CLI protected sign-ins v1";
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub fn get(name: &str) -> io::Result<Option<Vec<u8>>> {
    let path = path(name)?;
    let protected = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    transform(&protected, false).map(Some)
}

pub fn set(name: &str, secret: &[u8]) -> io::Result<()> {
    let path = path(name)?;
    // The only bytes passed to the filesystem have already been protected for this user.
    let protected = transform(secret, true)?;
    write_protected(&path, &protected)
}

pub fn delete(name: &str) -> io::Result<()> {
    match fs::remove_file(path(name)?) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn path(name: &str) -> io::Result<PathBuf> {
    if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid secret name"));
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is unavailable"))?;
    let local = PathBuf::from(local);
    if !local.is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "LOCALAPPDATA must be an absolute path"));
    }
    Ok(local.join("lastwave").join("secrets").join(format!("{name}.dpapi")))
}

fn transform(bytes: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let len =
        u32::try_from(bytes.len()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "secret is too large"))?;
    let input = CRYPT_INTEGER_BLOB { cbData: len, pbData: bytes.as_ptr().cast_mut() };
    let entropy = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
    // SAFETY: input and entropy point to immutable buffers for the duration of the call;
    // DPAPI allocates output. No machine-scope flag is used: only this user's login can decrypt.
    let success = unsafe {
        if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    let copied = if output.cbData == 0 {
        Vec::new()
    } else {
        // SAFETY: a successful DPAPI call supplies cbData initialized bytes in pbData.
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() }
    };
    if !output.pbData.is_null() {
        if !protect {
            // SAFETY: this is the writable DPAPI allocation copied above; clear it before freeing.
            unsafe { ptr::write_bytes(output.pbData, 0, output.cbData as usize) };
        }
        // SAFETY: DPAPI explicitly requires LocalFree for its output allocation.
        unsafe { LocalFree(output.pbData.cast()) };
    }
    Ok(copied)
}

fn write_protected(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "secret has no directory"))?;
    fs::create_dir_all(parent)?;
    for _ in 0..16 {
        let temp =
            parent.join(format!(".secret-{}-{}.tmp", std::process::id(), NEXT_TEMP.fetch_add(1, Ordering::Relaxed)));
        let mut file = match fs::OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            let from: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
            let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            // SAFETY: both UTF-16 buffers are NUL-terminated and live until the call returns.
            if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })();
        let _ = fs::remove_file(&temp);
        return result;
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "couldn't allocate a protected secret file"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_dpapi_roundtrip_updates_and_removes_a_large_secret() {
        let name = format!("test-{}-{}", std::process::id(), NEXT_TEMP.fetch_add(1, Ordering::Relaxed));
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = delete(&self.0);
            }
        }
        let _cleanup = Cleanup(name.clone());
        assert!(get(&name).unwrap().is_none());
        // Browser cookie jars can exceed Credential Manager's generic credential limit.
        let secret = vec![0xa7; 16 * 1024];
        set(&name, &secret).unwrap();
        let stored = fs::read(path(&name).unwrap()).unwrap();
        assert!(!stored.windows(32).any(|part| part == &secret[..32]), "the saved blob contains no plaintext run");
        assert!(get(&name).unwrap().as_deref() == Some(secret.as_slice()), "native decrypt restores the secret");
        set(&name, b"replacement").unwrap();
        assert!(get(&name).unwrap().as_deref() == Some(b"replacement".as_slice()));
        delete(&name).unwrap();
        delete(&name).unwrap();
        assert!(get(&name).unwrap().is_none());
    }

    #[test]
    fn rejects_names_that_could_escape_the_secret_directory() {
        for name in ["", "..", "../cookies", "a\\b", "C:token", "a.txt"] {
            assert_eq!(path(name).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
    }
}
