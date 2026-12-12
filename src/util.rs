use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::Error;

pub(crate) fn nonempty_var(key: &str) -> Option<String> {
    let value = std::env::var(key).ok()?;
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        None
    } else {
        Some(PathBuf::from(home))
    }
}

pub fn missing_compat_message() -> &'static str {
    "could not find a Steam compatdata directory. Pass --dir or set PREFIXVAULT_DIR."
}

pub(crate) fn env_compat_dir() -> Option<PathBuf> {
    env_compat_setting().map(|(_, path)| path)
}

pub(crate) fn env_compat_setting() -> Option<(&'static str, PathBuf)> {
    for key in ["PREFIXVAULT_DIR", "STEAMCOMPAT_DIR"] {
        if let Some(value) = std::env::var_os(key) {
            if !value.is_empty() {
                return Some((key, PathBuf::from(value)));
            }
        }
    }
    None
}

/// Strip trailing slashes (except `/`) and collapse repeated slashes.
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    let mut text = text.to_string();
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    let mut out = String::with_capacity(text.len());
    let mut prev_slash = false;
    for ch in text.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            prev_slash = false;
            out.push(ch);
        }
    }
    PathBuf::from(out)
}

pub(crate) fn portable_realpath(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return fs::canonicalize(path).ok();
    }
    if path.exists() {
        let parent = path.parent()?;
        let base = path.file_name()?;
        return Some(fs::canonicalize(parent).ok()?.join(base));
    }
    None
}

pub(crate) fn is_numeric_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

/// Numeric ordering for App ID strings, including values that do not fit in `u64`.
pub fn cmp_numeric_id(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    let a = if a.is_empty() { "0" } else { a };
    let b = if b.is_empty() { "0" } else { b };
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

pub(crate) fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
}

/// A compatdata directory whose parent is a real steamapps directory.
pub(crate) fn usable_compat(path: &Path) -> bool {
    matches!(
        path.parent(),
        Some(parent) if parent != Path::new("/") && !parent.as_os_str().is_empty()
    )
}

pub(crate) fn read_text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn steamapps_of(compat: &Path) -> Option<PathBuf> {
    let parent = compat.parent()?;
    Some(if parent.is_dir() || parent.exists() {
        portable_realpath(parent).unwrap_or_else(|| normalize_path(parent))
    } else {
        normalize_path(parent)
    })
}

pub(crate) fn link_dir_of(compat: &Path) -> Option<PathBuf> {
    Some(steamapps_of(compat)?.join("compatdata_named"))
}

fn command_exists(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(bin);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                    return true;
                }
            }
        }
        #[cfg(not(unix))]
        {
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

pub fn open_in_file_manager(path: &Path) -> Result<(), Error> {
    if std::env::var_os("FLATPAK_ID").is_some() {
        return run_opener(path, "flatpak-spawn", &["--host", "xdg-open"]);
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    run_opener(path, opener, &[])
}

fn run_opener(path: &Path, program: &str, prefix: &[&str]) -> Result<(), Error> {
    if !command_exists(program) {
        return Err(Error::new(format!(
            "cannot open {}: {program} not found",
            path.display()
        )));
    }
    let status = Command::new(program)
        .args(prefix)
        .arg(path)
        .status()
        .map_err(|_| Error::new(format!("could not open {}", path.display())))?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::new(format!("could not open {}", path.display())))
    }
}

pub(crate) fn dir_is_writable(dir: &Path) -> bool {
    let Ok(meta) = fs::metadata(dir) else {
        return false;
    };
    if !meta.is_dir() {
        return false;
    }
    let Ok(c_path) = CString::new(std::os::unix::ffi::OsStrExt::as_bytes(dir.as_os_str())) else {
        return false;
    };
    // SAFETY: `c_path` is a NUL-terminated path and `access` only reads it.
    unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
}
