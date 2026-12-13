mod assemble;
mod inspect;
mod options;
mod output;
mod source;
mod theme;
mod world;

use crate::{
    options::{BuildOptions, Cli, Mode, ThemeOptions},
    world::SiteWorld,
};
use anyhow::{Context, Result, anyhow};
use clap::Parser;
use std::{collections::BTreeMap, process::ExitCode};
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
    let (build_options, theme_options) = cli.resolve()?;
    let files = build(&build_options, &theme_options)?;
    output::write(&files, &build_options.output)?;
    println!(
        "Exported {} files to {}",
        files.len(),
        build_options.output.display()
    );
    Ok(())
}

/// Build all output files in memory from a content directory or bundle entry.
fn build(options: &BuildOptions, theme: &ThemeOptions) -> Result<BTreeMap<String, Vec<u8>>> {
    let project_root = &options.project_root;
    // single entry for typst main entrance, handwritten or generated
    let entry = source::prepare(project_root, &options.input).context("prepare Typst entry")?;
    let world = SiteWorld::new(project_root, entry, options).context("initialize Typst world")?;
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
        Mode::Site => assemble::assemble(exported, &pages, theme).context("assemble site")?,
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
