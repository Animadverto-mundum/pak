//! pak: pack, compress and extract all common archive formats.

mod cli;
mod compress;
mod extract;
mod filter;
mod format;
mod list;
mod password;
mod progress;
mod source;
mod util;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cli::{Cli, Command};

fn main() -> ExitCode {
    progress::install_interrupt_handler();

    // `pak --help` (with no subcommand) prints the full help of every
    // subcommand; `pak -h` keeps clap's concise summary.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.len() == 1 && raw[0] == "--help" {
        print_full_help();
        return ExitCode::SUCCESS;
    }

    let cli = Cli::parse();
    let result = match &cli.command {
        Command::Compress(args) => compress::run(args),
        Command::Extract(args) => extract::run(args),
        Command::List(args) => list::run(args),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if progress::interrupted() {
                eprintln!("\nCancelled. No partial output was kept.");
                // 130 is the conventional exit code for SIGINT.
                ExitCode::from(130)
            } else {
                eprintln!("error: {err:#}");
                ExitCode::FAILURE
            }
        }
    }
}

/// Renders the top-level long help followed by each subcommand's long help.
fn print_full_help() {
    let mut root = Cli::command();
    let _ = root.print_long_help();
    println!();

    let subs: Vec<clap::Command> = root.get_subcommands().cloned().collect();
    for mut sub in subs {
        if sub.get_name() == "help" {
            continue;
        }
        let bin_name = format!("pak {}", sub.get_name());
        sub = sub.bin_name(bin_name);
        println!("\n========================================");
        let _ = sub.print_long_help();
        println!();
    }
}
