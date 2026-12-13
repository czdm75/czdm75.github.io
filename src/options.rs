//! Configuration sources and how they combine:
//!
//! ```text
//! TOML file ---------> Config
//!                      `-- theme: ThemeOptions (the [theme] section)
//!
//! Command-line args -> Cli
//!                      `-- theme: ThemeOverrides (the theme flags)
//!
//! Config       + Cli       ---------> BuildOptions
//! Config.theme + Cli.theme ---------> ThemeOptions
//! ```
//!
//! `Config` supplies defaults for omitted TOML fields. CLI flags take precedence
//! when resolving build settings and applying theme overrides.

use crate::theme::set_option;
use anyhow::{Context, Result};
use clap::{Args, Parser, ValueEnum};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use typst::foundations::{Bytes, Dict, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum MathFormat {
    Mathml,
    Svg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum CodeRenderer {
    Typst,
    HighlightJs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Site,
    Raw,
}

/// Configuration file schema.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Config {
    mode: Mode,
    input: PathBuf,
    output: PathBuf,
    math: MathFormat,
    code_renderer: CodeRenderer,
    code_theme: Option<PathBuf>,
    report: bool,
    theme: ThemeOptions,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Site,
            input: "content".into(),
            output: "public".into(),
            math: MathFormat::Mathml,
            code_renderer: CodeRenderer::Typst,
            code_theme: None,
            report: false,
            theme: ThemeOptions::default(),
        }
    }
}

impl Config {
    fn load(root: &Path, explicit_path: Option<&Path>) -> Result<Self> {
        let path = root.join(explicit_path.unwrap_or(Path::new("typst-ssg.toml")));
        match fs::read_to_string(&path) {
            Ok(source) => Self::parse_toml(&source, &path),
            Err(error) if explicit_path.is_none() && error.kind() == io::ErrorKind::NotFound => {
                Ok(Self::default())
            }
            Err(error) => Err(error).with_context(|| format!("read config {}", path.display())),
        }
    }

    /// Parse the file and resolve its paths relative to the directory containing it.
    fn parse_toml(source: &str, path: &Path) -> Result<Self> {
        let mut config: Self =
            toml::from_str(source).with_context(|| format!("parse config {}", path.display()))?;
        let base = path
            .parent()
            .with_context(|| format!("config has no parent directory: {}", path.display()))?;
        config.input = base.join(config.input);
        config.output = base.join(config.output);
        config.code_theme = config.code_theme.map(|path| base.join(path));
        config.theme.directory = config.theme.directory.map(|path| base.join(path));
        Ok(config)
    }
}

#[derive(Debug)]
pub struct BuildOptions {
    pub project_root: PathBuf,
    pub mode: Mode,
    pub input: PathBuf,
    pub output: PathBuf,
    pub math: MathFormat,
    pub code_renderer: CodeRenderer,
    pub code_theme: Option<PathBuf>,
    pub report: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ThemeOptions {
    pub name: String,
    pub directory: Option<PathBuf>,
    pub options: toml::Table,
}

impl Default for ThemeOptions {
    fn default() -> Self {
        Self {
            name: "default".into(),
            directory: None,
            options: toml::Table::new(),
        }
    }
}

#[derive(Debug, Default, Args)]
struct ThemeOverrides {
    #[arg(long, help = "Override [theme].name.")]
    theme: Option<String>,
    /// Directory containing a runtime theme.toml manifest.
    #[arg(long)]
    theme_dir: Option<PathBuf>,
    /// Compatibility alias for theme.options.site-tree.
    #[arg(long, action = clap::ArgAction::Set)]
    site_tree: Option<bool>,
    /// Compatibility alias for theme.options.toc.enabled.
    #[arg(long, action = clap::ArgAction::Set)]
    toc: Option<bool>,
    /// Compatibility alias for theme.options.toc.mode.
    #[arg(long)]
    toc_mode: Option<String>,
    /// Set a theme option using a dotted KEY and a TOML VALUE, e.g. toc.enabled=false.
    #[arg(long = "theme-option", value_name = "KEY=VALUE")]
    options: Vec<String>,
}

#[derive(Debug, Parser)]
#[command(version, about = "Compile a Typst bundle and inspect its pages")]
pub struct Cli {
    /// TOML configuration; otherwise load typst-ssg.toml in the current directory if present.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Assemble site pages, or export raw HTML and metadata.
    #[arg(long, value_enum)]
    mode: Option<Mode>,
    #[command(flatten)]
    theme: ThemeOverrides,
    /// Content directory or an explicit Typst bundle entry point.
    #[arg(long)]
    input: Option<PathBuf>,
    /// Directory for exported files.
    #[arg(long)]
    output: Option<PathBuf>,
    /// Format for equations in the HTML output.
    #[arg(long, value_enum)]
    math: Option<MathFormat>,
    /// Typst colors, or uncolored HTML for future highlight.js processing.
    #[arg(long, value_enum)]
    code_renderer: Option<CodeRenderer>,
    /// Typst .tmTheme file; reserved in highlight-js mode.
    #[arg(long)]
    code_theme: Option<PathBuf>,
    /// Write ssg-report.json; use --report=false to override a configured true.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true", action = clap::ArgAction::Set)]
    report: Option<bool>,
}

impl Cli {
    pub fn resolve(self) -> Result<(BuildOptions, ThemeOptions)> {
        let cwd = std::env::current_dir().context("locate current directory")?;
        let root = cwd
            .canonicalize()
            .with_context(|| format!("resolve current directory {}", cwd.display()))?;
        self.resolve_from(&root).context("resolve build options")
    }

    fn resolve_from(self, root: &Path) -> Result<(BuildOptions, ThemeOptions)> {
        let config = Config::load(root, self.config.as_deref())?;
        let build = self.resolve_build_options(root, &config);
        let theme = self.theme.resolve(config.theme)?;
        Ok((build, theme))
    }

    fn resolve_build_options(&self, root: &Path, config: &Config) -> BuildOptions {
        BuildOptions {
            project_root: root.to_path_buf(),
            mode: self.mode.unwrap_or(config.mode),
            input: self.input.as_ref().unwrap_or(&config.input).clone(),
            output: self.output.as_ref().unwrap_or(&config.output).clone(),
            math: self.math.unwrap_or(config.math),
            code_renderer: self.code_renderer.unwrap_or(config.code_renderer),
            code_theme: self
                .code_theme
                .as_ref()
                .or(config.code_theme.as_ref())
                .cloned(),
            report: self.report.unwrap_or(config.report),
        }
    }
}

impl ThemeOverrides {
    fn resolve(self, config: ThemeOptions) -> Result<ThemeOptions> {
        let aliases = [
            ("site-tree", self.site_tree.map(toml::Value::Boolean)),
            ("toc.enabled", self.toc.map(toml::Value::Boolean)),
            ("toc.mode", self.toc_mode.map(toml::Value::String)),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| Ok((key, value))));
        let explicit = self.options.iter().map(|entry| parse_theme_option(entry));
        let mut options = config.options;
        for entry in aliases.chain(explicit) {
            let (key, value) = entry?;
            set_option(&mut options, key, value)?;
        }

        Ok(ThemeOptions {
            name: self.theme.unwrap_or(config.name),
            directory: self.theme_dir.or(config.directory),
            options,
        })
    }
}

fn parse_theme_option(entry: &str) -> Result<(&str, toml::Value)> {
    let (key, value) = entry
        .split_once('=')
        .context("--theme-option requires KEY=VALUE")?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ParsedValue {
        value: toml::Value,
    }

    let parsed: ParsedValue = toml::from_str(&format!("value = {value}"))
        .with_context(|| format!("parse --theme-option {key}"))?;
    Ok((key, parsed.value))
}

impl BuildOptions {
    pub fn inputs(&self, root: &Path) -> Result<Dict> {
        let renderer = match self.code_renderer {
            CodeRenderer::Typst => "typst",
            CodeRenderer::HighlightJs => "highlight-js",
        };
        let math = match self.math {
            MathFormat::Mathml => "mathml",
            MathFormat::Svg => "svg",
        };
        let theme = match (&self.code_theme, self.code_renderer) {
            (Some(path), CodeRenderer::Typst) => {
                let path = root.join(path);
                let bytes = fs::read(&path)
                    .with_context(|| format!("read code theme {}", path.display()))?;
                Value::Bytes(Bytes::new(bytes))
            }
            _ => Value::Auto,
        };
        Ok([
            ("code-renderer".into(), Value::Str(renderer.into())),
            ("math".into(), Value::Str(math.into())),
            ("code-theme".into(), theme),
        ]
        .into_iter()
        .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_cli_options_preserve_types_and_override_compatibility_aliases() -> Result<()> {
        let (_, theme) = Cli::try_parse_from([
            "typst-ssg",
            "--site-tree=false",
            "--theme-option=site-tree=true",
            "--theme-option=toolbar.enabled=false",
            "--theme-option=toolbar.count=3",
            "--theme-option=toolbar.title=\"Custom\"",
            "--theme-option=tags=[\"a\",\"b\"]",
            "--theme-option=toc.mode=\"custom-mode\"",
        ])?
        .resolve_from(&std::env::temp_dir())?;
        let values = &theme.options;
        assert_eq!(values["site-tree"].as_bool(), Some(true));
        assert_eq!(values["toolbar"]["enabled"].as_bool(), Some(false));
        assert_eq!(values["toolbar"]["count"].as_integer(), Some(3));
        assert_eq!(values["toolbar"]["title"].as_str(), Some("Custom"));
        assert_eq!(values["tags"].as_array().unwrap().len(), 2);
        assert_eq!(values["toc"]["mode"].as_str(), Some("custom-mode"));
        for argument in [
            "--theme-option=missing-value",
            "--theme-option=a..b=true",
            "--theme-option=x=bare-string",
        ] {
            assert!(
                Cli::try_parse_from(["typst-ssg", argument])?
                    .resolve_from(&std::env::temp_dir())
                    .is_err()
            );
        }
        assert!(
            Cli::try_parse_from([
                "typst-ssg",
                "--theme-option=x=false",
                "--theme-option=x.child=true"
            ])?
            .resolve_from(&std::env::temp_dir())
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn loads_default_file_and_explicit_cli_overrides() -> Result<()> {
        let root = std::env::temp_dir().join(format!("typst-ssg-config-{}", std::process::id()));
        fs::create_dir_all(root.join("config"))?;
        let source = r#"
mode = "raw"
input = "articles"
output = "build"
math = "svg"
code-renderer = "highlight-js"
code-theme = "syntax.tmTheme"
report = true
[theme]
name = "mdbook"
directory = "skin"
[theme.options]
site-tree = false
[theme.options.toc]
enabled = false
mode = "embedded"
"#;
        fs::write(root.join("typst-ssg.toml"), source)?;
        fs::write(root.join("config/site.toml"), source)?;
        let (options, theme) = Cli::try_parse_from(["typst-ssg"])?.resolve_from(&root)?;
        assert_eq!(options.mode, Mode::Raw);
        assert_eq!(options.input, root.join("articles"));
        assert_eq!(options.output, root.join("build"));
        assert_eq!(options.math, MathFormat::Svg);
        assert_eq!(options.code_renderer, CodeRenderer::HighlightJs);
        assert_eq!(options.code_theme, Some(root.join("syntax.tmTheme")));
        assert!(options.report);
        assert_eq!(theme.name, "mdbook");
        assert_eq!(theme.directory, Some(root.join("skin")));
        assert_eq!(theme.options["site-tree"].as_bool(), Some(false));
        assert_eq!(theme.options["toc"]["enabled"].as_bool(), Some(false));
        assert_eq!(theme.options["toc"]["mode"].as_str(), Some("embedded"));

        let (options, theme) = Cli::try_parse_from([
            "typst-ssg",
            "--config=config/site.toml",
            "--mode=site",
            "--output=cli-output",
            "--math=mathml",
            "--code-renderer=typst",
            "--theme=default",
            "--theme-dir=local-theme",
            "--site-tree=true",
            "--toc=true",
            "--toc-mode=split",
            "--report=false",
        ])?
        .resolve_from(&root)?;
        assert_eq!(options.mode, Mode::Site);
        assert_eq!(options.input, root.join("config/articles"));
        assert_eq!(options.output, PathBuf::from("cli-output"));
        assert_eq!(options.math, MathFormat::Mathml);
        assert_eq!(options.code_renderer, CodeRenderer::Typst);
        assert_eq!(options.code_theme, Some(root.join("config/syntax.tmTheme")));
        assert!(!options.report);
        assert_eq!(theme.name, "default");
        assert_eq!(theme.directory, Some(PathBuf::from("local-theme")));
        assert_eq!(theme.options["site-tree"].as_bool(), Some(true));
        assert_eq!(theme.options["toc"]["enabled"].as_bool(), Some(true));
        assert_eq!(theme.options["toc"]["mode"].as_str(), Some("split"));
        // Bare --report keeps its existing meaning even with the new optional boolean.
        assert!(
            Cli::try_parse_from(["typst-ssg", "--report"])?
                .resolve_from(&root)?
                .0
                .report
        );
        let (options, _) =
            Cli::try_parse_from(["typst-ssg", "--input=cli-input", "--code-theme=cli.tmTheme"])?
                .resolve_from(&root)?;
        assert_eq!(options.input, PathBuf::from("cli-input"));
        assert_eq!(options.code_theme, Some(PathBuf::from("cli.tmTheme")));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn rejects_invalid_config_and_requires_explicit_files() -> Result<()> {
        for source in [
            "toc = true",
            "[theme]\ntco = true",
            "[theme]\nname = 42",
            "[theme]\ntoc-mode = 'unknown'",
            "math = 'unknown'",
            "report = 'yes'",
            "[theme",
        ] {
            assert!(toml::from_str::<Config>(source).is_err(), "{source}");
        }
        let root =
            std::env::temp_dir().join(format!("typst-ssg-config-errors-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let (defaults, _) = Cli::try_parse_from(["typst-ssg"])?.resolve_from(&root)?;
        assert_eq!(defaults.input, PathBuf::from("content"));
        let error = Cli::try_parse_from(["typst-ssg", "--config=missing.toml"])?
            .resolve_from(&root)
            .unwrap_err();
        assert!(error.to_string().contains("missing.toml"));
        fs::write(root.join("typst-ssg.toml"), "invalid = true")?;
        let error = Cli::try_parse_from(["typst-ssg"])?
            .resolve_from(&root)
            .unwrap_err();
        assert!(error.to_string().contains("parse config"));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn accepts_project_config_and_defaults_partial_sections() -> Result<()> {
        // The project file is user-editable; validate its schema rather than fixed values.
        let _: Config = toml::from_str(include_str!("../typst-ssg.toml"))?;
        let defaults: Config = toml::from_str("")?;
        assert_eq!(defaults.mode, Mode::Site);
        assert_eq!(defaults.theme.name, "default");
        assert!(defaults.theme.options.is_empty());
        let options: Config =
            toml::from_str("[theme]\nname = 'mdbook'\n[theme.options.toc]\nenabled = false")?;
        assert_eq!(options.input, PathBuf::from("content"));
        assert_eq!(options.theme.name, "mdbook");
        assert_eq!(
            options.theme.options["toc"]["enabled"].as_bool(),
            Some(false)
        );
        assert!(
            !options.theme.options["toc"]
                .as_table()
                .unwrap()
                .contains_key("mode")
        );
        Ok(())
    }

    #[test]
    fn selects_theme_and_independent_navigation_components() {
        let (_, defaults) = Cli::try_parse_from(["typst-ssg"])
            .unwrap()
            .resolve_from(&std::env::temp_dir())
            .unwrap();
        assert_eq!(defaults.name, "default");
        assert!(defaults.options.is_empty());
        let (_, theme) = Cli::try_parse_from([
            "typst-ssg",
            "--theme",
            "mdbook",
            "--site-tree=false",
            "--toc=true",
            "--toc-mode=embedded",
        ])
        .unwrap()
        .resolve_from(&std::env::temp_dir())
        .unwrap();
        assert_eq!(theme.name, "mdbook");
        assert_eq!(theme.options["site-tree"].as_bool(), Some(false));
        assert_eq!(theme.options["toc"]["enabled"].as_bool(), Some(true));
        assert_eq!(theme.options["toc"]["mode"].as_str(), Some("embedded"));
        assert!(Cli::try_parse_from(["typst-ssg", "--toc-mode=custom-mode"]).is_ok());
        assert!(Cli::try_parse_from(["typst-ssg", "--theme", "custom"]).is_ok());
        assert!(Cli::try_parse_from(["typst-ssg", "--toc=maybe"]).is_err());
    }

    #[test]
    fn accepts_named_options_and_rejects_legacy_arguments() {
        assert!(
            Cli::try_parse_from([
                "typst-ssg",
                "--input",
                "content",
                "--output",
                "public",
                "--math",
                "svg",
                "--code-renderer",
                "highlight-js",
                "--code-theme",
                "theme.css",
                "--report",
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["typst-ssg"]).is_ok());
        for args in [
            vec!["typst-ssg", "content", "public"],
            vec!["typst-ssg", "--code-renderer", "compiled"],
            vec!["typst-ssg", "--code-renderer", "client"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }
}
