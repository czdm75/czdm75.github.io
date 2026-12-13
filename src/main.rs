mod assemble;
mod build;
mod inspect;
mod options;
mod output;
mod source;
mod theme;
mod world;

use crate::{build::build, options::Cli};
use anyhow::{Context, Result};
use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            for cause in error.chain().skip(1) {
                eprintln!("  caused by: {cause}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir().context("locate current directory")?;
    let cwd = cwd
        .canonicalize()
        .with_context(|| format!("resolve current directory {}", cwd.display()))?;
    let (options, theme) = cli.resolve(&cwd).context("resolve build options")?;
    let files = build(&options, &theme)?;
    output::write(&files, &options.output)?;
    println!(
        "Exported {} files to {}",
        files.len(),
        options.output.display()
    );
    Ok(())
}
