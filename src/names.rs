use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::error::Error;

pub(crate) const CACHE_MAX_AGE: i64 = 604_800;
const STORE_URL: &str = "https://store.steampowered.com/api/appdetails?appids=";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CacheHit {
    pub name: String,
    pub fresh: bool,
}

#[derive(Debug)]
pub enum CacheClear {
    Removed(PathBuf),
    Missing(PathBuf),
}

pub fn is_nonsteam_id(id: &str) -> bool {
    match id.parse::<u128>() {
        Ok(value) => value > 2_000_000_000,
        Err(_) => false,
    }
}

pub fn fallback_name(id: &str) -> String {
    if id == "0" {
        "Steam Shared Prefix".to_string()
    } else if is_nonsteam_id(id) {
        "Non-Steam Shortcut".to_string()
    } else {
        "Unknown App".to_string()
    }
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn cache_file() -> Result<PathBuf, Error> {
    let path = names_cache_path("prefixvault")?;
    let legacy = names_cache_path("steamcompat")?;
    migrate_names_cache(&path, &legacy);
    Ok(path)
}

fn names_cache_path(app: &str) -> Result<PathBuf, Error> {
    let rel = format!("{app}/names.tsv");
    if let Some(root) = crate::util::nonempty_var("XDG_CACHE_HOME") {
        return Ok(PathBuf::from(root).join(rel));
    }
    if let Some(home) = crate::util::home_dir() {
        return Ok(home.join(".cache").join(rel));
    }
    Err(Error::new(
        "cannot locate a cache directory; set HOME or XDG_CACHE_HOME",
    ))
}

/// Copy the steamcompat name cache the first time PrefixVault looks for its own.
pub(crate) fn migrate_names_cache(path: &Path, legacy: &Path) {
    if path.is_file() || !legacy.is_file() {
        return;
    }
    if let Some(dir) = path.parent() {
        if fs::create_dir_all(dir).is_err() {
            return;
        }
    }
    let _ = fs::copy(legacy, path);
}

pub(crate) fn lookup_in_text(text: &str, id: &str, now: u64) -> Option<CacheHit> {
    for line in text.lines() {
        if !line.contains('\t') {
            continue;
        }
        let (first, rest) = line.split_once('\t')?;
        if first != id {
            continue;
        }
        if let Some((ts, name)) = rest.split_once('\t') {
            if is_ten_digits(ts) {
                if name.is_empty() {
                    return None;
                }
                return Some(CacheHit {
                    name: name.to_string(),
                    fresh: is_fresh(ts, now),
                });
            }
        }
        if rest.is_empty() {
            return None;
        }
        return Some(CacheHit {
            name: rest.to_string(),
            fresh: false,
        });
    }
    None
}

pub(crate) fn cache_hit(id: &str) -> Option<CacheHit> {
    let file = cache_file().ok()?;
    let text = fs::read_to_string(file).ok()?;
    lookup_in_text(&text, id, unix_now())
}

pub(crate) fn cache_put(id: &str, name: &str) -> Result<(), ()> {
    let name: String = name
        .chars()
        .filter(|ch| *ch != '\t' && *ch != '\r' && *ch != '\n')
        .collect();
    if id.is_empty() || name.is_empty() {
        return Err(());
    }
    let file = cache_file().map_err(|_| ())?;
    let dir = file.parent().ok_or(())?;
    fs::create_dir_all(dir).map_err(|_| ())?;
    let mut kept = String::new();
    if let Ok(text) = fs::read_to_string(&file) {
        for line in text.split_inclusive('\n') {
            let body = line.trim_end_matches(['\n', '\r']);
            let first = body.split('\t').next().unwrap_or("");
            if first != id {
                kept.push_str(line);
                if !line.ends_with('\n') {
                    kept.push('\n');
                }
            }
        }
    }
    let now = unix_now();
    kept.push_str(&format!("{id}\t{now}\t{name}\n"));
    let tmp = dir.join(format!(
        ".names.{}.{}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    {
        let mut handle = fs::File::create(&tmp).map_err(|_| ())?;
        handle.write_all(kept.as_bytes()).map_err(|_| ())?;
    }
    fs::rename(&tmp, &file).map_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

pub fn clear_cache() -> Result<CacheClear, Error> {
    let file = cache_file()?;
    if file.is_file() {
        fs::remove_file(&file)
            .map_err(|_| Error::new(format!("could not remove {}", file.display())))?;
        Ok(CacheClear::Removed(file))
    } else {
        Ok(CacheClear::Missing(file))
    }
}

pub(crate) fn count_cache_entries(text: &str) -> u64 {
    text.lines()
        .filter(|line| line.split_whitespace().next().is_some())
        .count() as u64
}

/// One Store `appdetails` request. Warnings use the same wording as the shell tool.
pub(crate) fn fetch_and_cache(ids: &[String]) -> Vec<String> {
    let mut warnings = Vec::new();
    if ids.is_empty() {
        return warnings;
    }
    let prefix = crate::util::nonempty_var("PREFIXVAULT_API_URL")
        .or_else(|| crate::util::nonempty_var("STEAMCOMPAT_API_URL"))
        .unwrap_or_else(|| STORE_URL.to_string());
    let url = format!("{prefix}{}", ids.join(","));
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .build();
    let response = agent
        .get(&url)
        .set(
            "User-Agent",
            &format!("prefixvault/{}", env!("CARGO_PKG_VERSION")),
        )
        .call();
    let response = match response {
        Ok(response) => response,
        Err(_) => {
            warnings.push("Steam API lookup failed; using cached names".to_string());
            return warnings;
        }
    };
    let body = match response.into_string() {
        Ok(body) => body,
        Err(_) => {
            warnings.push("Steam API lookup failed; using cached names".to_string());
            return warnings;
        }
    };
    for (id, name) in parse_api_names(&body) {
        if cache_put(&id, &name).is_err() {
            warnings.push("could not update the name cache".to_string());
        }
    }
    warnings
}

pub(crate) fn parse_api_names(body: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for (id, entry) in object {
        if entry.get("success").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(name) = entry
            .pointer("/data/name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty() && *name != "null")
        else {
            continue;
        };
        names.push((id.clone(), name.to_string()));
    }
    names
}

fn is_ten_digits(text: &str) -> bool {
    text.len() == 10 && text.bytes().all(|b| b.is_ascii_digit())
}

fn is_fresh(ts: &str, now: u64) -> bool {
    let Ok(ts) = ts.parse::<i64>() else {
        return false;
    };
    now as i64 - ts <= CACHE_MAX_AGE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_row_is_not_fresh() {
        let hit = lookup_in_text("424242\tLegacy Name\n", "424242", 1_700_000_000).unwrap();
        assert_eq!(hit.name, "Legacy Name");
        assert!(!hit.fresh);
    }

    #[test]
    fn fresh_and_stale_rows() {
        let now = 1_700_000_000u64;
        let fresh = lookup_in_text(&format!("424242\t{now}\tKept Name\n"), "424242", now).unwrap();
        assert_eq!(fresh.name, "Kept Name");
        assert!(fresh.fresh);
        let old = now - 604_800 - 30;
        let stale = lookup_in_text(&format!("424242\t{old}\tStale Name\n"), "424242", now).unwrap();
        assert_eq!(stale.name, "Stale Name");
        assert!(!stale.fresh);
    }

    #[test]
    fn legacy_cache_is_copied_once() {
        let root = std::env::temp_dir().join(format!(
            "prefixvault-cache-{}-{}",
            std::process::id(),
            unix_now()
        ));
        let new_path = root.join("prefixvault/names.tsv");
        let old_path = root.join("steamcompat/names.tsv");
        fs::create_dir_all(old_path.parent().unwrap()).unwrap();
        fs::write(&old_path, "424242\t1700000000\tCopied Name\n").unwrap();
        migrate_names_cache(&new_path, &old_path);
        assert_eq!(
            fs::read_to_string(&new_path).unwrap(),
            "424242\t1700000000\tCopied Name\n"
        );
        fs::write(&old_path, "424242\t1700000000\tChanged\n").unwrap();
        migrate_names_cache(&new_path, &old_path);
        assert_eq!(
            fs::read_to_string(&new_path).unwrap(),
            "424242\t1700000000\tCopied Name\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn api_skips_failed_ids() {
        let body = r#"{"100":{"success":true,"data":{"name":"Alpha"}},"200":{"success":true,"data":{"name":"Beta"}},"300":{"success":false}}"#;
        let names = parse_api_names(body);
        assert!(names
            .iter()
            .any(|(id, name)| id == "100" && name == "Alpha"));
        assert!(names.iter().any(|(id, name)| id == "200" && name == "Beta"));
        assert!(!names.iter().any(|(id, _)| id == "300"));
    }
}
