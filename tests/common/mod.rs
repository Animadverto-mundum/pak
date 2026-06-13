//! Shared helpers for integration tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A `Command` invoking the freshly built `pak` binary.
pub fn pak() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pak"))
}

/// True if an external command-line tool is on `PATH`.
pub fn have(tool: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {tool} >/dev/null 2>&1"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Builds a deterministic fixture tree under `root`, returning the tree root.
///
/// The tree mixes text, an empty file, nested directories and a 100 KiB binary
/// blob so that byte-for-byte comparisons are meaningful.
pub fn make_fixture(root: &Path) -> PathBuf {
    let base = root.join("tree");
    fs::create_dir_all(base.join("data")).unwrap();
    fs::create_dir_all(base.join("nested/deep")).unwrap();

    fs::write(base.join("readme.txt"), b"hello world\n").unwrap();
    fs::write(base.join("data/numbers.csv"), b"1,2,3\n4,5,6\n").unwrap();
    fs::write(base.join("data/empty.txt"), b"").unwrap();
    fs::write(base.join("nested/deep/leaf.txt"), b"deep leaf\n").unwrap();
    fs::write(base.join("data/blob.bin"), deterministic_blob(100_000)).unwrap();

    base
}

/// A reproducible pseudo-random byte vector (linear congruential generator).
pub fn deterministic_blob(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut state: u32 = 0x1234_5678;
    for _ in 0..len {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        out.push((state >> 24) as u8);
    }
    out
}

/// Asserts two directory trees hold the identical set of files with identical
/// bytes. Empty directories are ignored (only file contents matter).
pub fn assert_same_tree(expected: &Path, actual: &Path) {
    let a = collect_files(expected);
    let b = collect_files(actual);

    let names_a: Vec<_> = a.iter().map(|(n, _)| n.as_str()).collect();
    let names_b: Vec<_> = b.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names_a, names_b,
        "file sets differ\n  expected: {names_a:?}\n  actual:   {names_b:?}"
    );

    for ((name, ca), (_, cb)) in a.iter().zip(b.iter()) {
        assert!(
            ca == cb,
            "content mismatch for {name} ({} vs {} bytes)",
            ca.len(),
            cb.len()
        );
    }
}

/// Asserts two files have identical bytes.
pub fn assert_same_file(expected: &Path, actual: &Path) {
    let a = fs::read(expected).unwrap();
    let b = fs::read(actual).unwrap();
    assert!(
        a == b,
        "file content mismatch: {} vs {}",
        expected.display(),
        actual.display()
    );
}

fn collect_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().to_string();
                files.push((rel, fs::read(&path).unwrap()));
            }
        }
    }
    files.sort_by(|x, y| x.0.cmp(&y.0));
    files
}
