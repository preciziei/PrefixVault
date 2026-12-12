use std::collections::HashSet;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub fn human_kb(kb: u64) -> String {
    if kb >= 1_048_576 {
        format!("{:.1}G", kb as f64 / 1_048_576.0)
    } else if kb >= 1024 {
        format!("{:.1}M", kb as f64 / 1024.0)
    } else {
        format!("{kb}K")
    }
}

/// Disk usage in 1024-byte units, matching `du -sk` (allocated blocks, no symlink follow).
pub fn dir_kb(path: &Path) -> u64 {
    let mut seen = HashSet::<(u64, u64)>::new();
    let mut blocks = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Some(stat) = lstat(&current) else {
            continue;
        };
        // `dev_t` / `ino_t` are not the same width on every Unix.
        #[allow(clippy::unnecessary_cast)]
        let dev = stat.st_dev as u64;
        #[allow(clippy::unnecessary_cast)]
        let ino = stat.st_ino as u64;
        if !seen.insert((dev, ino)) {
            continue;
        }
        if stat.st_blocks > 0 {
            blocks = blocks.saturating_add(stat.st_blocks as u64);
        }
        let is_dir = stat.st_mode & libc::S_IFMT == libc::S_IFDIR;
        if is_dir {
            if let Ok(entries) = std::fs::read_dir(&current) {
                for entry in entries.flatten() {
                    stack.push(entry.path());
                }
            }
        }
    }
    blocks / 2
}

fn lstat(path: &Path) -> Option<libc::stat> {
    let mut buf = std::mem::MaybeUninit::<libc::stat>::zeroed();
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is NUL-terminated and `buf` is a valid `stat` slot.
    let rc = unsafe { libc::lstat(c_path.as_ptr(), buf.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `lstat` succeeded, so `buf` was fully written.
    Some(unsafe { buf.assume_init() })
}
