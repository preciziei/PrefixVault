use std::fs::File;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;

use crate::error::Error;
use crate::links::archive_stem;
use crate::util::{is_symlink, portable_realpath};

pub(crate) fn backup_file_name(name: &str, id: &str) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    format!("{}-{id}-{stamp}.tar.gz", archive_stem(name))
}

pub(crate) fn prepare_backup(
    compat: &Path,
    id: &str,
    name: &str,
    dest: &Path,
) -> Result<PathBuf, Error> {
    let prefix = compat.join(id);
    if is_symlink(&prefix) {
        return Err(Error::new(format!(
            "refusing to archive a symlinked prefix: {}",
            prefix.display()
        )));
    }
    if !prefix.is_dir() {
        return Err(Error::new(format!(
            "prefix is not a directory: {}",
            prefix.display()
        )));
    }
    let out = if dest.is_dir() {
        dest.join(backup_file_name(name, id))
    } else {
        let parent = parent_dir(dest);
        if !parent.is_dir() {
            return Err(Error::new(format!(
                "backup destination not found: {}",
                dest.display()
            )));
        }
        dest.to_path_buf()
    };
    let parent = parent_dir(&out);
    if !parent.is_dir() {
        return Err(Error::new(format!(
            "backup destination not found: {}",
            dest.display()
        )));
    }
    let realdest =
        portable_realpath(parent).ok_or_else(|| Error::new("cannot resolve backup destination"))?;
    let prefix_key = compat.join(id).display().to_string();
    let dest_key = realdest.display().to_string();
    if dest_key == prefix_key || dest_key.starts_with(&format!("{prefix_key}/")) {
        return Err(Error::new("backup destination is inside the prefix"));
    }
    Ok(out)
}

pub(crate) fn write_backup(compat: &Path, id: &str, out: &Path) -> Result<(), Error> {
    let file = File::create(out).map_err(|_| Error::new("tar failed"))?;
    let encoder = GzEncoder::new(file, Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.follow_symlinks(false);
    builder
        .append_dir_all(id, compat.join(id))
        .map_err(|_| Error::new("tar failed"))?;
    let encoder = builder.into_inner().map_err(|_| Error::new("tar failed"))?;
    encoder.finish().map_err(|_| Error::new("tar failed"))?;
    Ok(())
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}
