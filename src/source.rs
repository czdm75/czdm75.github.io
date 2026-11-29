use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};
use typst::foundations::{Repr, Str};
use typst::syntax::{FileId, PathError, RootedPath, VirtualPath, VirtualRoot};

type Result<T> = std::result::Result<T, SourceError>;

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("{0}")]
    Invalid(String),
    #[error("input path {path}")]
    InputPath { path: PathBuf, source: io::Error },
    #[error("read {path}")]
    ReadDirectory { path: PathBuf, source: io::Error },
    #[error("invalid Typst source path")]
    VirtualPath(#[from] PathError),
}

fn relative_to<'a>(path: &'a Path, root: &Path) -> Result<&'a Path> {
    path.strip_prefix(root).map_err(|_| {
        SourceError::Invalid(format!(
            "input must be inside project root: {} is outside {}",
            path.display(),
            root.display()
        ))
    })
}

pub struct Entry {
    pub id: FileId,
    pub generated: Option<String>,
}

pub fn prepare(root: &Path, input: &Path) -> Result<Entry> {
    let path = root.join(input);
    let input = path
        .canonicalize()
        .map_err(|source| SourceError::InputPath { path, source })?;
    let relative = relative_to(&input, root)?;
    let input = if input.is_file() && input.file_name().is_some_and(|name| name == "summary.typ") {
        input.parent().ok_or_else(|| {
            SourceError::Invalid(format!(
                "summary has no parent directory: {}",
                input.display()
            ))
        })?
    } else if input.is_file() {
        return Ok(Entry {
            id: file_id(relative)?,
            generated: None,
        });
    } else {
        &input
    };
    let files = discover(input, input)?;
    if files.is_empty() && !input.join("summary.typ").is_file() {
        return Err(SourceError::Invalid(format!(
            "no Typst articles found in {}",
            input.display()
        )));
    }
    // The entry exists only in memory. No generated source is written into the repository.
    Ok(Entry {
        id: file_id(Path::new(".ssg-entry.typ"))?,
        generated: Some(generate(root, input, files)?),
    })
}

fn generate(root: &Path, input: &Path, files: BTreeMap<PathBuf, PathBuf>) -> Result<String> {
    let articles = files
        .into_iter()
        .map(|(route, file)| -> Result<String> {
            let source = format!("/{}", utf8(relative_to(&file, root)?)?);
            Ok(format!(
                "  (source: {}, output: {}, path: {}),\n",
                literal(&source),
                literal(utf8(&route)?),
                literal(utf8(relative_to(&file, input)?)?)
            ))
        })
        .collect::<Result<String>>()?;
    let summary = input.join("summary.typ");
    let selection = if summary.is_file() {
        format!(
            "{}\n#import {}: summary\n#let articles = select-summary(summary, articles)\n",
            include_str!("summary.typ"),
            literal(&format!("/{}", utf8(relative_to(&summary, root)?)?)),
        )
    } else {
        String::new()
    };
    Ok(format!(
        "{}\n#let articles = (\n{articles});\n{selection}{}",
        include_str!("render.typ"),
        include_str!("bundle.typ")
    ))
}

fn discover(root: &Path, dir: &Path) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let mut files = BTreeMap::new();
    let read_error = |source| SourceError::ReadDirectory {
        path: dir.to_owned(),
        source,
    };
    for entry in fs::read_dir(dir).map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let kind = entry.file_type().map_err(read_error)?;
        let path = entry.path();
        let discovered = if kind.is_dir() {
            discover(root, &path)?
        } else if path == root.join("summary.typ") {
            continue;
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
                return Err(SourceError::Invalid(format!(
                    "duplicate article route: {}",
                    route.display()
                )));
            }
        }
    }
    Ok(files)
}
fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| SourceError::Invalid(format!("non-UTF-8 source path: {}", path.display())))
}
fn file_id(path: &Path) -> Result<FileId> {
    Ok(RootedPath::new(VirtualRoot::Project, VirtualPath::new(utf8(path)?)?).intern())
}
fn literal(text: &str) -> String {
    Str::from(text).repr().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn discovers_sorted_articles_and_rejects_route_collisions() -> Result<()> {
        let root = std::env::temp_dir().join(format!("ssg-discovery-{}", std::process::id()));
        fs::create_dir_all(root.join("content/nested"))?;
        fs::write(root.join("content/z.typst"), "= Z")?;
        fs::write(root.join("content/nested/a.typ"), "= A")?;
        fs::write(root.join("content/ignored.txt"), "ignored")?;
        let root = root.canonicalize()?;
        let entry = prepare(&root, Path::new("content"))?;
        let source = entry.generated.unwrap();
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
