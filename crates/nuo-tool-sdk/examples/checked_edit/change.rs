//! One exact replacement in an existing workspace file.
use super::verify::MAX_SOURCE_BYTES;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

pub fn target(root: &Path, name: &str) -> Result<PathBuf, String> {
    // Keep the sample flat. No directory walk, drive names or alternate streams.
    if !root.is_absolute()
        || !name.ends_with(".wat")
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err("expected a .wat file in the workspace root".into());
    }
    Ok(root.join(name))
}

fn regular(path: &Path) -> Result<Permissions, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_SOURCE_BYTES as u64 {
        return Err("expected a regular WAT file up to 16 KiB".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err("hard links are not supported".into());
        }
    }
    Ok(meta.permissions())
}

pub fn read(path: &Path) -> Result<String, String> {
    regular(path)?;
    let mut source = String::new();
    File::open(path)
        .and_then(|f| {
            f.take(MAX_SOURCE_BYTES as u64 + 1)
                .read_to_string(&mut source)
        })
        .map_err(|e| e.to_string())?;
    if source.len() > MAX_SOURCE_BYTES {
        return Err("WAT exceeds 16 KiB".into());
    }
    Ok(source)
}

// Prepare the replacement beside its target so each rename publishes whole
// bytes. Check again just before publishing, including on the rollback path.
fn replace(path: &Path, expected: &str, next: &str) -> Result<(), String> {
    let permissions = regular(path)?;
    if permissions.readonly() {
        return Err("target is read-only".into());
    }
    let parent = path.parent().ok_or("missing parent")?;
    let mut tmp = NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let stage = || -> io::Result<()> {
        tmp.write_all(next.as_bytes())?;
        tmp.as_file().set_permissions(permissions)?;
        tmp.as_file().sync_all()
    };
    stage().map_err(|e| e.to_string())?;
    if read(path)? != expected {
        return Err("content changed, refusing to overwrite".into());
    }
    tmp.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Applied(String),
    RolledBack(String),
}

pub fn apply(
    path: &Path,
    expected_sha256: &str,
    old: &str,
    new: &str,
    verify: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Outcome, String> {
    let original = read(path)?;
    if digest(&original) != expected_sha256 {
        return Err("stale version, read the file again".into());
    }
    if old.is_empty()
        || old == new
        || !original.contains(old)
        || original.find(old) != original.rfind(old)
    {
        return Err("expected one unique, nonempty match and a different replacement".into());
    }
    let candidate = original.replacen(old, new, 1);
    if candidate.len() > MAX_SOURCE_BYTES {
        return Err("WAT exceeds 16 KiB".into());
    }
    replace(path, &original, &candidate)?;
    let written = read(path).map_err(|e| format!("cannot confirm edit, inspect the file: {e}"))?;
    if written != candidate {
        return Err("file changed after edit, leaving it untouched".into());
    }
    match verify(&written) {
        Ok(()) => {
            if read(path)? != written {
                return Err("file changed during tests, leaving it untouched".into());
            }
            Ok(Outcome::Applied(digest(&written)))
        }
        Err(reason) => {
            replace(path, &written, &original)
                .map_err(|e| format!("tests failed ({reason}), rollback not completed: {e}"))?;
            if read(path)? != original {
                return Err("cannot confirm rollback, inspect the file".into());
            }
            Ok(Outcome::RolledBack(reason))
        }
    }
}
