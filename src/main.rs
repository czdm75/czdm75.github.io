mod assemble;
mod inspect;
mod options;
mod output;
mod source;
mod theme;
mod world;

use crate::options::{Cli, Mode, Options};
use crate::world::SiteWorld;
use anyhow::{Context, Result, anyhow};
use clap::Parser;
use std::{collections::BTreeMap, path::Path, process::ExitCode};
use typst_bundle::Bundle;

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
    let options = cli.resolve(&cwd).context("resolve build options")?;
    let files = build(&options, &options.input)?;
    output::write(&files, &options.output)?;
    println!(
        "Exported {} files to {}",
        files.len(),
        options.output.display()
    );
    Ok(())
}

/// Build all output files in memory from a content directory, summary, or bundle entry.
fn build(options: &Options, root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let project_root = &options.project_root;
    let entry = source::prepare(project_root, root).context("prepare Typst entry")?;
    let world = SiteWorld::new(project_root, entry.id, entry.generated, options)
        .context("initialize Typst world")?;
    let compiled = typst::compile::<Bundle>(&world);
    for warning in compiled.warnings {
        eprintln!("warning: {}", warning.message);
    }
    let bundle = compiled
        .output
        .map_err(|errors| anyhow!("compile Typst bundle\n{errors:#?}"))?;
    let pages = inspect::pages(&bundle);
    let exported =
        output::export(&bundle).map_err(|errors| anyhow!("export Typst bundle\n{errors:#?}"))?;
    let mut files = match options.mode {
        Mode::Site => {
            assemble::assemble(exported, &pages, &options.theme).context("assemble site")?
        }
        Mode::Raw => {
            output::with_metadata(exported, &pages).context("prepare raw page metadata")?
        }
    };
    if options.report {
        files.insert(
            "ssg-report.json".into(),
            output::report(&pages, options).context("serialize ssg-report.json")?,
        );
    }
    Ok(files)
}
