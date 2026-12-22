# Notes

## Cli & Options
- crate::main::run
  - let buildOptions, themeOptions =  cli.resolve(cwd)
  - let files: Map<String, `Vec<u8>`> = crate::main::build(buildOptions, themeOptions)
  - output::write(files)
- crate::options::cli.resolve(cwd)
  - cwd -> toml_file -> Config, including ThemeOverrides
  - Config + Cli -> BuildOptions
  - ThemeOverrides -> ThemeOptions

## Main Build Process

- crate::main::build
  - let root = options
  - let entry = source::prepate(root, input) //single, summary.typ
  - let world = SiteWorld::new(root, entry, options)
  - let compiled = typst::Compile(world)
  - let bundle = compiled.output
  - let pages = crate::inspect::pages(bundle)
  - let exported = crate::output::export(buldle)
  - let files = match options.mode
    - crate::assemble::assemble(exported, pages, themeOptions)
    - crate::output::with_metadata(exported, pages)
  - return files

## Prepare main.typ if not specified, and compile

- source::prepare(root: Path, input: Path)
  - if input is a file, use it as Entry and return
  - if input is the root dir, discover and generate the index typ file.
- TODO: discover and generate
- SiteWorld::new(root, entry, options)
  - satisy typst's world spec
- typst::Compile(world)

## Output Bundle from Typst

`typst::compile<Bundle>(&world)` returns a `Warned<Result<Bundle, EcoVec<SourceDiagnostic>>`. `Warned` wraps warning around result. with `compiled.output.map_err()?` we extract a `Bundle`.

```rust
pub struct Bundle {
    pub files: Arc<IndexMap<VirtualPath, BundleFile, FxBuildHasher>>,
    pub introspector: Arc<BundleIntrospector>,
}
```

- `VirutalPath` is the path that compiled file stays, basically `Vec<String>`
- `BundleFile` is the file content,
- `FxBuildHasher` is the hash algorithm.

## Inpect Bundle for metadata

```rust
pub fn pages(bundle: &Bundle) -> Vec<Page>;
pub struct Page {
    pub path: String, // page path
    pub kind: PageKind, // currently only `page`, to match the template type.
    pub title: Option<String>,
    pub navigation: Option<Navigation>, // titles, for url jump
    pub metadata: Vec<Metadata>, // toml object, for now
    pub toc: Vec<Heading>, // in-page toc
    pub code: Vec<Code>, // code blocks
}
```

Then `crate::output::export` calls `typst_bundle::export(bundle)` which basically converts in-memory dom to html `Vec<u8>`s.

## Output in raw mode

`crate::output::with_metadata` adds metadata jsons aside of html

## Output with theme
