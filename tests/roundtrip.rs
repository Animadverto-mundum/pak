//! pak-to-pak round trips for every format: pack then extract and confirm the
//! result is byte-for-byte identical to the source.

mod common;

use common::*;

/// Packs `tree/` into `out.<ext>`, extracts it, and compares.
fn roundtrip_tree(ext: &str) {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join(format!("out.{ext}"));

    let status = pak().arg("c").arg(&archive).arg(&src).status().unwrap();
    assert!(status.success(), "pak c failed for .{ext}");
    assert!(archive.exists(), "archive not created for .{ext}");

    let out = dir.path().join("out");
    let status = pak()
        .arg("x")
        .arg(&archive)
        .arg("-C")
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "pak x failed for .{ext}");

    // A single top-level entry ("tree") is un-nested directly into `out`.
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn roundtrip_zip() {
    roundtrip_tree("zip");
}

#[test]
fn roundtrip_7z() {
    roundtrip_tree("7z");
}

#[test]
fn roundtrip_tar() {
    roundtrip_tree("tar");
}

#[test]
fn roundtrip_tar_gz() {
    roundtrip_tree("tar.gz");
}

#[test]
fn roundtrip_tar_bz2() {
    roundtrip_tree("tar.bz2");
}

#[test]
fn roundtrip_tar_xz() {
    roundtrip_tree("tar.xz");
}

#[test]
fn roundtrip_tar_zst() {
    roundtrip_tree("tar.zst");
}

#[test]
fn roundtrip_tgz_alias() {
    roundtrip_tree("tgz");
}

/// Packs a single file into a bare stream and extracts it back.
fn roundtrip_single(ext: &str) {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let input = src.join("data/blob.bin");
    let archive = dir.path().join(format!("blob.bin.{ext}"));

    let status = pak().arg("c").arg(&archive).arg(&input).status().unwrap();
    assert!(status.success(), "pak c failed for single .{ext}");

    let out = dir.path().join("out");
    let status = pak()
        .arg("x")
        .arg(&archive)
        .arg("-C")
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "pak x failed for single .{ext}");

    assert_same_file(&input, &out.join("blob.bin"));
}

#[test]
fn roundtrip_single_gz() {
    roundtrip_single("gz");
}

#[test]
fn roundtrip_single_bz2() {
    roundtrip_single("bz2");
}

#[test]
fn roundtrip_single_xz() {
    roundtrip_single("xz");
}

#[test]
fn roundtrip_single_zst() {
    roundtrip_single("zst");
}

/// Levels should not change correctness, only size.
#[test]
fn roundtrip_with_level() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.tar.zst");

    let status = pak()
        .args(["c"])
        .arg(&archive)
        .arg(&src)
        .args(["-l", "19"])
        .status()
        .unwrap();
    assert!(status.success());

    let out = dir.path().join("out");
    let status = pak().arg("x").arg(&archive).arg("-C").arg(&out).status().unwrap();
    assert!(status.success());
    assert_same_tree(&src, &out.join("tree"));
}
