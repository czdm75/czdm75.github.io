use crate::inspect::Page;
use crate::options::{CodeRenderer, MathFormat, Options};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};
use typst::diag::SourceResult;
use typst_bundle::Bundle;

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("{0}")]
    Invalid(String),
    #[error("serialize metadata for {path}")]
    Serialize {
        path: String,
        source: serde_json::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("create output directory {path}")]
    Directory { path: PathBuf, source: io::Error },
    #[error("write output file {path}")]
    File { path: PathBuf, source: io::Error },
}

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
) -> Result<BTreeMap<String, Vec<u8>>, MetadataError> {
    for page in pages {
        let path = Path::new(&page.path).with_extension("json");
        let key = path.to_str().ok_or_else(|| {
            MetadataError::Invalid(format!("non-UTF-8 metadata path: {}", path.display()))
        })?;
        if exported.contains_key(key) {
            return Err(MetadataError::Invalid(format!(
                "metadata output conflicts with bundle file: {key}"
            )));
        }
        let bytes = serde_json::to_vec_pretty(page).map_err(|source| MetadataError::Serialize {
            path: page.path.clone(),
            source,
        })?;
        exported.insert(key.to_owned(), bytes);
    }
    Ok(exported)
}

pub fn write(files: &BTreeMap<String, Vec<u8>>, output: &Path) -> Result<(), WriteError> {
    create_directory(output)?;
    for (path, bytes) in files {
        let dest = output.join(path);
        if let Some(parent) = dest.parent() {
            create_directory(parent)?;
        }
        fs::write(&dest, bytes).map_err(|source| WriteError::File { path: dest, source })?;
    }
    Ok(())
}

fn create_directory(path: &Path) -> Result<(), WriteError> {
    fs::create_dir_all(path).map_err(|source| WriteError::Directory {
        path: path.to_owned(),
        source,
    })
}

pub fn report(pages: &[Page], options: &Options) -> Result<Vec<u8>, serde_json::Error> {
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
