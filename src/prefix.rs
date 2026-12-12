use std::collections::HashMap;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Local};

use crate::util::{cmp_numeric_id, is_numeric_id, read_text};

pub(crate) fn list_app_ids(compat: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(compat) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_numeric_id(&name) && entry.path().is_dir() {
            ids.push(name);
        }
    }
    ids.sort_by(|a, b| cmp_numeric_id(a, b));
    ids
}

pub(crate) fn sort_by_last_played(ids: &mut [String], played: &HashMap<String, u64>) {
    ids.sort_by(|a, b| {
        let left = played.get(a).copied().unwrap_or(0);
        let right = played.get(b).copied().unwrap_or(0);
        right.cmp(&left).then_with(|| cmp_numeric_id(a, b))
    });
}

/// First line of `compatdata/<id>/version`, trimmed. Missing or blank is `None`.
pub(crate) fn proton_version(compat: &Path, id: &str) -> Option<String> {
    let text = read_text(&compat.join(id).join("version"))?;
    let line = text
        .lines()
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
        .trim();
    if line.is_empty() {
        None
    } else {
        Some(line.to_string())
    }
}

pub(crate) fn format_epoch(ts: u64) -> String {
    let Some(dt) = DateTime::from_timestamp(ts as i64, 0) else {
        return "-".to_string();
    };
    dt.with_timezone(&Local).format("%Y-%m-%d").to_string()
}
