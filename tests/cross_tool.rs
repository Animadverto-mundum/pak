//! Compatibility with the official command-line tools: archives pak creates must
//! extract with the standard tools, and archives those tools create must extract
//! with pak. Each test skips itself if the relevant tool is absent.

mod common;

use std::process::Command;

use common::*;

/// Runs `cmd` and asserts success, printing captured output on failure.
fn run(cmd: &mut Command) {
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "command failed: {:?}\nstdout: {}\nstderr: {}",
        cmd,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// ---- pak creates, official tool extracts -------------------------------------

#[test]
fn pak_tar_gz_extracts_with_system_tar() {
    if !have("tar") {
        eprintln!("skipping: tar not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.tar.gz");
    run(pak().arg("c").arg(&archive).arg(&src));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn pak_tar_xz_extracts_with_system_tar() {
    if !have("tar") || !have("xz") {
        eprintln!("skipping: tar/xz not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.tar.xz");
    run(pak().arg("c").arg(&archive).arg(&src));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("tar").arg("-xJf").arg(&archive).arg("-C").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn pak_zip_extracts_with_unzip() {
    if !have("unzip") {
        eprintln!("skipping: unzip not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.zip");
    run(pak().arg("c").arg(&archive).arg(&src));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("unzip").arg("-q").arg(&archive).arg("-d").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn pak_xz_stream_extracts_with_system_xz() {
    if !have("xz") {
        eprintln!("skipping: xz not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let input = src.join("data/blob.bin");
    let archive = dir.path().join("blob.bin.xz");
    run(pak().arg("c").arg(&archive).arg(&input));

    let decoded = dir.path().join("blob.bin");
    let bytes = Command::new("xz").arg("-dc").arg(&archive).output().unwrap();
    assert!(bytes.status.success());
    std::fs::write(&decoded, &bytes.stdout).unwrap();
    assert_same_file(&input, &decoded);
}

// ---- official tool creates, pak extracts -------------------------------------

#[test]
fn system_tar_gz_extracts_with_pak() {
    if !have("tar") {
        eprintln!("skipping: tar not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("sys.tar.gz");
    // -C the fixture's parent so the stored root is "tree".
    run(Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(src.parent().unwrap())
        .arg("tree"));

    let out = dir.path().join("out");
    run(pak().arg("x").arg(&archive).arg("-C").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn system_zip_extracts_with_pak() {
    if !have("zip") {
        eprintln!("skipping: zip not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("sys.zip");
    run(Command::new("zip")
        .arg("-q")
        .arg("-r")
        .arg(&archive)
        .arg("tree")
        .current_dir(src.parent().unwrap()));

    let out = dir.path().join("out");
    run(pak().arg("x").arg(&archive).arg("-C").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

// ---- 7z and AES-zip interoperability with the official 7-Zip --------------

#[test]
fn pak_7z_extracts_with_system_7z() {
    if !have("7z") {
        eprintln!("skipping: 7z not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("out.7z");
    run(pak().arg("c").arg(&archive).arg(&src));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg(format!("-o{}", out.display()))
        .arg(&archive));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn system_7z_extracts_with_pak() {
    if !have("7z") {
        eprintln!("skipping: 7z not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("sys.7z");
    run(Command::new("7z")
        .arg("a")
        .arg(&archive)
        .arg("tree")
        .current_dir(src.parent().unwrap()));

    let out = dir.path().join("out");
    run(pak().arg("x").arg(&archive).arg("-C").arg(&out));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn pak_encrypted_7z_extracts_with_system_7z() {
    if !have("7z") {
        eprintln!("skipping: 7z not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("enc.7z");
    run(pak().arg("c").arg(&archive).arg(&src).args(["-p", "s3cr3t"]));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg("-ps3cr3t")
        .arg(format!("-o{}", out.display()))
        .arg(&archive));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn pak_aes_zip_extracts_with_system_7z() {
    if !have("7z") {
        eprintln!("skipping: 7z not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("enc.zip");
    run(pak().arg("c").arg(&archive).arg(&src).args(["-p", "s3cr3t"]));

    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg("-ps3cr3t")
        .arg(format!("-o{}", out.display()))
        .arg(&archive));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn system_aes_zip_extracts_with_pak() {
    if !have("7z") {
        eprintln!("skipping: 7z not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let archive = dir.path().join("sys.zip");
    run(Command::new("7z")
        .arg("a")
        .arg("-tzip")
        .arg("-ps3cr3t")
        .arg("-mem=AES256")
        .arg(&archive)
        .arg("tree")
        .current_dir(src.parent().unwrap()));

    let out = dir.path().join("out");
    run(pak().arg("x").arg(&archive).arg("-C").arg(&out).args(["-p", "s3cr3t"]));
    assert_same_tree(&src, &out.join("tree"));
}

#[test]
fn system_zstd_stream_extracts_with_pak() {
    if !have("zstd") {
        eprintln!("skipping: zstd not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = make_fixture(dir.path());
    let input = src.join("data/blob.bin");
    let archive = dir.path().join("blob.bin.zst");
    run(Command::new("zstd").arg("-q").arg("-o").arg(&archive).arg(&input));

    let out = dir.path().join("out");
    run(pak().arg("x").arg(&archive).arg("-C").arg(&out));
    assert_same_file(&input, &out.join("blob.bin"));
}
