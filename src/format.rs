//! Archive format detection from file names.

use std::path::Path;

/// Every archive/compression format pak understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    Gz,
    Bz2,
    Xz,
    Zst,
}

/// Suffixes are checked longest-first so that `.tar.gz` wins over `.gz`.
const SUFFIXES: &[(&str, Format)] = &[
    (".tar.gz", Format::TarGz),
    (".tgz", Format::TarGz),
    (".tar.bz2", Format::TarBz2),
    (".tbz2", Format::TarBz2),
    (".tbz", Format::TarBz2),
    (".tar.xz", Format::TarXz),
    (".txz", Format::TarXz),
    (".tar.zst", Format::TarZst),
    (".tzst", Format::TarZst),
    (".tar", Format::Tar),
    (".zip", Format::Zip),
    (".7z", Format::SevenZ),
    (".gz", Format::Gz),
    (".bz2", Format::Bz2),
    (".xz", Format::Xz),
    (".zst", Format::Zst),
];

impl Format {
    /// Detects a format from a path's extension, or `None` if unrecognised.
    pub fn from_path(path: &Path) -> Option<Format> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        SUFFIXES
            .iter()
            .find(|(suffix, _)| name.ends_with(suffix))
            .map(|(_, fmt)| *fmt)
    }

    /// True for formats that hold a single byte stream (no file table) and
    /// therefore cannot bundle multiple files or carry a password.
    pub fn is_single_stream(self) -> bool {
        matches!(self, Format::Gz | Format::Bz2 | Format::Xz | Format::Zst)
    }

    /// True for formats with a standard, tool-compatible password scheme.
    pub fn supports_password(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ)
    }

    /// Human-readable name for messages.
    pub fn label(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarBz2 => "tar.bz2",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::Gz => "gz",
            Format::Bz2 => "bz2",
            Format::Xz => "xz",
            Format::Zst => "zst",
        }
    }
}

/// Returns the archive name with its format suffix removed, e.g.
/// `backup.tar.gz` -> `backup`, `photos.zip` -> `photos`.
pub fn archive_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = name.to_lowercase();
    for (suffix, _) in SUFFIXES {
        if lower.ends_with(suffix) {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detects_compound_extensions() {
        assert_eq!(Format::from_path(&PathBuf::from("a.tar.gz")), Some(Format::TarGz));
        assert_eq!(Format::from_path(&PathBuf::from("a.tgz")), Some(Format::TarGz));
        assert_eq!(Format::from_path(&PathBuf::from("a.tar.zst")), Some(Format::TarZst));
        assert_eq!(Format::from_path(&PathBuf::from("a.zip")), Some(Format::Zip));
        assert_eq!(Format::from_path(&PathBuf::from("a.7z")), Some(Format::SevenZ));
        assert_eq!(Format::from_path(&PathBuf::from("a.gz")), Some(Format::Gz));
        assert_eq!(Format::from_path(&PathBuf::from("a.txt")), None);
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(Format::from_path(&PathBuf::from("A.TAR.GZ")), Some(Format::TarGz));
        assert_eq!(Format::from_path(&PathBuf::from("A.Zip")), Some(Format::Zip));
    }

    #[test]
    fn stems_strip_full_suffix() {
        assert_eq!(archive_stem(&PathBuf::from("backup.tar.gz")), "backup");
        assert_eq!(archive_stem(&PathBuf::from("/x/y/photos.zip")), "photos");
        assert_eq!(archive_stem(&PathBuf::from("data.tzst")), "data");
    }
}
