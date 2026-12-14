use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::{prepare_backup, write_backup};
use crate::discover::{discover_candidates, select_libraries};
use crate::doctor::{CandidateInfo, DoctorReport, PrefixStats};
use crate::error::{Error, Located};
use crate::links::{place_link, prune, remove_managed_links_to, symlink_counts};
use crate::names::{
    cache_file, cache_hit, count_cache_entries, fallback_name, fetch_and_cache, is_nonsteam_id,
};
use crate::prefix::{format_epoch, list_app_ids, proton_version, sort_by_last_played};
use crate::remove::{assert_deletable, delete_tree};
use crate::saves::{save_hits, SaveHit};
use crate::size::dir_kb;
use crate::util::{
    dir_is_writable, env_compat_setting, link_dir_of, missing_compat_message, read_text,
    steamapps_of, usable_compat,
};
use crate::vdf::{
    manifest_installdir, manifest_name, note_last_played, parse_last_played, parse_shortcuts,
};

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub dir_flag: Option<PathBuf>,
    pub offline: bool,
}

#[derive(Debug, Clone)]
pub struct PrefixInfo {
    pub appid: String,
    pub name: String,
    pub path: PathBuf,
    pub library: PathBuf,
    pub proton: String,
    pub proton_label: String,
    pub last_played: Option<u64>,
    pub last_played_label: String,
    pub kb: Option<u64>,
    pub orphan: bool,
}

struct Shortcut {
    steamapps: PathBuf,
    id: String,
    name: String,
}

pub struct Engine {
    candidates: Vec<PathBuf>,
    selected: Vec<PathBuf>,
    offline: bool,
    shortcuts: Vec<Shortcut>,
    shortcut_files: Vec<PathBuf>,
    last_played: Option<HashMap<String, u64>>,
    api_prefetched: bool,
    warnings: Vec<String>,
    load_error: Option<String>,
}

impl Engine {
    pub fn load(opts: EngineOptions) -> Self {
        let candidates = discover_candidates();
        let (selected, load_error) = match select_libraries(&candidates, opts.dir_flag.as_deref()) {
            Ok(selected) => (selected, None),
            Err(err) => (Vec::new(), Some(err.message)),
        };
        Self {
            candidates,
            selected,
            offline: opts.offline,
            shortcuts: Vec::new(),
            shortcut_files: Vec::new(),
            last_played: None,
            api_prefetched: false,
            warnings: Vec::new(),
            load_error,
        }
    }

    pub fn open(opts: EngineOptions) -> Result<Self, Error> {
        let engine = Self::load(opts);
        if engine.selected.is_empty() {
            return Err(Error::new(
                engine
                    .load_error
                    .unwrap_or_else(|| missing_compat_message().to_string()),
            ));
        }
        Ok(engine)
    }

    pub fn candidates(&self) -> &[PathBuf] {
        &self.candidates
    }

    pub fn selected(&self) -> &[PathBuf] {
        &self.selected
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn usable(&self, compat: &Path) -> bool {
        usable_compat(compat)
    }

    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    pub fn app_ids(&self, compat: &Path) -> Vec<String> {
        list_app_ids(compat)
    }

    pub fn sorted_ids(&mut self, compat: &Path) -> Vec<String> {
        self.ensure_last_played();
        let played = self.last_played.clone().unwrap_or_default();
        let mut ids = list_app_ids(compat);
        sort_by_last_played(&mut ids, &played);
        ids
    }

    pub fn describe(&mut self, compat: &Path, id: &str, with_size: bool) -> PrefixInfo {
        let name = self.resolve_name(compat, id);
        let proton = proton_version(compat, id).unwrap_or_default();
        let proton_label = if proton.is_empty() {
            "-".to_string()
        } else {
            proton.clone()
        };
        let last_played = self.last_played_of(id);
        let last_played_label = match last_played {
            Some(ts) => format_epoch(ts),
            None => "-".to_string(),
        };
        let kb = if with_size {
            Some(dir_kb(&compat.join(id)))
        } else {
            None
        };
        PrefixInfo {
            appid: id.to_string(),
            name,
            path: compat.join(id),
            library: compat.to_path_buf(),
            proton,
            proton_label,
            last_played,
            last_played_label,
            kb,
            orphan: self.is_orphan(compat, id),
        }
    }

    pub fn prefixes(&mut self, with_size: bool) -> Vec<PrefixInfo> {
        let selected = self.selected.clone();
        let mut rows = Vec::new();
        for compat in selected {
            if !usable_compat(&compat) {
                continue;
            }
            let ids = self.sorted_ids(&compat);
            for id in ids {
                rows.push(self.describe(&compat, &id, with_size));
            }
        }
        rows
    }

    /// Installed game directory: `steamapps/common/<installdir>` from the manifest
    /// in this library, then in other discovered libraries.
    pub fn game_dir(&self, compat: &Path, id: &str) -> Option<PathBuf> {
        for steam in self.steamapps_search(compat) {
            let Some(text) = read_text(&manifest_path(&steam, id)) else {
                continue;
            };
            let Some(dir) = manifest_installdir(&text) else {
                continue;
            };
            if !is_install_folder_name(&dir) {
                continue;
            }
            let path = steam.join("common").join(dir);
            if path.is_dir() {
                return Some(path);
            }
        }
        None
    }

    pub fn is_orphan(&self, compat: &Path, id: &str) -> bool {
        if id == "0" || is_nonsteam_id(id) {
            return false;
        }
        !self.has_manifest(compat, id)
    }

    pub fn prefetch(&mut self) {
        if self.offline || self.api_prefetched {
            return;
        }
        self.api_prefetched = true;
        let selected = self.selected.clone();
        let mut ids = Vec::new();
        for compat in &selected {
            if !usable_compat(compat) {
                continue;
            }
            for id in list_app_ids(compat) {
                if ids.iter().any(|seen| seen == &id) {
                    continue;
                }
                if self.id_needs_api(compat, &id) {
                    ids.push(id);
                }
            }
        }
        if ids.is_empty() {
            return;
        }
        self.warnings.extend(fetch_and_cache(&ids));
    }

    pub fn collect(&mut self, query: &str) -> Result<Vec<Located>, Error> {
        if query.is_empty() {
            return Err(Error::new("query must not be empty"));
        }
        self.prefetch();
        if is_numeric_query(query) {
            let mut exact = Vec::new();
            for library in self.selected.clone() {
                if library.join(query).is_dir() {
                    exact.push(self.locate(&library, query));
                }
            }
            if !exact.is_empty() {
                return Ok(exact);
            }
        }
        let needle = query.to_lowercase();
        let mut matches = Vec::new();
        for library in self.selected.clone() {
            if !usable_compat(&library) {
                continue;
            }
            for id in list_app_ids(&library) {
                if is_numeric_query(query) && id.contains(query) {
                    matches.push(self.locate(&library, &id));
                    continue;
                }
                let name = self.resolve_name(&library, &id);
                if name.to_lowercase().contains(&needle) {
                    matches.push(Located {
                        library: library.clone(),
                        id,
                        name,
                    });
                }
            }
        }
        if matches.is_empty() {
            Err(Error::new(format!("no prefix matches: {query}")))
        } else {
            Ok(matches)
        }
    }

    pub fn resolve_one(&mut self, query: &str) -> Result<Located, Error> {
        let matches = self.collect(query)?;
        if matches.len() != 1 {
            return Err(Error::ambiguous(query, matches));
        }
        Ok(matches
            .into_iter()
            .next()
            .expect("collect returned one match"))
    }

    pub fn prepare_link_dir(&self, compat: &Path) -> Result<PathBuf, Error> {
        if !usable_compat(compat) {
            return Err(Error::new(format!(
                "cannot use library {}",
                compat.display()
            )));
        }
        let Some(link_dir) = link_dir_of(compat) else {
            return Err(Error::new(format!(
                "cannot use library {}",
                compat.display()
            )));
        };
        fs::create_dir_all(&link_dir)
            .map_err(|_| Error::new(format!("cannot create {}", link_dir.display())))?;
        Ok(link_dir)
    }

    pub fn remove_links_to(&self, compat: &Path, id: &str) -> Result<(), Error> {
        if let Some(link_dir) = link_dir_of(compat) {
            remove_managed_links_to(&link_dir, compat, id)?;
        }
        Ok(())
    }

    pub fn place_link(&self, compat: &Path, id: &str, name: &str) -> Result<Vec<String>, Error> {
        let Some(link_dir) = link_dir_of(compat) else {
            return Err(Error::new(format!(
                "cannot use library {}",
                compat.display()
            )));
        };
        place_link(&link_dir, compat, id, name)
    }

    pub fn prune(&mut self, compat: &Path) -> Result<Vec<PathBuf>, Error> {
        let Some(link_dir) = link_dir_of(compat) else {
            return Ok(Vec::new());
        };
        let mut names: HashMap<String, String> = HashMap::new();
        prune(&link_dir, compat, |id| {
            if let Some(name) = names.get(id) {
                return name.clone();
            }
            let name = self.resolve_name(compat, id);
            names.insert(id.to_string(), name.clone());
            name
        })
    }

    pub fn saves(&self, compat: &Path, id: &str) -> Vec<SaveHit> {
        save_hits(compat, id)
    }

    pub fn prepare_backup(
        &mut self,
        compat: &Path,
        id: &str,
        dest: &Path,
    ) -> Result<PathBuf, Error> {
        let name = self.resolve_name(compat, id);
        prepare_backup(compat, id, &name, dest)
    }

    pub fn write_backup(&self, compat: &Path, id: &str, out: &Path) -> Result<(), Error> {
        write_backup(compat, id, out)
    }

    pub fn assert_deletable(&self, compat: &Path, id: &str) -> Result<PathBuf, Error> {
        assert_deletable(compat, id)
    }

    pub fn delete_prefix(&self, compat: &Path, id: &str) -> Result<PathBuf, Error> {
        let real = assert_deletable(compat, id)?;
        delete_tree(&real)?;
        self.remove_links_to(compat, id)?;
        Ok(real)
    }

    fn resolve_name(&mut self, compat: &Path, id: &str) -> String {
        self.prefetch();
        if let Some(name) = self.local_name(compat, id) {
            return name;
        }
        if self.offline {
            if let Some(hit) = cache_hit(id) {
                return hit.name;
            }
        } else if let Some(hit) = cache_hit(id).filter(|hit| hit.fresh) {
            return hit.name;
        } else if let Some(hit) = cache_hit(id) {
            return hit.name;
        }
        fallback_name(id)
    }

    fn locate(&mut self, library: &Path, id: &str) -> Located {
        Located {
            library: library.to_path_buf(),
            id: id.to_string(),
            name: self.resolve_name(library, id),
        }
    }

    fn id_needs_api(&mut self, compat: &Path, id: &str) -> bool {
        if id == "0" || is_nonsteam_id(id) {
            return false;
        }
        if self.local_name(compat, id).is_some() {
            return false;
        }
        !cache_hit(id).is_some_and(|hit| hit.fresh)
    }

    fn local_name(&mut self, compat: &Path, id: &str) -> Option<String> {
        let steam = steamapps_of(compat)?;
        if let Some(name) = manifest_name_in(&steam, id) {
            return Some(name);
        }
        for candidate in self.candidates.clone() {
            let Some(other) = steamapps_of(&candidate) else {
                continue;
            };
            if other == steam {
                continue;
            }
            if let Some(name) = manifest_name_in(&other, id) {
                return Some(name);
            }
        }
        self.shortcut_name(compat, id)
    }

    fn shortcut_name(&mut self, compat: &Path, id: &str) -> Option<String> {
        let prefer = steamapps_of(compat)?;
        self.ensure_shortcuts(compat);
        if let Some(shortcut) = self
            .shortcuts
            .iter()
            .find(|shortcut| shortcut.id == id && shortcut.steamapps == prefer)
        {
            return Some(shortcut.name.clone());
        }
        self.shortcuts
            .iter()
            .find(|shortcut| shortcut.id == id && shortcut.steamapps != prefer)
            .map(|shortcut| shortcut.name.clone())
    }

    fn ensure_shortcuts(&mut self, compat: &Path) {
        if let Some(steam) = steamapps_of(compat) {
            self.load_shortcut_file(&steam);
        }
        for candidate in self.candidates.clone() {
            if let Some(steam) = steamapps_of(&candidate) {
                self.load_shortcut_file(&steam);
            }
        }
    }

    fn load_shortcut_file(&mut self, steamapps: &Path) {
        let file = steamapps.join("shortcuts.vdf");
        if self.shortcut_files.iter().any(|seen| seen == &file) {
            return;
        }
        self.shortcut_files.push(file.clone());
        let Ok(bytes) = fs::read(&file) else {
            return;
        };
        for (appid, name) in parse_shortcuts(&bytes) {
            if name.is_empty() {
                continue;
            }
            self.shortcuts.push(Shortcut {
                steamapps: steamapps.to_path_buf(),
                id: appid.to_string(),
                name,
            });
        }
    }

    fn steamapps_search(&self, compat: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(steam) = steamapps_of(compat) {
            out.push(steam);
        }
        for candidate in &self.candidates {
            let Some(steam) = steamapps_of(candidate) else {
                continue;
            };
            if out.iter().any(|seen| seen == &steam) {
                continue;
            }
            out.push(steam);
        }
        out
    }

    fn has_manifest(&self, compat: &Path, id: &str) -> bool {
        self.steamapps_search(compat)
            .iter()
            .any(|steam| manifest_path(steam, id).is_file())
    }

    fn ensure_last_played(&mut self) {
        if self.last_played.is_some() {
            return;
        }
        let mut roots = Vec::new();
        let compat_dirs: Vec<PathBuf> = self
            .candidates
            .iter()
            .chain(self.selected.iter())
            .cloned()
            .collect();
        for compat in compat_dirs {
            let Some(steamapps) = compat.parent() else {
                continue;
            };
            let Some(root) = steamapps.parent() else {
                continue;
            };
            if root.as_os_str().is_empty() || root == Path::new("/") {
                continue;
            }
            if !root.join("userdata").is_dir() {
                continue;
            }
            if !roots.iter().any(|seen: &PathBuf| seen == root) {
                roots.push(root.to_path_buf());
            }
        }
        let mut map = HashMap::new();
        for root in roots {
            let Ok(entries) = fs::read_dir(root.join("userdata")) else {
                continue;
            };
            let mut accounts: Vec<_> = entries.flatten().collect();
            accounts.sort_by_key(|entry| entry.file_name());
            for account in accounts {
                if !account.path().is_dir() {
                    continue;
                }
                let file = account.path().join("config/localconfig.vdf");
                if !file.is_file() {
                    continue;
                }
                let Some(text) = read_text(&file) else {
                    continue;
                };
                for (id, ts) in parse_last_played(&text) {
                    if let Ok(value) = ts.parse::<u64>() {
                        note_last_played(&mut map, id, value);
                    }
                }
            }
        }
        self.last_played = Some(map);
    }

    fn last_played_of(&mut self, id: &str) -> Option<u64> {
        self.ensure_last_played();
        self.last_played
            .as_ref()
            .and_then(|map| map.get(id).copied())
    }

    fn tally(&self) -> PrefixStats {
        let mut stats = PrefixStats::default();
        for compat in &self.selected {
            if !usable_compat(compat) {
                continue;
            }
            for id in list_app_ids(compat) {
                stats.total += 1;
                if id == "0" {
                    stats.shared += 1;
                } else if is_nonsteam_id(&id) {
                    stats.non_steam += 1;
                } else if self.has_manifest(compat, &id) {
                    stats.installed += 1;
                } else {
                    stats.orphaned += 1;
                }
            }
            if let Some(link_dir) = link_dir_of(compat) {
                if let Some((managed, other)) = symlink_counts(&link_dir, compat) {
                    stats.link_dirs += 1;
                    stats.managed_links += managed;
                    stats.other_entries += other;
                }
            }
        }
        stats
    }
}

pub fn doctor_report(opts: &EngineOptions) -> Result<DoctorReport, Error> {
    let engine = Engine::load(opts.clone());
    let cache_path = cache_file()?;
    let cache_dir = cache_path
        .parent()
        .ok_or_else(|| Error::new("cannot locate a cache directory; set HOME or XDG_CACHE_HOME"))?;
    let cache_writable = fs::create_dir_all(cache_dir).is_ok() && dir_is_writable(cache_dir);
    let cache_file_exists = cache_path.is_file();
    let cache_entries = if cache_file_exists {
        read_text(&cache_path)
            .map(|text| count_cache_entries(&text))
            .unwrap_or(0)
    } else {
        0
    };
    let stats = engine.tally();
    let selected = engine.selected.clone();
    let candidates = engine
        .candidates
        .iter()
        .map(|path| CandidateInfo {
            exists: path.is_dir(),
            prefixes: list_app_ids(path).len() as u64,
            selected: selected.iter().any(|item| item == path),
            path: path.clone(),
        })
        .collect();
    let ok = !selected.is_empty() && cache_writable;
    let (env_var, env_dir) = match env_compat_setting() {
        Some((name, path)) => (Some(name.to_string()), Some(path)),
        None => (None, None),
    };
    Ok(DoctorReport {
        ok,
        version: env!("CARGO_PKG_VERSION").to_string(),
        candidates,
        selected,
        dir_flag: opts.dir_flag.clone(),
        env_dir,
        env_var,
        stats,
        cache_path,
        cache_writable,
        cache_file_exists,
        cache_entries,
        offline: opts.offline,
    })
}

fn manifest_name_in(steamapps: &Path, id: &str) -> Option<String> {
    let text = read_text(&manifest_path(steamapps, id))?;
    manifest_name(&text)
}

fn manifest_path(steamapps: &Path, id: &str) -> PathBuf {
    steamapps.join(format!("appmanifest_{id}.acf"))
}

fn is_install_folder_name(dir: &str) -> bool {
    !dir.is_empty() && dir != "." && dir != ".." && !dir.contains(['/', '\\'])
}

fn is_numeric_query(query: &str) -> bool {
    !query.is_empty() && query.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempSteam(PathBuf);

    impl TempSteam {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("prefixvault-game-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("steamapps/common/Hades")).unwrap();
            fs::create_dir_all(root.join("steamapps/compatdata")).unwrap();
            Self(root)
        }

        fn steamapps(&self) -> PathBuf {
            self.0.join("steamapps")
        }
    }

    impl Drop for TempSteam {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn game_dir_uses_installdir_under_common() {
        let temp = TempSteam::new();
        let steamapps = temp.steamapps();
        fs::write(
            steamapps.join("appmanifest_1145360.acf"),
            "\"name\" \"Hades\"\n\"installdir\" \"Hades\"\n",
        )
        .unwrap();
        fs::write(
            steamapps.join("appmanifest_4242424242.acf"),
            "\"installdir\" \"NotInstalled\"\n",
        )
        .unwrap();
        fs::write(
            steamapps.join("appmanifest_4242424243.acf"),
            "\"installdir\" \"../Hades\"\n",
        )
        .unwrap();

        let engine = Engine::load(EngineOptions {
            dir_flag: None,
            offline: true,
        });
        let compat = steamapps.join("compatdata");
        let found = engine.game_dir(&compat, "1145360").unwrap();
        assert_eq!(
            found,
            fs::canonicalize(&steamapps)
                .unwrap()
                .join("common")
                .join("Hades")
        );
        assert!(engine.game_dir(&compat, "4242424242").is_none());
        assert!(engine.game_dir(&compat, "4242424243").is_none());
    }
}
