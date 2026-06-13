//! Archive creation for every supported format.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use bzip2::write::BzEncoder;
use flate2::write::GzEncoder;
use sevenz_rust2::{
    AesEncoderOptions, Password, SevenZArchiveEntry, SevenZMethod, SevenZWriter,
};
use xz2::write::XzEncoder;
use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipWriter};

use crate::cli::CompressArgs;
use crate::format::Format;
use crate::filter::PathFilter;
use crate::password;
use crate::progress::{self, CountingReader, Progress};
use crate::source::{self, Sources};
use crate::util::ScopedPath;

/// Entry point for `pak c`.
pub fn run(args: &CompressArgs) -> Result<()> {
    let format = Format::from_path(&args.output).with_context(|| {
        format!("unrecognised archive extension: {}", args.output.display())
    })?;

    let password = password::resolve_for_create(&args.password)?;
    if password.is_some() && !format.supports_password() {
        bail!(
            "--password is only supported for .zip and .7z, not {}",
            format.label()
        );
    }

    if args.output.exists() && !args.force {
        bail!(
            "output already exists: {} (pass -f to overwrite)",
            args.output.display()
        );
    }

    let filter = PathFilter::new(&args.include, &args.exclude)?;
    let sources = source::collect(&args.inputs, &filter)?;

    if format.is_single_stream() {
        let files = sources.items.iter().filter(|i| !i.is_dir).count();
        if files != 1 || sources.items.iter().any(|i| i.is_dir) {
            bail!(
                "{} stores a single file; use tar.{} to bundle multiple files or directories",
                format.label(),
                format.label()
            );
        }
    }

    // Build into a sibling temp file and rename on success so an interrupted
    // run never leaves a corrupt archive at the final path.
    let partial = partial_path(&args.output);
    let mut guard = ScopedPath::new(partial.clone());
    let file =
        File::create(&partial).with_context(|| format!("creating {}", partial.display()))?;

    let progress = Progress::new(sources.total_bytes);

    let result = match format {
        Format::Zip => write_zip(&sources, file, &password, args.level, &progress),
        Format::SevenZ => write_7z(&sources, file, &password, &progress),
        Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => {
            write_single(&sources, file, format, args.level, &progress)
        }
        _ => write_tar_family(&sources, file, format, args.level, &progress),
    };

    progress.finish_and_clear();
    result?;

    fs::rename(&partial, &args.output)
        .with_context(|| format!("finalising {}", args.output.display()))?;
    guard.disarm();

    let size = fs::metadata(&args.output).map(|m| m.len()).unwrap_or(0);
    let file_count = sources.items.iter().filter(|i| !i.is_dir).count();
    println!(
        "Created {} ({}, {} file{})",
        args.output.display(),
        human_bytes(size),
        file_count,
        if file_count == 1 { "" } else { "s" }
    );
    Ok(())
}

fn write_tar_family(
    sources: &Sources,
    file: File,
    format: Format,
    level: Option<i64>,
    progress: &Progress,
) -> Result<()> {
    match format {
        Format::Tar => {
            let mut w = build_tar(sources, file, progress)?;
            w.flush()?;
        }
        Format::TarGz => {
            let enc = GzEncoder::new(file, flate2::Compression::new(gzip_level(level)?));
            build_tar(sources, enc, progress)?.finish()?;
        }
        Format::TarBz2 => {
            let enc = BzEncoder::new(file, bzip2::Compression::new(bzip2_level(level)?));
            build_tar(sources, enc, progress)?.finish()?;
        }
        Format::TarXz => {
            let enc = XzEncoder::new(file, xz_level(level)?);
            build_tar(sources, enc, progress)?.finish()?;
        }
        Format::TarZst => {
            let enc = zstd::Encoder::new(file, zstd_level(level)?)?;
            build_tar(sources, enc, progress)?.finish()?;
        }
        _ => unreachable!("non-tar format routed to tar writer"),
    }
    Ok(())
}

/// Streams every item into a tar builder, returning the (still open) inner
/// writer so the caller can finalise the compression layer.
fn build_tar<W: Write>(sources: &Sources, writer: W, progress: &Progress) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    builder.follow_symlinks(false);

    for item in &sources.items {
        if progress::interrupted() {
            bail!("cancelled by user");
        }
        if item.is_dir {
            let meta = fs::metadata(&item.path)?;
            let mut header = tar::Header::new_gnu();
            header.set_metadata(&meta);
            header.set_size(0);
            header.set_entry_type(tar::EntryType::Directory);
            let name = format!("{}/", item.name);
            builder.append_data(&mut header, &name, io::empty())?;
        } else {
            progress.start_file(&item.name, item.size);
            let file = File::open(&item.path)
                .with_context(|| format!("opening {}", item.path.display()))?;
            let meta = file.metadata()?;
            let mut header = tar::Header::new_gnu();
            header.set_metadata(&meta);
            header.set_size(item.size);
            let reader =
                CountingReader::new(file, vec![progress.overall_bar(), progress.file_bar()]);
            builder.append_data(&mut header, &item.name, reader)?;
        }
    }

    Ok(builder.into_inner()?)
}

fn write_single(
    sources: &Sources,
    file: File,
    format: Format,
    level: Option<i64>,
    progress: &Progress,
) -> Result<()> {
    let item = sources
        .items
        .iter()
        .find(|i| !i.is_dir)
        .expect("single-stream input validated earlier");

    progress.start_file(&item.name, item.size);
    let src =
        File::open(&item.path).with_context(|| format!("opening {}", item.path.display()))?;
    let mut reader =
        CountingReader::new(src, vec![progress.overall_bar(), progress.file_bar()]);

    match format {
        Format::Gz => {
            let mut enc = GzEncoder::new(file, flate2::Compression::new(gzip_level(level)?));
            io::copy(&mut reader, &mut enc)?;
            enc.finish()?;
        }
        Format::Bz2 => {
            let mut enc = BzEncoder::new(file, bzip2::Compression::new(bzip2_level(level)?));
            io::copy(&mut reader, &mut enc)?;
            enc.finish()?;
        }
        Format::Xz => {
            let mut enc = XzEncoder::new(file, xz_level(level)?);
            io::copy(&mut reader, &mut enc)?;
            enc.finish()?;
        }
        Format::Zst => {
            let mut enc = zstd::Encoder::new(file, zstd_level(level)?)?;
            io::copy(&mut reader, &mut enc)?;
            enc.finish()?;
        }
        _ => unreachable!("non-single format routed to single writer"),
    }
    Ok(())
}

fn write_zip(
    sources: &Sources,
    file: File,
    password: &Option<String>,
    level: Option<i64>,
    progress: &Progress,
) -> Result<()> {
    let mut zip = ZipWriter::new(file);

    for item in &sources.items {
        if progress::interrupted() {
            bail!("cancelled by user");
        }
        let mut opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(unix_mode(&item.path))
            .large_file(item.size >= 0xFFFF_FFFF);
        if let Some(l) = level {
            opts = opts.compression_level(Some(l));
        }

        if item.is_dir {
            zip.add_directory(format!("{}/", item.name), opts)?;
            continue;
        }

        progress.start_file(&item.name, item.size);
        let opts = match password {
            Some(pw) => opts.with_aes_encryption(AesMode::Aes256, pw),
            None => opts,
        };
        zip.start_file(&item.name, opts)?;
        let src =
            File::open(&item.path).with_context(|| format!("opening {}", item.path.display()))?;
        let mut reader =
            CountingReader::new(src, vec![progress.overall_bar(), progress.file_bar()]);
        io::copy(&mut reader, &mut zip)?;
    }

    zip.finish()?;
    Ok(())
}

fn write_7z(
    sources: &Sources,
    file: File,
    password: &Option<String>,
    progress: &Progress,
) -> Result<()> {
    let mut writer = SevenZWriter::new(file).map_err(|e| anyhow!("7z: {e:?}"))?;

    if let Some(pw) = password {
        // Chain LZMA2 compression followed by AES-256 encryption so the result
        // stays readable by the official 7-Zip tools.
        writer.set_content_methods(vec![
            SevenZMethod::LZMA2.into(),
            AesEncoderOptions::new(Password::from(pw.as_str())).into(),
        ]);
    }

    for item in &sources.items {
        if progress::interrupted() {
            bail!("cancelled by user");
        }
        let entry = SevenZArchiveEntry::from_path(&item.path, item.name.clone());
        if item.is_dir {
            writer
                .push_archive_entry::<File>(entry, None)
                .map_err(|e| anyhow!("7z: {e:?}"))?;
        } else {
            progress.start_file(&item.name, item.size);
            let src = File::open(&item.path)
                .with_context(|| format!("opening {}", item.path.display()))?;
            let reader =
                CountingReader::new(src, vec![progress.overall_bar(), progress.file_bar()]);
            writer
                .push_archive_entry(entry, Some(reader))
                .map_err(|e| anyhow!("7z: {e:?}"))?;
        }
    }

    writer.finish().map_err(|e| anyhow!("7z: {e:?}"))?;
    Ok(())
}

fn partial_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(".pak-partial");
    PathBuf::from(name)
}

#[cfg(unix)]
fn unix_mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode())
        .unwrap_or(0o644)
}

#[cfg(not(unix))]
fn unix_mode(_path: &Path) -> u32 {
    0o644
}

fn gzip_level(level: Option<i64>) -> Result<u32> {
    let v = level.unwrap_or(6);
    if !(0..=9).contains(&v) {
        bail!("gzip level must be between 0 and 9");
    }
    Ok(v as u32)
}

fn bzip2_level(level: Option<i64>) -> Result<u32> {
    let v = level.unwrap_or(9);
    if !(1..=9).contains(&v) {
        bail!("bzip2 level must be between 1 and 9");
    }
    Ok(v as u32)
}

fn xz_level(level: Option<i64>) -> Result<u32> {
    let v = level.unwrap_or(6);
    if !(0..=9).contains(&v) {
        bail!("xz level must be between 0 and 9");
    }
    Ok(v as u32)
}

fn zstd_level(level: Option<i64>) -> Result<i32> {
    let v = level.unwrap_or(3);
    if !(1..=22).contains(&v) {
        bail!("zstd level must be between 1 and 22");
    }
    Ok(v as i32)
}

/// Formats a byte count for humans (e.g. `1.5 MiB`).
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
