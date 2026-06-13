//! Archive extraction for every supported format, with smart un-nesting.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use sevenz_rust2::{Password, SevenZReader};
use zip::ZipArchive;

use crate::cli::ExtractArgs;
use crate::format::{self, Format};
use crate::password;
use crate::progress::{self, CountingReader, CountingWriter, Progress};
use crate::util::{safe_join, ScopedPath};

/// Entry point for `pak x`.
pub fn run(args: &ExtractArgs) -> Result<()> {
    let format = Format::from_path(&args.archive).with_context(|| {
        format!("unrecognised archive extension: {}", args.archive.display())
    })?;
    if !args.archive.exists() {
        bail!("archive not found: {}", args.archive.display());
    }

    let mut password = password::resolve_for_read(&args.password)?;

    let dest = args
        .directory
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&dest)
        .with_context(|| format!("creating {}", dest.display()))?;

    // Everything is extracted into a private staging directory first; only on
    // success is it promoted into place. An interrupt simply deletes staging.
    let staging = unique_staging(&dest);
    fs::create_dir_all(&staging)?;
    let mut guard = ScopedPath::new(staging.clone());

    let compressed_len = fs::metadata(&args.archive)?.len();
    let progress = Progress::new(compressed_len);

    let result = match format {
        Format::Zip => extract_zip(&args.archive, &staging, &mut password, &progress),
        Format::SevenZ => extract_7z(&args.archive, &staging, &mut password, &progress),
        Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => {
            extract_single(&args.archive, &staging, format, &progress)
        }
        _ => extract_tar(&args.archive, &staging, format, &progress),
    };

    progress.finish_and_clear();
    result?;

    let stem = format::archive_stem(&args.archive);
    let created = finalize_staging(&staging, &dest, &stem)?;
    guard.disarm();

    for path in &created {
        println!("Extracted {}", path.display());
    }
    Ok(())
}

fn extract_zip(
    archive: &Path,
    staging: &Path,
    password: &mut Option<String>,
    progress: &Progress,
) -> Result<()> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(BufReader::new(file))?;
    let count = zip.len();

    let mut total = 0u64;
    let mut encrypted = false;
    for i in 0..count {
        let entry = zip.by_index_raw(i)?;
        total += entry.size();
        if entry.encrypted() {
            encrypted = true;
        }
    }
    progress.set_overall_total(total);

    if encrypted && password.is_none() {
        *password = Some(password::prompt_once()?);
    }

    for i in 0..count {
        if progress::interrupted() {
            bail!("cancelled by user");
        }
        let mut entry = match password {
            Some(pw) => zip
                .by_index_decrypt(i, pw.as_bytes())
                .with_context(|| "wrong password or corrupt entry")?,
            None => zip.by_index(i)?,
        };

        let Some(rel) = entry.enclosed_name() else {
            progress.println(format!("skipping unsafe path: {}", entry.name()));
            continue;
        };
        let outpath = staging.join(rel);

        if entry.is_dir() {
            fs::create_dir_all(&outpath)?;
            continue;
        }
        if let Some(parent) = outpath.parent() {
            fs::create_dir_all(parent)?;
        }

        progress.start_file(entry.name(), entry.size());
        let out = File::create(&outpath)
            .with_context(|| format!("creating {}", outpath.display()))?;
        let mut writer =
            CountingWriter::new(out, vec![progress.overall_bar(), progress.file_bar()]);
        io::copy(&mut entry, &mut writer)?;

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            set_unix_mode(&outpath, mode);
        }
    }
    Ok(())
}

fn extract_7z(
    archive: &Path,
    staging: &Path,
    password: &mut Option<String>,
    progress: &Progress,
) -> Result<()> {
    let mut reader = open_7z(archive, password)?;

    let total: u64 = reader
        .archive()
        .files
        .iter()
        .filter(|e| e.has_stream())
        .map(|e| e.size())
        .sum();
    progress.set_overall_total(total);

    let overall = progress.overall_bar();
    let file_bar = progress.file_bar();
    let staging = staging.to_path_buf();

    reader
        .for_each_entries(|entry, rd| {
            if progress::interrupted() {
                return Err(sevenz_rust2::Error::other("cancelled by user"));
            }
            let Some(outpath) = safe_join(&staging, entry.name()) else {
                return Ok(true);
            };
            if entry.is_directory() {
                fs::create_dir_all(&outpath)?;
                return Ok(true);
            }
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            progress.start_file(entry.name(), entry.size());
            let out = File::create(&outpath)?;
            let mut writer =
                CountingWriter::new(out, vec![overall.clone(), file_bar.clone()]);
            io::copy(rd, &mut writer)?;
            Ok(true)
        })
        .map_err(|e| anyhow!("7z: {e:?}"))?;
    Ok(())
}

/// Opens a 7z archive, prompting for a password if it turns out to be
/// encrypted and none was supplied.
fn open_7z(archive: &Path, password: &mut Option<String>) -> Result<SevenZReader<File>> {
    let pw = password
        .as_deref()
        .map(Password::from)
        .unwrap_or_else(Password::empty);
    match SevenZReader::open(archive, pw) {
        Ok(reader) => Ok(reader),
        Err(err) if password.is_none() && looks_encrypted(&err) => {
            let entered = password::prompt_once()?;
            let reader = SevenZReader::open(archive, Password::from(entered.as_str()))
                .map_err(|e| anyhow!("7z: {e:?}"))?;
            *password = Some(entered);
            Ok(reader)
        }
        Err(err) => Err(anyhow!("7z: {err:?}")),
    }
}

fn looks_encrypted(err: &sevenz_rust2::Error) -> bool {
    matches!(
        err,
        sevenz_rust2::Error::MaybeBadPassword(_) | sevenz_rust2::Error::PasswordRequired
    )
}

fn extract_tar(
    archive: &Path,
    staging: &Path,
    format: Format,
    progress: &Progress,
) -> Result<()> {
    let file = File::open(archive)?;
    let counted = CountingReader::new(file, vec![progress.overall_bar()]);
    let decompressor: Box<dyn Read> = match format {
        Format::Tar => Box::new(counted),
        Format::TarGz => Box::new(flate2::read::GzDecoder::new(counted)),
        Format::TarBz2 => Box::new(bzip2::read::BzDecoder::new(counted)),
        Format::TarXz => Box::new(xz2::read::XzDecoder::new(counted)),
        Format::TarZst => Box::new(zstd::Decoder::new(counted)?),
        _ => unreachable!("non-tar format routed to tar extractor"),
    };

    let mut tar = tar::Archive::new(decompressor);
    for entry in tar.entries()? {
        if progress::interrupted() {
            bail!("cancelled by user");
        }
        let mut entry = entry?;
        let path = entry.path()?;
        let name = path.to_string_lossy().to_string();
        let Some(outpath) = safe_join(staging, &name) else {
            progress.println(format!("skipping unsafe path: {name}"));
            continue;
        };

        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            fs::create_dir_all(&outpath)?;
            continue;
        }
        if let Some(parent) = outpath.parent() {
            fs::create_dir_all(parent)?;
        }

        if entry_type.is_symlink() || entry_type.is_hard_link() {
            // Links carry no data; let tar reproduce them faithfully.
            entry.unpack(&outpath)?;
            continue;
        }

        let size = entry.header().size().unwrap_or(0);
        progress.start_file(&name, size);
        let out = File::create(&outpath)
            .with_context(|| format!("creating {}", outpath.display()))?;
        let mut writer = CountingWriter::new(out, vec![progress.file_bar()]);
        io::copy(&mut entry, &mut writer)?;

        #[cfg(unix)]
        if let Ok(mode) = entry.header().mode() {
            set_unix_mode(&outpath, mode);
        }
    }
    Ok(())
}

fn extract_single(
    archive: &Path,
    staging: &Path,
    format: Format,
    progress: &Progress,
) -> Result<()> {
    let file = File::open(archive)?;
    // Both bars track the compressed input for a single stream, so the percent
    // is accurate even though the decompressed size is unknown up front.
    let counted = CountingReader::new(
        file,
        vec![progress.overall_bar(), progress.file_bar()],
    );
    let mut decompressor: Box<dyn Read> = match format {
        Format::Gz => Box::new(flate2::read::GzDecoder::new(counted)),
        Format::Bz2 => Box::new(bzip2::read::BzDecoder::new(counted)),
        Format::Xz => Box::new(xz2::read::XzDecoder::new(counted)),
        Format::Zst => Box::new(zstd::Decoder::new(counted)?),
        _ => unreachable!("non-single format routed to single extractor"),
    };

    let inner = format::archive_stem(archive);
    let inner = if inner.is_empty() { "output".to_string() } else { inner };
    let outpath = staging.join(&inner);

    progress.start_file(&inner, 0);
    let mut out = File::create(&outpath)
        .with_context(|| format!("creating {}", outpath.display()))?;
    io::copy(&mut decompressor, &mut out)?;
    Ok(())
}

/// Promotes the staging directory into its final location.
///
/// If the archive contained a single top-level entry it is moved directly into
/// `dest` (avoiding a redundant wrapper directory). Otherwise the contents are
/// placed inside `dest/<stem>/`.
fn finalize_staging(staging: &Path, dest: &Path, stem: &str) -> Result<Vec<PathBuf>> {
    let entries: Vec<_> = fs::read_dir(staging)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.path())
        .collect();

    if entries.len() == 1 {
        let only = &entries[0];
        let target = dest.join(only.file_name().unwrap());
        if !target.exists() {
            fs::rename(only, &target)?;
            return Ok(vec![target]);
        }
    }

    // Multiple entries, or a name clash: nest everything under dest/<stem>.
    let target = dest.join(if stem.is_empty() { "extracted" } else { stem });
    fs::create_dir_all(&target)?;
    let mut created = Vec::new();
    for entry in entries {
        let dst = target.join(entry.file_name().unwrap());
        move_into(&entry, &dst)?;
        created.push(dst);
    }
    Ok(created)
}

/// Moves `src` to `dst`, merging directories and overwriting files.
fn move_into(src: &Path, dst: &Path) -> Result<()> {
    if dst.exists() && src.is_dir() && dst.is_dir() {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            move_into(&entry.path(), &dst.join(entry.file_name()))?;
        }
        let _ = fs::remove_dir(src);
        Ok(())
    } else {
        if dst.exists() {
            if dst.is_dir() {
                fs::remove_dir_all(dst)?;
            } else {
                fs::remove_file(dst)?;
            }
        }
        fs::rename(src, dst)
            .with_context(|| format!("moving into {}", dst.display()))?;
        Ok(())
    }
}

fn unique_staging(dest: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    dest.join(format!(".pak-staging-{pid}-{nanos}"))
}

#[cfg(unix)]
fn set_unix_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}
