use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Error;
use crate::util::{is_numeric_id, is_symlink, portable_realpath};

pub(crate) fn assert_deletable(compat: &Path, id: &str) -> Result<PathBuf, Error> {
    if !is_numeric_id(id) {
        return Err(Error::new("invalid app id"));
    }
    let path = compat.join(id);
    if is_symlink(&path) {
        return Err(Error::new(format!(
            "refusing to delete a symlink: {}",
            path.display()
        )));
    }
    if !path.is_dir() {
        return Err(Error::new(format!("not a directory: {}", path.display())));
    }
    let real = portable_realpath(&path)
        .ok_or_else(|| Error::new(format!("cannot resolve {}", path.display())))?;
    let parent = portable_realpath(compat)
        .ok_or_else(|| Error::new("cannot resolve compatdata directory"))?;
    let expected = parent.join(id);
    if real != expected || real == parent {
        return Err(Error::new(format!("refusing to delete {}", real.display())));
    }
    Ok(real)
}

pub(crate) fn delete_tree(real: &Path) -> Result<(), Error> {
    fs::remove_dir_all(real).map_err(|_| Error::new(format!("could not delete {}", real.display())))
}
