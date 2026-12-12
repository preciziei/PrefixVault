//! PrefixVault: Steam compatdata discovery, naming, and prefix management.
//!
//! Printing, JSON, and the desktop UI live outside this crate's modules.

mod archive;
mod discover;
mod doctor;
mod engine;
mod error;
mod links;
mod names;
mod prefix;
mod remove;
mod saves;
mod size;
mod util;
mod vdf;

pub use discover::{library_rows, LibraryRow};
pub use doctor::{CandidateInfo, DoctorReport, PrefixStats};
pub use engine::{doctor_report, Engine, EngineOptions, PrefixInfo};
pub use error::{Error, Located};
pub use names::{clear_cache, fallback_name, is_nonsteam_id, CacheClear};
pub use saves::{save_hits, SaveHit, NO_SAVES};
pub use size::{dir_kb, human_kb};
pub use util::{cmp_numeric_id, missing_compat_message, open_in_file_manager};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
