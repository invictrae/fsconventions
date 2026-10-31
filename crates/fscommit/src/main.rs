use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

use fscommit::lint;

const HELP: &str = "\
Lint a commit message against Conventional Commits.

Usage: fscommit [OPTIONS]

Options:
  -m, --message <MESSAGE>  Validate the given message
      --edit <FILE>        Validate a message file, stripping git template noise
      --config <PATH>      Load this config instead of walking up from the cwd
  -q, --quiet              Suppress non-error diagnostics
  -v, --verbose            Print extra detail
      --color <WHEN>       auto, always, or never
  -h, --help               Print help
  -V, --version            Print version
";

struct Options {
    message: Option<String>,
    edit: Option<PathBuf>,
    config: Option<PathBuf>,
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
            println!("fscommit {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
    };

    let cwd = env::current_dir().map_err(|source| CliError {
        code: 3,
        message: format!("failed to read the working directory: {source}"),
    })?;
    let loaded = fsconventions::load(&cwd, options.config.as_deref())
        .map_err(|error| config_error(&error))?;

    let (label, message) = match (options.message, options.edit) {
        (Some(message), None) => ("<message>".to_owned(), message),
        (None, Some(path)) => {
            let text = fs::read_to_string(&path).map_err(|source| CliError {
                code: 3,
                message: format!("failed to read `{}`: {source}", path.display()),
            })?;
            (path.display().to_string(), strip_template(&text))
        }
        (None, None) => {
            if io::stdin().is_terminal() {
                return Err(invocation_error(
                    "no message source: pass -m, --edit, or pipe a message on stdin",
                ));
            }
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .map_err(|source| CliError {
                    code: 3,
                    message: format!("failed to read stdin: {source}"),
                })?;
            ("<stdin>".to_owned(), text)
        }
        (Some(_), Some(_)) => {
            return Err(invocation_error(
                "pass exactly one message source: -m or --edit",
            ));
        }
    };

    let report = lint(&loaded.config.commit, &label, &message);
    if report.is_empty() {
        return Ok(0);
    }
    for diagnostic in &report.diagnostics {
        eprintln!("{diagnostic}");
    }
    Ok(1)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Invocation, CliError> {
    let mut options = Options {
        message: None,
        edit: None,
        config: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Invocation::Help),
            "-V" | "--version" => return Ok(Invocation::Version),
            "-m" | "--message" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--message requires a value"))?;
                set_message(&mut options, value)?;
            }
            "--edit" => {
                let value = args
                    .next()
                    .ok_or_else(|| invocation_error("--edit requires a value"))?;
                set_edit(&mut options, PathBuf::from(value))?;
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
            "-q" | "--quiet" | "-v" | "--verbose" => {}
            _ => {
                if let Some(value) = arg.strip_prefix("--message=") {
                    set_message(&mut options, value.to_owned())?;
                } else if let Some(value) = arg.strip_prefix("--edit=") {
                    set_edit(&mut options, PathBuf::from(value))?;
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
    Ok(Invocation::Run(options))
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

fn set_message(options: &mut Options, value: String) -> Result<(), CliError> {
    if options.message.is_some() {
        return Err(invocation_error("--message given more than once"));
    }
    options.message = Some(value);
    Ok(())
}

fn set_edit(options: &mut Options, value: PathBuf) -> Result<(), CliError> {
    if options.edit.is_some() {
        return Err(invocation_error("--edit given more than once"));
    }
    options.edit = Some(value);
    Ok(())
}

fn strip_template(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        let content = content.strip_suffix('\r').unwrap_or(content);
        // shortcut: only # is recognized, revisit if core.commentChar support is requested
        if content.starts_with('#') {
            if content.contains(">8") {
                break;
            }
            continue;
        }
        output.push_str(line);
    }
    output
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

fn invocation_error(message: impl Into<String>) -> CliError {
    CliError {
        code: 2,
        message: message.into(),
    }
}
