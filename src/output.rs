use crate::inspect::{self, Page};
use anyhow::{Context, Result, anyhow, ensure};
use std::{collections::BTreeMap, fs, path::Path};
use typst_bundle::Bundle;

pub type Export = (Vec<(Page, String)>, BTreeMap<String, Vec<u8>>);

pub fn export(bundle: &Bundle) -> Result<Export> {
    let exported = typst_bundle::export(bundle, &Default::default())
        .map_err(|errors| anyhow!("export Typst bundle\n{errors:#?}"))?;
    let mut pages = Vec::new();
    let mut assets = BTreeMap::new();
    ensure!(
        bundle.files.len() == exported.len(),
        "incomplete Typst export"
    );
    for ((path, inspected), (output_path, bytes)) in inspect::files(bundle).zip(exported) {
        ensure!(
            path == &output_path,
            "unexpected Typst export order at {}",
            path.get_without_slash()
        );
        let bytes = bytes.as_slice().to_vec();
        if let Some((page, _document)) = inspected {
            let html = String::from_utf8(bytes)
                .with_context(|| format!("invalid UTF-8 in page HTML for {}", page.path))?;
            pages.push((page, html));
        } else {
            assets.insert(path.get_without_slash().to_string(), bytes);
        }
    }
    Ok((pages, assets))
}

pub fn with_metadata((pages, assets): Export) -> Result<BTreeMap<String, Vec<u8>>> {
    let metadata = pages
        .iter()
        .map(|(page, _)| -> Result<_> {
            let path = Path::new(&page.path).with_extension("json");
            let key = path
                .to_str()
                .with_context(|| format!("non-UTF-8 metadata path: {}", path.display()))?;
            ensure!(
                !assets.contains_key(key),
                "metadata output conflicts with bundle file: {key}"
            );
            let bytes = serde_json::to_vec_pretty(page)
                .with_context(|| format!("serialize metadata for {}", page.path))?;
            Ok((key.to_owned(), bytes))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    ensure!(
        metadata.len() == pages.len(),
        "multiple pages share a metadata output path"
    );
    let html = pages
        .into_iter()
        .map(|(page, html)| (page.path, html.into_bytes()));
    Ok(assets.into_iter().chain(html).chain(metadata).collect())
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
