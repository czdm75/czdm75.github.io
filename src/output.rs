use crate::inspect::Page;
use crate::options::{BuildOptions, CodeRenderer, MathFormat};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::Path};
use typst::diag::SourceResult;
use typst_bundle::Bundle;

pub fn export(bundle: &Bundle) -> SourceResult<BTreeMap<String, Vec<u8>>> {
    let exported = typst_bundle::export(bundle, &Default::default())?;
    Ok(exported
        .into_iter()
        .map(|(path, bytes)| {
            (
                path.get_without_slash().to_string(),
                bytes.as_slice().to_vec(),
            )
        })
        .collect())
}

pub fn with_metadata(
    mut exported: BTreeMap<String, Vec<u8>>,
    pages: &[Page],
) -> Result<BTreeMap<String, Vec<u8>>> {
    for page in pages {
        let path = Path::new(&page.path).with_extension("json");
        let key = path
            .to_str()
            .with_context(|| format!("non-UTF-8 metadata path: {}", path.display()))?;
        ensure!(
            !exported.contains_key(key),
            "metadata output conflicts with bundle file: {key}"
        );
        let bytes = serde_json::to_vec_pretty(page)
            .with_context(|| format!("serialize metadata for {}", page.path))?;
        exported.insert(key.to_owned(), bytes);
    }
    Ok(exported)
}

pub fn write(files: &BTreeMap<String, Vec<u8>>, output: &Path) -> Result<()> {
    create_directory(output)?;
    for (path, bytes) in files {
        let dest = output.join(path);
        if let Some(parent) = dest.parent() {
            create_directory(parent)?;
        }
        fs::write(&dest, bytes).with_context(|| format!("write output file {}", dest.display()))?;
    }
    Ok(())
}

fn create_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("create output directory {}", path.display()))
}

pub fn report(pages: &[Page], options: &BuildOptions) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&Report {
        math: options.math,
        code_renderer: options.code_renderer,
        code_theme: options.code_theme.as_deref(),
        pages,
    })
}

#[derive(Serialize)]
struct Report<'a> {
    math: MathFormat,
    code_renderer: CodeRenderer,
    code_theme: Option<&'a Path>,
    pages: &'a [Page],
}
