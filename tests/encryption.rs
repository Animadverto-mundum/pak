//! Password protection for zip and 7z: round trips, wrong-password failures and
//! unsupported-format rejection.

mod common;

use common::*;

fn encrypted_roundtrip(ext: &str) {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join(format!("enc.{ext}"));
    let password = "correct horse battery staple";

    let status = pak()
        .arg("c")
        .arg(&archive)
        .arg(&src)
        .args(["-p", password])
        .status()
        .unwrap();
    assert!(status.success(), "encrypted pak c failed for .{ext}");

    // Extracting with the right password reproduces the tree exactly.
    let out = dir.path().join("ok");
    let status = pak()
        .arg("x")
        .arg(&archive)
        .arg("-C")
        .arg(&out)
        .args(["-p", password])
        .status()
        .unwrap();
    assert!(status.success(), "encrypted pak x failed for .{ext}");
    assert_same_tree(&src, &out.join("tree"));

    // Extracting with the wrong password must fail.
    let bad = dir.path().join("bad");
    let status = pak()
        .arg("x")
        .arg(&archive)
        .arg("-C")
        .arg(&bad)
        .args(["-p", "definitely wrong"])
        .status()
        .unwrap();
    assert!(
        !status.success(),
        "wrong password unexpectedly succeeded for .{ext}"
    );
}

#[test]
fn encrypted_zip_roundtrip() {
    encrypted_roundtrip("zip");
}

#[test]
fn encrypted_7z_roundtrip() {
    encrypted_roundtrip("7z");
}

#[test]
fn password_rejected_for_tar() {
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.tar.gz");

    let output = pak()
        .arg("c")
        .arg(&archive)
        .arg(&src)
        .args(["-p", "secret"])
        .output()
        .unwrap();

    assert!(!output.status.success(), "tar.gz should reject --password");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("zip") && stderr.contains("7z"),
        "error should mention the supported formats, got: {stderr}"
    );
    assert!(!archive.exists(), "no archive should be left behind");
}
