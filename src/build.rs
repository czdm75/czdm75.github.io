use crate::{
    assemble, inspect,
    options::{BuildOptions, Mode},
    output, source,
    theme::ThemeOptions,
    world::SiteWorld,
};
use anyhow::{Context, Result, anyhow};
use std::collections::BTreeMap;
use typst_bundle::Bundle;

/// Build all output files in memory from a content directory, summary, or bundle entry.
pub fn build(options: &BuildOptions, theme: &ThemeOptions) -> Result<BTreeMap<String, Vec<u8>>> {
    let project_root = &options.project_root;
    let entry = source::prepare(project_root, &options.input).context("prepare Typst entry")?;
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
