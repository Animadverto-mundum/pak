//! Command-line interface definition (clap).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "pak",
    version,
    about = "Pack, compress and extract all common archive formats",
    long_about = "pak creates and extracts zip, 7z, tar and tar.{gz,bz2,xz,zst} archives \
(and bare gz/bz2/xz/zst streams) with dual progress bars, glob filters and \
tool-compatible password protection for zip and 7z."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Create an archive (format inferred from the output extension).
    #[command(visible_alias = "c")]
    Compress(CompressArgs),

    /// Extract an archive.
    #[command(visible_alias = "x")]
    Extract(ExtractArgs),

    /// List the contents of an archive.
    #[command(visible_alias = "l")]
    List(ListArgs),
}

#[derive(Args, Debug)]
pub struct CompressArgs {
    /// Output archive path; its extension selects the format.
    pub output: PathBuf,

    /// Files and directories to add (relative paths are preserved).
    #[arg(required = true, value_name = "PATH")]
    pub inputs: Vec<PathBuf>,

    /// Encrypt with a password (zip/7z only). Put `-p` last for an interactive
    /// prompt, or pass the value inline, e.g. `-p secret` / `-p=secret`.
    #[arg(short = 'p', long, value_name = "PASSWORD", num_args = 0..=1, default_missing_value = "")]
    pub password: Option<String>,

    /// Compression level (codec specific, e.g. gzip 0-9, zstd 1-22, xz 0-9).
    #[arg(short = 'l', long, value_name = "N")]
    pub level: Option<i64>,

    /// Only add paths matching this glob (repeatable).
    #[arg(long, value_name = "GLOB")]
    pub include: Vec<String>,

    /// Skip paths matching this glob (repeatable).
    #[arg(long, value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Overwrite the output file if it already exists.
    #[arg(short = 'f', long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct ExtractArgs {
    /// Archive to extract.
    pub archive: PathBuf,

    /// Destination directory (created if missing; defaults to the current dir).
    #[arg(short = 'C', long = "directory", value_name = "DIR")]
    pub directory: Option<PathBuf>,

    /// Password for an encrypted archive. Put `-p` last to be prompted.
    #[arg(short = 'p', long, value_name = "PASSWORD", num_args = 0..=1, default_missing_value = "")]
    pub password: Option<String>,
}

#[derive(Args, Debug)]
pub struct ListArgs {
    /// Archive to inspect.
    pub archive: PathBuf,

    /// Password for an encrypted archive (only needed for 7z with an
    /// encrypted header).
    #[arg(short = 'p', long, value_name = "PASSWORD", num_args = 0..=1, default_missing_value = "")]
    pub password: Option<String>,
}
