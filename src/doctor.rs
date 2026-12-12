use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct CandidateInfo {
    pub path: PathBuf,
    pub exists: bool,
    pub prefixes: u64,
    pub selected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PrefixStats {
    pub total: u64,
    pub installed: u64,
    pub orphaned: u64,
    pub non_steam: u64,
    pub shared: u64,
    pub managed_links: u64,
    pub other_entries: u64,
    pub link_dirs: u64,
}

#[derive(Debug, Clone)]
pub struct DoctorReport {
    pub ok: bool,
    pub version: String,
    pub candidates: Vec<CandidateInfo>,
    pub selected: Vec<PathBuf>,
    pub dir_flag: Option<PathBuf>,
    pub env_dir: Option<PathBuf>,
    pub env_var: Option<String>,
    pub stats: PrefixStats,
    pub cache_path: PathBuf,
    pub cache_writable: bool,
    pub cache_file_exists: bool,
    pub cache_entries: u64,
    pub offline: bool,
}
