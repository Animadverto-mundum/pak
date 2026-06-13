//! Small filesystem helpers: safe path joining and self-cleaning temp paths.

use std::path::{Component, Path, PathBuf};

/// Joins `name` onto `base`, refusing any component that would escape `base`
/// (`..`, absolute roots, Windows prefixes). Returns `None` for unsafe names.
pub fn safe_join(base: &Path, name: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    let candidate = Path::new(name);
    for comp in candidate.components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

/// A path that is deleted when the guard is dropped, unless [`disarm`] is
/// called first. Used so an interrupted or failed operation never leaves a
/// half-written archive or a partial extraction behind.
///
/// [`disarm`]: ScopedPath::disarm
pub struct ScopedPath {
    path: PathBuf,
    armed: bool,
}

impl ScopedPath {
    pub fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    /// Keeps the path on drop (call after the operation succeeds).
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ScopedPath {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if self.path.is_dir() {
            let _ = std::fs::remove_dir_all(&self.path);
        } else if self.path.exists() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escapes() {
        let base = Path::new("/tmp/out");
        assert!(safe_join(base, "../etc/passwd").is_none());
        assert!(safe_join(base, "/etc/passwd").is_none());
        assert_eq!(
            safe_join(base, "a/b/c.txt"),
            Some(PathBuf::from("/tmp/out/a/b/c.txt"))
        );
        assert_eq!(
            safe_join(base, "./a/./b").unwrap(),
            PathBuf::from("/tmp/out/a/b")
        );
    }
}
