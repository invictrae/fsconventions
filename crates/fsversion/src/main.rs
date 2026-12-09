use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use fschangelog::Repository;
use fsconventions::{Disposition, IgnoreReason, RevertOutcome};
use fsversion::{Plan, plan};

const HELP: &str = "\
Plan the next version of one package.

Usage: fsversion [OPTIONS]

Options:
      --package <NAME>     Release this package when several are declared
      --changelog          Insert the released section into the package changelog
      --commit             Commit the release-owned files
      --tag                Create the annotated release tag (requires --commit)
      --dry-run            Run every check and write nothing
      --json               Print one JSON object instead of the plan line
      --config <PATH>      Load this config instead of walking up from the cwd
      --init               Write or merge a conventions.toml (profile: commit, changelog, version)
      --with <SECTIONS>    Add sections; comma-separated, repeatable, or all
      --force              Replace differing sections (with --init)
  -q, --quiet              Suppress non-error diagnostics
  -v, --verbose            Print every commit's disposition
      --color <WHEN>       auto, always, or never
  -h, --help               Print help
  -V                       Print the tool version
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Line,
    Json,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Diagnostics {
    Quiet,
    Normal,
    Verbose,
}

struct Options {
    package: Option<String>,
    steps: Vec<fsversion::Step>,
    dry_run: bool,
    format: Format,
    config: Option<PathBuf>,
    diagnostics: Diagnostics,
    init: bool,
    with: Vec<fsconventions::init::Section>,
    force: bool,
}

impl Options {
    fn wants(&self, step: fsversion::Step) -> bool {
        self.steps.contains(&step)
    }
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
            println!("fsversion {}", env!("CARGO_PKG_VERSION"));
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
    if options.wants(fsversion::Step::Commit) && !loaded.config.version.commit {
        return Err(invocation_error(
            "the config sets `version.commit = false`, so --commit cannot be used",
        ));
    }
    if options.wants(fsversion::Step::Tag) && !loaded.config.version.tag {
        return Err(invocation_error(
            "the config sets `version.tag = false`, so --tag cannot be used",
        ));
    }
    let repository = Repository::discover(&cwd).map_err(|error| repository_error(&error))?;
    let mut plan = plan(
        &repository,
        &loaded,
        package,
        fsversion::Request {
            dry_run: options.dry_run,
            steps: options.steps.clone(),
        },
    )
    .map_err(|error| CliError {
        code: error.code(),
        message: error.to_string(),
    })?;
    let report = fsversion::dependents(&loaded, package, &plan);
    plan.dependents = report.dependents;

    if options.format == Format::Line {
        println!("{}", plan.rendered_line());
    }
    if options.diagnostics == Diagnostics::Verbose {
        explain(&plan);
    } else if options.diagnostics == Diagnostics::Normal {
        report_unmatched(&plan);
    }
    if options.diagnostics != Diagnostics::Quiet
        && let Some(next) = plan.next.as_ref()
    {
        for dependent in &plan.dependents {
            eprintln!("{}", dependent.line(next));
        }
    }
    if options.diagnostics == Diagnostics::Verbose {
        for note in &report.notes {
            eprintln!("{note}");
        }
    }
    if plan.next.is_none() {
        if options.format == Format::Json {
            print_json(&plan)?;
        }
        return Ok(0);
    }
    let mut reporter = |line: &str| {
        if options.diagnostics != Diagnostics::Quiet {
            eprintln!("{line}");
        }
    };
    fsversion::apply(
        &repository,
        &loaded,
        package,
        &plan,
        options.diagnostics == Diagnostics::Verbose,
        &mut reporter,
    )
    .map_err(|failure| CliError {
        code: failure.code(),
        message: failure.message(),
    })?;
    if options.format == Format::Json {
        print_json(&plan)?;
    }
    Ok(0)
}

fn run_init(cwd: &std::path::Path, options: &Options) -> Result<u8, CliError> {
    let mut sections = fsconventions::init::Section::ALL.to_vec();
    sections.extend(&options.with);
    fsconventions::init::run(&fsconventions::init::Options {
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

fn print_json(plan: &Plan) -> Result<(), CliError> {
    let json = serde_json::to_string(plan).map_err(|error| CliError {
        code: 3,
        message: format!("failed to serialize the plan: {error}"),
    })?;
    println!("{json}");
    Ok(())
}

fn report_unmatched(plan: &Plan) {
    for committed in &plan.analysis.dispositions {
        let Disposition::Revert(RevertOutcome::Unmatched { target }) = &committed.disposition
        else {
            continue;
        };
        let short = committed.sha.get(..7).unwrap_or(committed.sha.as_str());
        if let Some(target) = target {
            eprintln!("note: {short}: unmatched revert of {target}");
        } else {
            eprintln!("note: {short}: unmatched revert");
        }
    }
}

fn explain(plan: &Plan) {
    for committed in &plan.analysis.dispositions {
        let short = committed.sha.get(..7).unwrap_or(committed.sha.as_str());
        let description = match &committed.disposition {
            Disposition::Bump { level, source } => format!("{} ({source})", level.as_str()),
            Disposition::Reverted { level, .. } => format!("reverted {}", level.as_str()),
            Disposition::Revert(RevertOutcome::Toggled { target }) => {
                format!("revert toggles {target}")
            }
            Disposition::Revert(RevertOutcome::Cancelled { target }) => {
                format!("revert cancelled, target {target}")
            }
            Disposition::Revert(RevertOutcome::Unmatched { target }) => {
                target.as_ref().map_or_else(
                    || "unmatched revert".to_owned(),
                    |target| format!("unmatched revert of {target}"),
                )
            }
            Disposition::Ignored(reason) => ignored(*reason),
        };
        eprintln!("{short}: {description}");
    }
}

fn ignored(reason: IgnoreReason) -> String {
    format!("ignored: {}", reason.as_str())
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
        steps: Vec::new(),
        dry_run: false,
        format: Format::Line,
        config: None,
        diagnostics: Diagnostics::Normal,
        init: false,
        with: Vec::new(),
        force: false,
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
            "--changelog" => options.steps.push(fsversion::Step::Changelog),
            "--commit" => options.steps.push(fsversion::Step::Commit),
            "--tag" => options.steps.push(fsversion::Step::Tag),
            "--dry-run" => options.dry_run = true,
            "--json" => options.format = Format::Json,
            "--init" => options.init = true,
            "--with" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--with requires a value"))?;
                options.with.extend(parse_with(&value)?);
            }
            "--force" => options.force = true,
            "-q" | "--quiet" => options.diagnostics = Diagnostics::Quiet,
            "-v" | "--verbose" => options.diagnostics = Diagnostics::Verbose,
            _ => {
                if let Some(value) = arg.strip_prefix("--package=") {
                    options.package = Some(value.to_owned());
                } else if let Some(value) = arg.strip_prefix("--with=") {
                    options.with.extend(parse_with(value)?);
                } else if let Some(value) = arg.strip_prefix("--config=") {
                    options.config = Some(PathBuf::from(value));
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
        if options.wants(fsversion::Step::Tag) && !options.wants(fsversion::Step::Commit) {
            return Err(invocation_error("--tag requires --commit"));
        }
    }
    Ok(Invocation::Run(options))
}

fn init_conflict(options: &Options) -> Option<&'static str> {
    if options.package.is_some() {
        Some("--package")
    } else if options.wants(fsversion::Step::Changelog) {
        Some("--changelog")
    } else if options.wants(fsversion::Step::Commit) {
        Some("--commit")
    } else if options.wants(fsversion::Step::Tag) {
        Some("--tag")
    } else if options.format == Format::Json {
        Some("--json")
    } else {
        None
    }
}

fn parse_with(value: &str) -> Result<Vec<fsconventions::init::Section>, CliError> {
    fsconventions::init::parse_sections(value).map_err(|error| invocation_error(error.to_string()))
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

fn repository_error(error: &fschangelog::history::Error) -> CliError {
    let code = match error {
        fschangelog::history::Error::Git(_) | fschangelog::history::Error::Io { .. } => 3,
        _ => 1,
    };
    CliError {
        code,
        message: error.to_string(),
    }
}

fn invocation_error(message: impl Into<String>) -> CliError {
    CliError {
        code: 2,
        message: message.into(),
    }
}
