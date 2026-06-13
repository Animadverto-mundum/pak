//! Walking the user-supplied inputs into a flat, deterministic list of entries.

use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use walkdir::WalkDir;

use crate::filter::PathFilter;

/// One item to place into an archive.
pub struct Item {
    /// Absolute/real path on disk to read from.
    pub path: PathBuf,
    /// Name stored inside the archive (always `/`-separated, relative).
    pub name: String,
    pub is_dir: bool,
    /// Size in bytes (0 for directories).
    pub size: u64,
}

/// Collected inputs plus the total byte count of all regular files.
pub struct Sources {
    pub items: Vec<Item>,
    pub total_bytes: u64,
}

/// Expands the given input paths into archive entries, preserving each input's
/// last path component as the root inside the archive (like `tar`).
pub fn collect(inputs: &[PathBuf], filter: &PathFilter) -> Result<Sources> {
    let mut items = Vec::new();
    let mut total_bytes = 0u64;

    for input in inputs {
        let input = input.as_path();
        if !input.exists() {
            bail!("input does not exist: {}", input.display());
        }
        // Names are stored relative to the input's parent so that
        // `pak c a.zip src/` yields `src/...` and `pak c a.zip file` yields `file`.
        let base = input.parent().unwrap_or_else(|| Path::new(""));

        for entry in WalkDir::new(input).sort_by_file_name() {
            let entry = entry.with_context(|| format!("reading {}", input.display()))?;
            let path = entry.path();

            let rel = path.strip_prefix(base).unwrap_or(path);
            let name = to_archive_name(rel);
            if name.is_empty() {
                continue;
            }

            let file_type = entry.file_type();
            if file_type.is_dir() {
                // Directories are always kept so empty ones survive; filtering
                // is applied to files only to keep the rules intuitive.
                items.push(Item {
                    path: path.to_path_buf(),
                    name,
                    is_dir: true,
                    size: 0,
                });
            } else if file_type.is_file() {
                if !filter.accepts(&name) {
                    continue;
                }
                let size = entry
                    .metadata()
                    .with_context(|| format!("stat {}", path.display()))?
                    .len();
                total_bytes += size;
                items.push(Item {
                    path: path.to_path_buf(),
                    name,
                    is_dir: false,
                    size,
                });
            }
            // Symlinks and other special files are skipped by default; WalkDir
            // does not follow them, so loops are impossible.
        }
    }

    if items.iter().all(|i| i.is_dir) {
        bail!("no files to archive (after applying --include/--exclude)");
    }

    Ok(Sources { items, total_bytes })
}

/// Converts a relative path into a normalised, `/`-separated archive name,
/// dropping any `.`/`..`/root components for safety.
fn to_archive_name(rel: &Path) -> String {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => {}
        }
    }
    parts.join("/")
}
