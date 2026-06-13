//! Listing archive contents (`pak l`).

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use sevenz_rust2::{Password, SevenZReader};
use zip::ZipArchive;

use crate::cli::ListArgs;
use crate::compress::human_bytes;
use crate::format::{self, Format};
use crate::password;

/// Entry point for `pak l`.
pub fn run(args: &ListArgs) -> Result<()> {
    let format = Format::from_path(&args.archive).with_context(|| {
        format!("unrecognised archive extension: {}", args.archive.display())
    })?;
    if !args.archive.exists() {
        bail!("archive not found: {}", args.archive.display());
    }
    let password = password::resolve_for_read(&args.password)?;

    let mut listing = Listing::default();
    match format {
        Format::Zip => list_zip(&args.archive, &mut listing)?,
        Format::SevenZ => list_7z(&args.archive, &password, &mut listing)?,
        Format::Gz | Format::Bz2 | Format::Xz | Format::Zst => {
            list_single(&args.archive, &mut listing)
        }
        _ => list_tar(&args.archive, format, &mut listing)?,
    }

    listing.print();
    Ok(())
}

#[derive(Default)]
struct Listing {
    rows: Vec<(u64, String)>,
    total_size: u64,
}

impl Listing {
    fn push(&mut self, size: u64, name: String) {
        self.total_size += size;
        self.rows.push((size, name));
    }

    fn print(&self) {
        println!("{:>12}  {}", "Size", "Name");
        for (size, name) in &self.rows {
            println!("{:>12}  {}", human_bytes(*size), name);
        }
        let files = self.rows.iter().filter(|(_, n)| !n.ends_with('/')).count();
        println!(
            "{:>12}  {} file{} ({} total)",
            "—",
            files,
            if files == 1 { "" } else { "s" },
            human_bytes(self.total_size)
        );
    }
}

fn list_zip(archive: &Path, listing: &mut Listing) -> Result<()> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(BufReader::new(file))?;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        let mut name = entry.name().to_string();
        if entry.is_dir() && !name.ends_with('/') {
            name.push('/');
        }
        if entry.encrypted() {
            name.push_str("  [encrypted]");
        }
        listing.push(entry.size(), name);
    }
    Ok(())
}

fn list_7z(archive: &Path, password: &Option<String>, listing: &mut Listing) -> Result<()> {
    let pw = password
        .as_deref()
        .map(Password::from)
        .unwrap_or_else(Password::empty);
    let reader = SevenZReader::open(archive, pw).map_err(|e| anyhow!("7z: {e:?}"))?;
    for entry in &reader.archive().files {
        let mut name = entry.name().to_string();
        if entry.is_directory() && !name.ends_with('/') {
            name.push('/');
        }
        listing.push(entry.size(), name);
    }
    Ok(())
}

fn list_tar(archive: &Path, format: Format, listing: &mut Listing) -> Result<()> {
    let file = File::open(archive)?;
    let decompressor: Box<dyn Read> = match format {
        Format::Tar => Box::new(file),
        Format::TarGz => Box::new(flate2::read::GzDecoder::new(file)),
        Format::TarBz2 => Box::new(bzip2::read::BzDecoder::new(file)),
        Format::TarXz => Box::new(xz2::read::XzDecoder::new(file)),
        Format::TarZst => Box::new(zstd::Decoder::new(file)?),
        _ => unreachable!("non-tar format routed to tar lister"),
    };
    let mut tar = tar::Archive::new(decompressor);
    for entry in tar.entries()? {
        let entry = entry?;
        let name = entry.path()?.to_string_lossy().to_string();
        let size = entry.header().size().unwrap_or(0);
        listing.push(size, name);
    }
    Ok(())
}

fn list_single(archive: &Path, listing: &mut Listing) {
    let inner = format::archive_stem(archive);
    let compressed = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    // The decompressed size is unknown without reading the whole stream; show
    // the compressed size instead.
    listing.push(compressed, format!("{inner}  (compressed size)"));
}
