use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Error;
use crate::util::{is_numeric_id, is_symlink};

pub(crate) fn sanitize_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        match ch {
            '/' => out.push('-'),
            ':' | '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        "unnamed".to_string()
    } else {
        out
    }
}

pub(crate) fn archive_stem(name: &str) -> String {
    let sanitized = sanitize_name(name).replace(' ', "_");
    let filtered: String = sanitized
        .chars()
        .filter(|ch| ch.is_alphanumeric() || "_.()-".contains(*ch))
        .collect();
    if filtered.is_empty() {
        "prefix".to_string()
    } else {
        filtered
    }
}

pub(crate) fn list_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| !name.starts_with('.'))
                .unwrap_or(true)
        })
        .collect();
    paths.sort();
    paths
}

pub(crate) fn is_managed_link(link: &Path, compat: &Path) -> bool {
    if !is_symlink(link) {
        return false;
    }
    let Ok(target) = fs::read_link(link) else {
        return false;
    };
    let Some(base) = target.file_name() else {
        return false;
    };
    let base = base.to_string_lossy();
    if !is_numeric_id(&base) {
        return false;
    }
    target == compat.join(base.as_ref())
}

fn exists_or_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok() && (path.exists() || is_symlink(path))
}

pub(crate) fn remove_managed_links_to(
    link_dir: &Path,
    compat: &Path,
    id: &str,
) -> Result<(), Error> {
    if !link_dir.is_dir() {
        return Ok(());
    }
    let expected = compat.join(id);
    for entry in list_entries(link_dir) {
        if !is_symlink(&entry) {
            continue;
        }
        let Ok(target) = fs::read_link(&entry) else {
            continue;
        };
        if target != expected {
            continue;
        }
        if is_managed_link(&entry, compat) {
            fs::remove_file(&entry)
                .map_err(|_| Error::new(format!("could not remove symlink {}", entry.display())))?;
        }
    }
    Ok(())
}

pub(crate) fn place_link(
    link_dir: &Path,
    compat: &Path,
    id: &str,
    name: &str,
) -> Result<Vec<String>, Error> {
    let safe = sanitize_name(name);
    let mut dest = link_dir.join(&safe);
    let mut warnings = Vec::new();
    if exists_or_link(&dest) {
        if is_managed_link(&dest, compat) {
            if let Ok(target) = fs::read_link(&dest) {
                let existing = target
                    .file_name()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if existing != id {
                    dest = link_dir.join(format!("{safe} ({id})"));
                }
            }
        } else {
            warnings.push(format!("leaving {} in place", dest.display()));
            dest = link_dir.join(format!("{safe} ({id})"));
        }
    }
    if exists_or_link(&dest) {
        if is_managed_link(&dest, compat) {
            fs::remove_file(&dest)
                .map_err(|_| Error::new(format!("could not replace symlink {}", dest.display())))?;
        } else {
            warnings.push(format!(
                "skipping symlink for {id}; {} is not a managed symlink",
                dest.display()
            ));
            return Ok(warnings);
        }
    }
    std::os::unix::fs::symlink(compat.join(id), &dest)
        .map_err(|_| Error::new(format!("could not create symlink {}", dest.display())))?;
    Ok(warnings)
}

pub(crate) fn prune(
    link_dir: &Path,
    compat: &Path,
    mut name_of: impl FnMut(&str) -> String,
) -> Result<Vec<PathBuf>, Error> {
    let mut removed = Vec::new();
    if !link_dir.is_dir() {
        return Ok(removed);
    }
    for entry in list_entries(link_dir) {
        if !is_symlink(&entry) || !is_managed_link(&entry, compat) {
            continue;
        }
        let Ok(target) = fs::read_link(&entry) else {
            continue;
        };
        let id = target
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default();
        let base = entry
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut keep = false;
        if is_numeric_id(&id) && compat.join(&id).is_dir() {
            let safe = sanitize_name(&name_of(&id));
            if base == safe || base == format!("{safe} ({id})") {
                keep = true;
            }
        }
        if !keep {
            fs::remove_file(&entry)
                .map_err(|_| Error::new(format!("could not remove symlink {}", entry.display())))?;
            removed.push(entry);
        }
    }
    Ok(removed)
}

pub(crate) fn symlink_counts(link_dir: &Path, compat: &Path) -> Option<(u64, u64)> {
    if !link_dir.is_dir() {
        return None;
    }
    let mut managed = 0u64;
    let mut other = 0u64;
    for entry in list_entries(link_dir) {
        if is_symlink(&entry) && is_managed_link(&entry, compat) {
            managed += 1;
        } else if entry.exists() || is_symlink(&entry) {
            other += 1;
        }
    }
    Some((managed, other))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_stem_replaces_spaces() {
        assert_eq!(archive_stem("Test Game"), "Test_Game");
        assert_eq!(sanitize_name("A:B/C"), "AB-C");
    }
}
