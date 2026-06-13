//! Behavioural features: glob filters, smart un-nesting, overwrite protection,
//! failure cleanup and the list command.

mod common;

use std::fs;

use common::*;

#[test]
fn include_only_matching_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.zip");

    let status = pak()
        .arg("c")
        .arg(&archive)
        .arg(&src)
        .args(["--include", "**/*.txt"])
        .status()
        .unwrap();
    assert!(status.success());

    let out = dir.path().join("out");
    let status = pak().arg("x").arg(&archive).arg("-C").arg(&out).status().unwrap();
    assert!(status.success());

    // Only .txt files survive; the csv and binary blob are gone.
    let base = out.join("tree");
    assert!(base.join("readme.txt").exists());
    assert!(base.join("nested/deep/leaf.txt").exists());
    assert!(!base.join("data/numbers.csv").exists());
    assert!(!base.join("data/blob.bin").exists());
}

#[test]
fn exclude_skips_matching_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.tar.gz");

    let status = pak()
        .arg("c")
        .arg(&archive)
        .arg(&src)
        .args(["--exclude", "**/*.bin"])
        .status()
        .unwrap();
    assert!(status.success());

    let out = dir.path().join("out");
    let status = pak().arg("x").arg(&archive).arg("-C").arg(&out).status().unwrap();
    assert!(status.success());

    assert!(!out.join("tree/data/blob.bin").exists());
    assert!(out.join("tree/readme.txt").exists());
}

#[test]
fn multiple_roots_nest_under_stem() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("bundle.zip");

    // Two distinct roots -> archive has no single top-level entry.
    let status = pak()
        .arg("c")
        .arg(&archive)
        .arg(src.join("readme.txt"))
        .arg(src.join("data/numbers.csv"))
        .status()
        .unwrap();
    assert!(status.success());

    let out = dir.path().join("out");
    let status = pak().arg("x").arg(&archive).arg("-C").arg(&out).status().unwrap();
    assert!(status.success());

    // Contents land inside out/bundle/ (named after the archive stem).
    assert!(out.join("bundle/readme.txt").exists());
    assert!(out.join("bundle/numbers.csv").exists());
}

#[test]
fn single_root_extracts_without_extra_nesting() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.zip");
    let status = pak().arg("c").arg(&archive).arg(&src).status().unwrap();
    assert!(status.success());

    let out = dir.path().join("out");
    let status = pak().arg("x").arg(&archive).arg("-C").arg(&out).status().unwrap();
    assert!(status.success());

    // "tree" is the only root, so it is placed directly, not under out/out/.
    assert!(out.join("tree/readme.txt").exists());
    assert!(!out.join("out").exists());
}

#[test]
fn refuses_to_overwrite_without_force() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.zip");
    fs::write(&archive, b"pre-existing").unwrap();

    let output = pak().arg("c").arg(&archive).arg(&src).output().unwrap();
    assert!(!output.status.success(), "should refuse to overwrite");

    // The original file must be untouched.
    assert_eq!(fs::read(&archive).unwrap(), b"pre-existing");

    // With -f it succeeds.
    let status = pak().arg("c").arg(&archive).arg(&src).arg("-f").status().unwrap();
    assert!(status.success());
}

#[test]
fn failed_compression_leaves_no_partial() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("out.zip");

    // A non-existent input makes pak c fail.
    let output = pak()
        .arg("c")
        .arg(&archive)
        .arg(dir.path().join("does-not-exist"))
        .output()
        .unwrap();
    assert!(!output.status.success());

    assert!(!archive.exists(), "no final archive on failure");
    let partial = dir.path().join("out.zip.pak-partial");
    assert!(!partial.exists(), "no .pak-partial left behind");
}

#[test]
fn list_reports_entries() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.zip");
    let status = pak().arg("c").arg(&archive).arg(&src).status().unwrap();
    assert!(status.success());

    let output = pak().arg("l").arg(&archive).output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("readme.txt"), "list output: {stdout}");
    assert!(stdout.contains("blob.bin"), "list output: {stdout}");
    assert!(stdout.contains("5 files"), "list output: {stdout}");
}
