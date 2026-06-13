//! Include/exclude glob filtering applied to archive-relative paths.

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};

/// Decides whether a given relative path should be packed.
///
/// Rules: a path is kept when it matches at least one `--include` pattern (or
/// no include patterns were given) AND matches none of the `--exclude`
/// patterns. Excludes always win over includes.
pub struct PathFilter {
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
}

impl PathFilter {
    pub fn new(includes: &[String], excludes: &[String]) -> Result<Self> {
        Ok(Self {
            include: build_set(includes)?,
            exclude: build_set(excludes)?,
        })
    }

    /// Returns true if `rel_path` (using `/` separators) passes the filter.
    pub fn accepts(&self, rel_path: &str) -> bool {
        if let Some(inc) = &self.include {
            if !inc.is_match(rel_path) {
                return false;
            }
        }
        if let Some(exc) = &self.exclude {
            if exc.is_match(rel_path) {
                return false;
            }
        }
        true
    }
}

fn build_set(patterns: &[String]) -> Result<Option<GlobSet>> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = Glob::new(pattern)
            .with_context(|| format!("invalid glob pattern: {pattern}"))?;
        builder.add(glob);
    }
    Ok(Some(builder.build()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_patterns_accepts_everything() {
        let f = PathFilter::new(&[], &[]).unwrap();
        assert!(f.accepts("any/file.txt"));
    }

    #[test]
    fn include_restricts() {
        let f = PathFilter::new(&["*.rs".into()], &[]).unwrap();
        assert!(f.accepts("main.rs"));
        assert!(!f.accepts("main.txt"));
    }

    #[test]
    fn exclude_wins_over_include() {
        let f = PathFilter::new(&["**".into()], &["**/*.log".into()]).unwrap();
        assert!(f.accepts("src/main.rs"));
        assert!(!f.accepts("src/app.log"));
    }
}
