//! Core bootstrap functionality for the `PartNest` command-line application.

use std::fmt::{Display, Formatter};

/// The application version reported by the command-line interface.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Result type used by the application entry point.
pub type Result<T> = std::result::Result<T, AppError>;

/// Errors that can be presented to a user of the command-line interface.
#[derive(Debug, PartialEq, Eq)]
pub enum AppError {
    /// The command line contains an unsupported argument or command.
    InvalidArguments(String),
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArguments(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AppError {}

/// Text shown by `partnest --help`.
pub const HELP: &str = "\
PartNest - offline-first inventory for electronic components

USAGE:
    partnest [OPTIONS] [COMMAND]

OPTIONS:
    -h, --help       Show this help
    -V, --version    Show the application version

COMMANDS:
    version          Show the application version
";

/// Runs the command-line application with the provided arguments.
///
/// # Errors
///
/// Returns [`AppError::InvalidArguments`] when an unsupported argument or
/// command is provided.
pub fn run<I, T>(arguments: I) -> Result<String>
where
    I: IntoIterator<Item = T>,
    T: Into<String>,
{
    let arguments = arguments.into_iter().map(Into::into).collect::<Vec<_>>();

    if arguments.is_empty() {
        return Ok(HELP.to_owned());
    }

    match arguments.as_slice() {
        [argument] if argument == "-h" || argument == "--help" => Ok(HELP.to_owned()),
        [argument] if argument == "-V" || argument == "--version" => Ok(version_text()),
        [command] if command == "version" => Ok(version_text()),
        [argument] => Err(AppError::InvalidArguments(format!(
            "error: unexpected argument '{argument}'\n\n{HELP}"
        ))),
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected arguments\n\n{HELP}"
        ))),
    }
}

fn version_text() -> String {
    format!("partnest {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::{AppError, HELP, VERSION, run};

    #[test]
    fn shows_help_without_arguments() {
        assert_eq!(
            run(std::iter::empty::<&str>()).expect("help should be returned"),
            HELP
        );
    }

    #[test]
    fn shows_help_for_help_flags() {
        assert_eq!(run(["--help"]).expect("help should be returned"), HELP);
        assert_eq!(run(["-h"]).expect("help should be returned"), HELP);
    }

    #[test]
    fn shows_version_for_version_commands() {
        let expected = format!("partnest {VERSION}");

        assert_eq!(
            run(["version"]).expect("version should be returned"),
            expected
        );
        assert_eq!(
            run(["--version"]).expect("version should be returned"),
            expected
        );
        assert_eq!(run(["-V"]).expect("version should be returned"), expected);
    }

    #[test]
    fn rejects_unknown_arguments() {
        let error = run(["unknown"]).expect_err("unknown arguments should fail");

        assert_eq!(
            error,
            AppError::InvalidArguments(format!("error: unexpected argument 'unknown'\n\n{HELP}"))
        );
    }

    #[test]
    fn rejects_multiple_arguments() {
        let error = run(["version", "extra"]).expect_err("extra arguments should fail");

        assert_eq!(
            error,
            AppError::InvalidArguments(format!("error: unexpected arguments\n\n{HELP}"))
        );
    }
}
