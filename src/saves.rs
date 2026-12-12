use std::path::{Path, PathBuf};

use crate::size::dir_kb;

pub const NO_SAVES: &str = "No save directories under pfx/drive_c/users/steamuser.";

const SAVE_RELS: &[&str] = &[
    "pfx/drive_c/users/steamuser/Documents",
    "pfx/drive_c/users/steamuser/Saved Games",
    "pfx/drive_c/users/steamuser/AppData",
];

#[derive(Debug, Clone)]
pub struct SaveHit {
    pub path: PathBuf,
    pub kb: u64,
}

pub fn save_hits(compat: &Path, id: &str) -> Vec<SaveHit> {
    SAVE_RELS
        .iter()
        .filter_map(|rel| {
            let path = compat.join(id).join(rel);
            if path.is_dir() {
                Some(SaveHit {
                    kb: dir_kb(&path),
                    path,
                })
            } else {
                None
            }
        })
        .collect()
}
