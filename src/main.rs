mod assemble;
mod inspect;
mod options;
mod output;
mod source;
mod theme;
mod world;

use crate::options::{Cli, Mode, Options, OptionsError};
use crate::world::SiteWorld;
use clap::Parser;
use std::{
    collections::BTreeMap,
    error::Error,
    io,
    path::{Path, PathBuf},
    process::ExitCode,
};
use typst::diag::SourceDiagnostic;
use typst_bundle::Bundle;

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("locate current directory")]
    CurrentDir(#[source] io::Error),
    #[error("resolve current directory {path}")]
    Canonicalize { path: PathBuf, source: io::Error },
    #[error("resolve build options")]
    Options(#[from] OptionsError),
    #[error(transparent)]
    Build(#[from] BuildError),
    #[error(transparent)]
    Write(#[from] output::WriteError),
}

#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error("prepare Typst entry")]
    Source(#[from] source::SourceError),
    #[error("initialize Typst world")]
    World(#[from] OptionsError),
    #[error("compile Typst bundle\n{0:#?}")]
    Compile(Vec<SourceDiagnostic>),
    #[error("export Typst bundle\n{0:#?}")]
    Export(Vec<SourceDiagnostic>),
    #[error("assemble site")]
    Assemble(#[from] assemble::AssembleError),
    #[error("prepare raw page metadata")]
    Metadata(#[from] output::MetadataError),
    #[error("serialize ssg-report.json")]
    Report(#[source] serde_json::Error),
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            let mut cause = error.source();
            while let Some(error) = cause {
                eprintln!("  caused by: {error}");
                cause = error.source();
            }
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), CliError> {
    let cwd = std::env::current_dir().map_err(CliError::CurrentDir)?;
    let cwd = cwd
        .canonicalize()
        .map_err(|source| CliError::Canonicalize { path: cwd, source })?;
    let options = cli.resolve(&cwd)?;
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
fn build(options: &Options, root: &Path) -> Result<BTreeMap<String, Vec<u8>>, BuildError> {
    let project_root = &options.project_root;
    let entry = source::prepare(project_root, root)?;
    let world = SiteWorld::new(project_root, entry.id, entry.generated, options)?;
    let compiled = typst::compile::<Bundle>(&world);
    for warning in compiled.warnings {
        eprintln!("warning: {}", warning.message);
    }
    let bundle = compiled
        .output
        .map_err(|errors| BuildError::Compile(errors.into_iter().collect()))?;
    let pages = inspect::pages(&bundle);
    let exported = output::export(&bundle)
        .map_err(|errors| BuildError::Export(errors.into_iter().collect()))?;
    let mut files = match options.mode {
        Mode::Site => assemble::assemble(exported, &pages, &options.theme)?,
        Mode::Raw => output::with_metadata(exported, &pages)?,
    };
    if options.report {
        files.insert(
            "ssg-report.json".into(),
            output::report(&pages, options).map_err(BuildError::Report)?,
        );
    }
    Ok(files)
}
