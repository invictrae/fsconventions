use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fschangelog::history::{Error as HistoryError, Repository};
use fschangelog::section;
use fsconventions::init;
use semver::Version;

const HELP: &str = "\
Render one changelog section from git history.

Usage: fschangelog [OPTIONS]

Options:
      --package <NAME>     Render this package when several are declared
      --version <VERSION>  Render the released section for this version
  -o, --output <FILE>      Write the same bytes to this file
      --config <PATH>      Load this config instead of walking up from the cwd
      --init               Write or merge a conventions.toml (profile: changelog, version)
      --with <SECTIONS>    Add sections; comma-separated, repeatable, or all
      --force              Replace differing sections (with --init)
      --dry-run            Print the merged config instead of writing it (with --init)
  -q, --quiet              Suppress non-error diagnostics
  -v, --verbose            Print extra detail
      --color <WHEN>       auto, always, or never
  -h, --help               Print help
  -V                       Print the tool version
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Diagnostics {
    Quiet,
    Normal,
    Verbose,
}

struct Options {
    package: Option<String>,
    version: Option<Version>,
    output: Option<PathBuf>,
    config: Option<PathBuf>,
    init: bool,
    with: Vec<init::Section>,
    force: bool,
    dry_run: bool,
    diagnostics: Diagnostics,
}

enum Invocation {
    Run(Options),
    Help,
    Version,
}

struct CliError {
    code: u8,
    message: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{}", error.message);
            ExitCode::from(error.code)
        }
    }
}

fn run() -> Result<u8, CliError> {
    let options = match parse_args(env::args().skip(1))? {
        Invocation::Run(options) => options,
        Invocation::Help => {
            print!("{HELP}");
            return Ok(0);
        }
        Invocation::Version => {
            println!("fschangelog {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
    };

    let cwd = env::current_dir().map_err(|source| CliError {
        code: 3,
        message: format!("failed to read the working directory: {source}"),
    })?;
    if options.init {
        return run_init(&cwd, &options);
    }
    let loaded = fsconventions::load(&cwd, options.config.as_deref())
        .map_err(|error| config_error(&error))?;
    let packages = loaded.packages().map_err(|error| config_error(&error))?;
    let package = select_package(&packages, options.package.as_deref())?;
    let repository = Repository::discover(&cwd).map_err(|error| repository_error(&error))?;

    let rendered = section(
        &repository,
        package,
        &loaded.config,
        options.version.as_ref(),
    )
    .map_err(|error| section_error(&error))?;

    if !rendered.linked && options.diagnostics != Diagnostics::Quiet {
        eprintln!("note: no usable `origin` remote; links omitted");
    }
    if rendered.text.is_empty() {
        if options.diagnostics != Diagnostics::Quiet {
            eprintln!("note: nothing to render");
        }
        return Ok(0);
    }
    if let Some(path) = &options.output {
        fs::write(path, &rendered.text).map_err(|source| CliError {
            code: 3,
            message: format!("failed to write `{}`: {source}", path.display()),
        })?;
    }
    print!("{}", rendered.text);
    Ok(0)
}

fn run_init(cwd: &Path, options: &Options) -> Result<u8, CliError> {
    let mut sections = vec![init::Section::Changelog, init::Section::Version];
    sections.extend(&options.with);
    init::run(&init::Options {
        cwd,
        config: options.config.as_deref(),
        sections,
        force: options.force,
        dry_run: options.dry_run,
    })
    .map_err(|error| CliError {
        code: error.code(),
        message: error.to_string(),
    })
    .map(|()| 0)
}

fn select_package<'a>(
    packages: &'a [fsconventions::ResolvedPackage],
    requested: Option<&str>,
) -> Result<&'a fsconventions::ResolvedPackage, CliError> {
    if let Some(name) = requested {
        return packages
            .iter()
            .find(|package| package.name == name)
            .ok_or_else(|| {
                invocation_error(format!(
                    "unknown package `{name}`, no declared package has that name"
                ))
            });
    }
    packages
        .first()
        .filter(|_| packages.len() == 1)
        .ok_or_else(|| invocation_error("several packages declared; pass --package"))
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Invocation, CliError> {
    let mut options = Options {
        package: None,
        version: None,
        output: None,
        config: None,
        init: false,
        with: Vec::new(),
        force: false,
        dry_run: false,
        diagnostics: Diagnostics::Normal,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Invocation::Help),
            "-V" => return Ok(Invocation::Version),
            "--package" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--package requires a value"))?;
                options.package = Some(value);
            }
            "--version" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--version requires a value"))?;
                set_version(&mut options, &value)?;
            }
            "-o" | "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--output requires a value"))?;
                options.output = Some(PathBuf::from(value));
            }
            "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--config requires a value"))?;
                options.config = Some(PathBuf::from(value));
            }
            "--color" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--color requires a value"))?;
                check_color(&value)?;
            }
            "--init" => options.init = true,
            "--with" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--with requires a value"))?;
                options.with.extend(parse_with(&value)?);
            }
            "--force" => options.force = true,
            "--dry-run" => options.dry_run = true,
            "-q" | "--quiet" => options.diagnostics = Diagnostics::Quiet,
            "-v" | "--verbose" => options.diagnostics = Diagnostics::Verbose,
            _ => {
                if let Some(value) = arg.strip_prefix("--package=") {
                    options.package = Some(value.to_owned());
                } else if let Some(value) = arg.strip_prefix("--version=") {
                    set_version(&mut options, value)?;
                } else if let Some(value) = arg.strip_prefix("--output=") {
                    options.output = Some(PathBuf::from(value));
                } else if let Some(value) = arg.strip_prefix("--config=") {
                    options.config = Some(PathBuf::from(value));
                } else if let Some(value) = arg.strip_prefix("--with=") {
                    options.with.extend(parse_with(value)?);
                } else if let Some(value) = arg.strip_prefix("--color=") {
                    check_color(value)?;
                } else if arg.starts_with('-') {
                    return Err(invocation_error(format!("unknown option `{arg}`")));
                } else {
                    return Err(invocation_error(format!("unexpected argument `{arg}`")));
                }
            }
        }
    }
    if options.init {
        if let Some(flag) = init_conflict(&options) {
            return Err(invocation_error(format!(
                "--init cannot be combined with {flag}"
            )));
        }
    } else {
        if options.force {
            return Err(invocation_error("--force requires --init"));
        }
        if !options.with.is_empty() {
            return Err(invocation_error("--with requires --init"));
        }
        if options.dry_run {
            return Err(invocation_error("--dry-run requires --init"));
        }
    }
    Ok(Invocation::Run(options))
}

const fn init_conflict(options: &Options) -> Option<&'static str> {
    if options.package.is_some() {
        Some("--package")
    } else if options.version.is_some() {
        Some("--version")
    } else if options.output.is_some() {
        Some("--output")
    } else {
        None
    }
}

fn parse_with(value: &str) -> Result<Vec<init::Section>, CliError> {
    init::parse_sections(value).map_err(|error| invocation_error(error.to_string()))
}

fn set_version(options: &mut Options, value: &str) -> Result<(), CliError> {
    if options.version.is_some() {
        return Err(invocation_error("--version given more than once"));
    }
    let version = Version::parse(value)
        .map_err(|_| invocation_error(format!("`{value}` is not a semantic version")))?;
    options.version = Some(version);
    Ok(())
}

fn check_color(value: &str) -> Result<(), CliError> {
    if matches!(value, "auto" | "always" | "never") {
        Ok(())
    } else {
        Err(invocation_error(format!(
            "--color must be auto, always, or never, got `{value}`"
        )))
    }
}

fn config_error(error: &fsconventions::Error) -> CliError {
    match error {
        fsconventions::Error::Config { message } => CliError {
            code: 2,
            message: message.clone(),
        },
        _ => CliError {
            code: 3,
            message: error.to_string(),
        },
    }
}

fn repository_error(error: &HistoryError) -> CliError {
    CliError {
        code: history_code(error),
        message: error.to_string(),
    }
}

fn section_error(error: &HistoryError) -> CliError {
    CliError {
        code: history_code(error),
        message: error.to_string(),
    }
}

const fn history_code(error: &HistoryError) -> u8 {
    match error {
        HistoryError::Git(_) | HistoryError::Io { .. } => 3,
        _ => 1,
    }
}

fn invocation_error(message: impl Into<String>) -> CliError {
    CliError {
        code: 2,
        message: message.into(),
    }
}
