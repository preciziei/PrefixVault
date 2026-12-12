use std::path::{Path, PathBuf};

use crate::error::Error;
use crate::util::{home_dir, normalize_path, portable_realpath};
use crate::vdf::library_paths;

#[derive(Debug, Clone)]
pub struct LibraryRow {
    pub prefixes: u64,
    pub path: PathBuf,
}

pub(crate) fn base_candidates() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    const RELS: &[&str] = &[
        ".steam/steam/steamapps/compatdata",
        ".steam/root/steamapps/compatdata",
        ".local/share/Steam/steamapps/compatdata",
        ".steam/debian-installation/steamapps/compatdata",
        "snap/steam/common/.steam/steam/steamapps/compatdata",
        "snap/steam/common/.local/share/Steam/steamapps/compatdata",
        ".var/app/com.valvesoftware.Steam/data/Steam/steamapps/compatdata",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/compatdata",
        "Library/Application Support/Steam/steamapps/compatdata",
    ];
    RELS.iter().map(|rel| home.join(rel)).collect()
}

pub(crate) fn discover_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for base in base_candidates() {
        add_candidate(&mut out, &base);
        if let Some(steamapps) = base.parent() {
            let vdf = steamapps.join("libraryfolders.vdf");
            if let Some(text) = crate::util::read_text(&vdf) {
                for path in library_paths(&text) {
                    add_candidate(&mut out, &PathBuf::from(path).join("steamapps/compatdata"));
                }
            }
        }
    }
    out
}

fn add_candidate(out: &mut Vec<PathBuf>, raw: &Path) {
    let raw = normalize_path(raw);
    if raw.as_os_str().is_empty() {
        return;
    }
    let key = if raw.is_dir() || raw.exists() {
        portable_realpath(&raw).unwrap_or(raw)
    } else {
        raw
    };
    if !out.iter().any(|path| path == &key) {
        out.push(key);
    }
}

pub fn library_rows() -> Result<Vec<LibraryRow>, Error> {
    let candidates = discover_candidates();
    if !candidates.iter().any(|path| path.is_dir()) {
        return Err(Error::new(
            "could not find a Steam compatdata directory. Pass --dir or set STEAMCOMPAT_DIR.",
        ));
    }
    Ok(candidates
        .into_iter()
        .map(|path| LibraryRow {
            prefixes: crate::prefix::list_app_ids(&path).len() as u64,
            path,
        })
        .collect())
}

pub(crate) fn select_one(chosen: &Path) -> Result<PathBuf, ()> {
    if !chosen.is_dir() {
        return Err(());
    }
    let resolved = portable_realpath(chosen).ok_or(())?;
    if !crate::util::usable_compat(&resolved) {
        return Err(());
    }
    Ok(resolved)
}

/// `--dir` wins over `STEAMCOMPAT_DIR`. Without either, every existing candidate is used.
pub(crate) fn select_libraries(
    candidates: &[PathBuf],
    dir_flag: Option<&Path>,
) -> Result<Vec<PathBuf>, Error> {
    if let Some(chosen) = dir_flag {
        return select_one(chosen).map(|path| vec![path]).map_err(|()| {
            Error::new(format!(
                "compatdata directory not found: {}",
                chosen.display()
            ))
        });
    }
    if let Some(chosen) = crate::util::env_compat_dir() {
        return select_one(&chosen).map(|path| vec![path]).map_err(|()| {
            Error::new(format!(
                "compatdata directory not found: {}",
                chosen.display()
            ))
        });
    }
    let existing: Vec<PathBuf> = candidates
        .iter()
        .filter(|path| path.is_dir())
        .cloned()
        .collect();
    if existing.is_empty() {
        return Err(Error::new(
            "could not find a Steam compatdata directory. Pass --dir or set STEAMCOMPAT_DIR.",
        ));
    }
    Ok(existing)
}
