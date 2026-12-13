use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use typst::foundations::{Repr, Str};
use typst::syntax::{FileId, RootedPath, VirtualPath, VirtualRoot};

fn relative_to<'a>(path: &'a Path, root: &Path) -> Result<&'a Path> {
    path.strip_prefix(root).with_context(|| {
        format!(
            "input must be inside project root: {} is outside {}",
            path.display(),
            root.display()
        )
    })
}

pub enum Entry {
    UserDefined(FileId),
    Generated { id: FileId, text: String },
}

pub fn prepare(root: &Path, input: &Path) -> Result<Entry> {
    let path = root.join(input);
    let input = path
        .canonicalize()
        .with_context(|| format!("input path {}", path.display()))?;
    if input.is_file() {
        return Ok(Entry::UserDefined(file_id(relative_to(&input, root)?)?));
    }
    let files = discover(&input, &input)?;
    ensure!(
        !files.is_empty(),
        "no Typst articles found in {}",
        input.display()
    );
    // The entry exists only in memory. No generated source is written into the repository.
    Ok(Entry::Generated {
        id: file_id(Path::new(".ssg-entry.typ"))?,
        text: generate(root, files)?,
    })
}

fn generate(root: &Path, files: BTreeMap<PathBuf, PathBuf>) -> Result<String> {
    let articles = files
        .into_iter()
        .map(|(route, file)| -> Result<String> {
            let source = format!("/{}", utf8(relative_to(&file, root)?)?);
            Ok(format!(
                "  (source: {}, output: {}),\n",
                literal(&source),
                literal(utf8(&route)?)
            ))
        })
        .collect::<Result<String>>()?;
    Ok(format!(
        "{}\n#let articles = (\n{articles});\n{}\n#bundle(articles, render)",
        include_str!("render.typ"),
        include_str!("bundle.typ")
    ))
}

fn discover(root: &Path, dir: &Path) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let mut files = BTreeMap::new();
    let read_context = || format!("read {}", dir.display());
    for entry in fs::read_dir(dir).with_context(read_context)? {
        let entry = entry.with_context(read_context)?;
        let kind = entry.file_type().with_context(read_context)?;
        let path = entry.path();
        let discovered = if kind.is_dir() {
            discover(root, &path)?
        } else if kind.is_file()
            && matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("typ" | "typst")
            )
        {
            let route = relative_to(&path, root)?
                .with_extension("")
                .join("index.html");
            BTreeMap::from([(route, path)])
        } else {
            continue;
        };
        for (route, source) in discovered {
            if files.insert(route.clone(), source).is_some() {
                bail!("duplicate article route: {}", route.display());
            }
        }
    }
    Ok(files)
}
fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("non-UTF-8 source path: {}", path.display()))
}
fn file_id(path: &Path) -> Result<FileId> {
    let virtual_path = VirtualPath::new(utf8(path)?)
        .with_context(|| format!("invalid Typst source path {}", path.display()))?;
    Ok(RootedPath::new(VirtualRoot::Project, virtual_path).intern())
}
fn literal(text: &str) -> String {
    Str::from(text).repr().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_sorted_articles_and_rejects_route_collisions() -> Result<()> {
        let root = std::env::temp_dir().join(format!("ssg-discovery-{}", std::process::id()));
        fs::create_dir_all(root.join("content/nested"))?;
        fs::write(root.join("content/z.typst"), "= Z")?;
        fs::write(root.join("content/nested/a.typ"), "= A")?;
        fs::write(root.join("content/ignored.txt"), "ignored")?;
        let root = root.canonicalize()?;
        let Entry::Generated { text: source, .. } = prepare(&root, Path::new("content"))? else {
            bail!("expected a generated entry for a content directory");
        };
        assert!(source.find("nested/a.typ").unwrap() < source.find("z.typst").unwrap());
        assert!(source.contains("nested/a/index.html"));
        assert!(!source.contains("ignored.txt"));
        fs::write(root.join("content/z.typ"), "= Duplicate")?;
        let error = prepare(&root, Path::new("content")).err().unwrap();
        let route = Path::new("z").join("index.html");
        assert_eq!(
            error.to_string(),
            format!("duplicate article route: {}", route.display())
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
