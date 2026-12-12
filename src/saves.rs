use std::fs;
use std::path::{Path, PathBuf};

use crate::size::dir_kb;

pub const NO_SAVES: &str = "No game save folders were found.";

const USER_REL: &str = "pfx/drive_c/users/steamuser";
const MAX_HITS: usize = 16;

const SKIP_DIRS: &[&str] = &[
    "microsoft",
    "temp",
    "package cache",
    "packages",
    "nvidia",
    "nvidia corporation",
    "amd",
    "ati",
    "intel",
    "crashdumps",
    "d3dscache",
    "steam",
    "valve",
    "proton",
    "easyanticheat",
    "battleye",
    "cef",
    "cache",
    "gpucache",
    "shadercache",
];

#[derive(Debug, Clone)]
pub struct SaveHit {
    pub path: PathBuf,
    pub kb: u64,
    pub label: String,
}

pub fn save_hits(compat: &Path, id: &str) -> Vec<SaveHit> {
    let user = compat.join(id).join(USER_REL);
    if !user.is_dir() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    hits.extend(scan_profile_folder(&user, "Documents"));
    hits.extend(scan_profile_folder(&user, "Saved Games"));
    hits.extend(scan_appdata(&user));
    hits.sort_by(|left, right| {
        label_depth(&right.label)
            .cmp(&label_depth(&left.label))
            .then(right.kb.cmp(&left.kb))
            .then_with(|| left.label.cmp(&right.label))
    });
    hits.truncate(MAX_HITS);
    hits
}

fn scan_profile_folder(user: &Path, name: &str) -> Vec<SaveHit> {
    let Some(root) = child_dir(user, name) else {
        return Vec::new();
    };
    let search = child_dir(&root, "My Games").unwrap_or_else(|| root.clone());
    let mut hits = child_hits(user, &search);
    if hits.is_empty() && contains_real_file(&search, 0) {
        hits.push(make_hit(user, &search));
    }
    if hits.is_empty() && search != root && contains_real_file(&root, 0) {
        hits.push(make_hit(user, &root));
    }
    hits
}

fn scan_appdata(user: &Path) -> Vec<SaveHit> {
    let Some(appdata) = child_dir(user, "AppData") else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for bucket in ["Local", "LocalLow", "Roaming"] {
        let Some(base) = child_dir(&appdata, bucket) else {
            continue;
        };
        let Ok(companies) = fs::read_dir(&base) else {
            continue;
        };
        for company in companies.flatten() {
            let company_path = company.path();
            if !company_path.is_dir() {
                continue;
            }
            let company_name = file_name(&company_path);
            if is_skipped_dir(&company_name) {
                continue;
            }
            let product_hits = child_hits(user, &company_path);
            if product_hits.is_empty() {
                if let Some(hit) = qualify(user, &company_path) {
                    hits.push(hit);
                }
            } else {
                hits.extend(product_hits);
            }
        }
    }
    hits
}

fn child_hits(user: &Path, dir: &Path) -> Vec<SaveHit> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if is_skipped_dir(&file_name(&path)) {
            continue;
        }
        if let Some(hit) = qualify(user, &path) {
            hits.push(hit);
        }
    }
    hits
}

fn qualify(user: &Path, dir: &Path) -> Option<SaveHit> {
    if let Some(saved) = best_named_save(dir, 3) {
        return Some(make_hit(user, &saved));
    }
    if contains_real_file(dir, 2) {
        return Some(make_hit(user, dir));
    }
    None
}

fn best_named_save(dir: &Path, depth: usize) -> Option<PathBuf> {
    let mut best: Option<(u8, usize, PathBuf)> = None;
    walk_named(dir, depth, 0, &mut best);
    best.map(|(_, _, path)| path)
}

fn walk_named(dir: &Path, depth: usize, rel: usize, best: &mut Option<(u8, usize, PathBuf)>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = file_name(&path);
        if is_skipped_dir(&name) {
            continue;
        }
        let rank = save_dir_rank(&name);
        if rank > 0 && contains_real_file(&path, 1) {
            let replace = match &*best {
                None => true,
                Some((old_rank, old_rel, _)) => {
                    rank > *old_rank || (rank == *old_rank && rel + 1 > *old_rel)
                }
            };
            if replace {
                *best = Some((rank, rel + 1, path.clone()));
            }
        }
        walk_named(&path, depth - 1, rel + 1, best);
    }
}

fn contains_real_file(dir: &Path, depth: usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = file_name(&path);
        if path.is_dir() {
            if depth > 0 && !is_skipped_dir(&name) && contains_real_file(&path, depth - 1) {
                return true;
            }
        } else if path.is_file() && !is_junk_file(&name) {
            return true;
        }
    }
    false
}

fn make_hit(user: &Path, path: &Path) -> SaveHit {
    SaveHit {
        label: label_of(user, path),
        kb: dir_kb(path),
        path: path.to_path_buf(),
    }
}

fn label_of(user: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(user).unwrap_or(path);
    let mut label = String::new();
    for component in rel.components() {
        let text = component.as_os_str().to_string_lossy();
        if text.is_empty() || text == "/" {
            continue;
        }
        if !label.is_empty() {
            label.push('/');
        }
        label.push_str(&text);
    }
    label
}

fn label_depth(label: &str) -> usize {
    if label.is_empty() {
        0
    } else {
        label.bytes().filter(|byte| *byte == b'/').count() + 1
    }
}

fn child_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
            && entry.path().is_dir()
        {
            return Some(entry.path());
        }
    }
    None
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.contains(&lower.as_str()) || lower.starts_with("microsoft") || lower.contains(".net")
}

fn is_junk_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "desktop.ini" | "thumbs.db" | "player.log" | "player-prev.log" | "output_log.txt"
    ) || lower.ends_with(".log")
        || lower.ends_with(".tmp")
        || lower.ends_with(".dmp")
        || lower.ends_with(".old")
}

fn save_dir_rank(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "savegames" => 3,
        "saves" | "save games" => 2,
        "saved" => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct TempPrefix {
        root: PathBuf,
        compat: PathBuf,
        user: PathBuf,
    }

    impl TempPrefix {
        fn new() -> Self {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("prefixvault-saves-{}-{n}", std::process::id()));
            let compat = root.join("compatdata");
            let user = compat.join("1").join(USER_REL);
            fs::create_dir_all(&user).unwrap();
            Self { root, compat, user }
        }

        fn file(&self, rel: &str, contents: &str) {
            let path = self.user.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, contents).unwrap();
        }

        fn dir(&self, rel: &str) {
            fs::create_dir_all(self.user.join(rel)).unwrap();
        }

        fn hits(&self) -> Vec<SaveHit> {
            save_hits(&self.compat, "1")
        }
    }

    impl Drop for TempPrefix {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn labels(hits: &[SaveHit]) -> Vec<&str> {
        hits.iter().map(|hit| hit.label.as_str()).collect()
    }

    #[test]
    fn repo_appdata_is_the_game_folder() {
        let prefix = TempPrefix::new();
        prefix.dir("AppData/Local/Microsoft/Windows/History");
        prefix.dir("AppData/Local/Microsoft/Windows/INetCache");
        prefix.dir("AppData/Local/Microsoft/Windows/INetCookies");
        prefix.file(
            "AppData/Local/Temp/dd_NDP472-KB4054530-x86-x64-AllOS-ENU_decompression_log.txt",
            "log",
        );
        prefix.file(
            "AppData/Local/Temp/Microsoft .NET Framework 4.7.2 Setup.html",
            "html",
        );
        prefix.file("AppData/LocalLow/semiwork/REPO/Player.log", "log");
        prefix.file("AppData/LocalLow/semiwork/REPO/Player-prev.log", "log");
        prefix.file("AppData/LocalLow/semiwork/REPO/SettingsData.es3", "save");
        prefix.dir("AppData/Roaming/Microsoft/Windows/Recent");
        prefix.dir("AppData/Roaming/Microsoft/Windows/Start Menu/Programs");

        let hits = prefix.hits();
        assert_eq!(labels(&hits), vec!["AppData/LocalLow/semiwork/REPO"]);
        assert!(hits[0].path.ends_with("AppData/LocalLow/semiwork/REPO"));
    }

    #[test]
    fn documents_file_is_kept_and_empty_appdata_is_not() {
        let prefix = TempPrefix::new();
        prefix.file("Documents/note.txt", "note");
        prefix.dir("AppData");
        let hits = prefix.hits();
        assert_eq!(labels(&hits), vec!["Documents"]);
    }

    #[test]
    fn desktop_ini_alone_is_not_a_save() {
        let prefix = TempPrefix::new();
        prefix.file("Documents/desktop.ini", "[.ShellClassInfo]");
        prefix.file("AppData/LocalLow/co/game/Player.log", "log");
        prefix.file("AppData/LocalLow/co/game/Player-prev.log", "log");
        assert!(prefix.hits().is_empty());
    }

    #[test]
    fn savegames_descendant_wins() {
        let prefix = TempPrefix::new();
        prefix.file("AppData/Local/Game/Saved/SaveGames/slot.sav", "slot");
        prefix.file("AppData/Local/Game/Saved/logs/game.log", "log");
        assert_eq!(
            labels(&prefix.hits()),
            vec!["AppData/Local/Game/Saved/SaveGames"]
        );
    }

    #[test]
    fn my_games_child_is_the_hit() {
        let prefix = TempPrefix::new();
        prefix.file("Documents/My Games/Hades/profile.dat", "profile");
        prefix.file("Documents/desktop.ini", "ini");
        assert_eq!(labels(&prefix.hits()), vec!["Documents/My Games/Hades"]);
    }
}
