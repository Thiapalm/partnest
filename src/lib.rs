//! Core bootstrap functionality for the `PartNest` command-line application.

use std::{
    env,
    fmt::{Display, Formatter},
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags, params};

/// The application version reported by the command-line interface.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Result type used by the application entry point.
pub type Result<T> = std::result::Result<T, AppError>;

/// Errors that can be presented to a user of the command-line interface.
#[derive(Debug, PartialEq, Eq)]
pub enum AppError {
    /// The command line contains an unsupported argument or command.
    InvalidArguments(String),
    /// A filesystem or database operation failed.
    Operation(String),
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArguments(message) | Self::Operation(message) => {
                formatter.write_str(message)
            }
        }
    }
}

impl std::error::Error for AppError {}

const HELP_EN: &str = "\
PartNest - offline-first inventory for electronic components

USAGE:
    partnest [OPTIONS] [COMMAND] [COMMAND OPTIONS]

OPTIONS:
    -h, --help       Show this help
    -V, --version    Show the application version
    --lang <LANG>    Select the interface language (en or pt-BR)
    --data-dir <DIR> Set the local data directory

COMMANDS:
    init             Initialize the local database
    doctor           Check the local database
    version          Show the application version
";

const HELP_PT_BR: &str = "\
PartNest - controle offline de componentes eletrônicos

USO:
    partnest [OPÇÕES] [COMANDO] [OPÇÕES DO COMANDO]

OPÇÕES:
    -h, --help       Exibe esta ajuda
    -V, --version    Exibe a versão da aplicação
    --lang <IDIOMA>  Seleciona o idioma da interface (en ou pt-BR)
    --data-dir <DIR> Define o diretório local de dados

COMANDOS:
    init             Inicializa o banco de dados local
    doctor           Verifica o banco de dados local
    version          Exibe a versão da aplicação
";

/// Supported interface languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    PortugueseBrazil,
}

impl Language {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "en" | "en-US" | "C" => Some(Self::English),
            "pt" | "pt-BR" | "pt_BR" => Some(Self::PortugueseBrazil),
            _ => None,
        }
    }

    fn from_environment() -> Self {
        ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| env::var(name).ok())
            .find_map(|value| {
                let locale = value.split('.').next().unwrap_or(&value);
                Self::parse(locale)
            })
            .unwrap_or(Self::English)
    }

    fn help(self) -> &'static str {
        match self {
            Self::English => HELP_EN,
            Self::PortugueseBrazil => HELP_PT_BR,
        }
    }

    fn invalid_language(value: &str) -> AppError {
        AppError::InvalidArguments(format!(
            "error: unsupported language '{value}', use 'en' or 'pt-BR'"
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    language: Language,
    data_dir: PathBuf,
    command: Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Init,
    Doctor,
}

/// Runs the command-line application with the provided arguments.
///
/// # Errors
///
/// Returns an error when arguments are invalid or a filesystem/database
/// operation fails.
pub fn run<I, T>(arguments: I) -> Result<String>
where
    I: IntoIterator<Item = T>,
    T: Into<String>,
{
    let options = parse_options(arguments)?;

    match options.command {
        Command::Help => Ok(options.language.help().to_owned()),
        Command::Version => Ok(version_text()),
        Command::Init => initialize_database(&options),
        Command::Doctor => inspect_database(&options),
    }
}

fn parse_options<I, T>(arguments: I) -> Result<Options>
where
    I: IntoIterator<Item = T>,
    T: Into<String>,
{
    let arguments = arguments.into_iter().map(Into::into).collect::<Vec<_>>();
    let mut language = Language::from_environment();
    let mut data_dir = default_data_dir();
    let mut command = None;
    let mut index = 0;

    while index < arguments.len() {
        match arguments[index].as_str() {
            "-h" | "--help" => {
                if command.is_none() {
                    command = Some(Command::Help);
                }
                index += 1;
            }
            "-V" | "--version" => {
                if command.is_none() {
                    command = Some(Command::Version);
                }
                index += 1;
            }
            "--lang" => {
                let value = arguments.get(index + 1).ok_or_else(|| {
                    AppError::InvalidArguments("error: --lang needs a value".to_owned())
                })?;
                language =
                    Language::parse(value).ok_or_else(|| Language::invalid_language(value))?;
                index += 2;
            }
            "--data-dir" => {
                let value = arguments.get(index + 1).ok_or_else(|| {
                    AppError::InvalidArguments("error: --data-dir needs a value".to_owned())
                })?;
                data_dir = PathBuf::from(value);
                index += 2;
            }
            "version" => {
                command = Some(Command::Version);
                index += 1;
            }
            "init" => {
                command = Some(Command::Init);
                index += 1;
            }
            "doctor" => {
                command = Some(Command::Doctor);
                index += 1;
            }
            argument => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected argument '{argument}'\n\n{}",
                    language.help()
                )));
            }
        }
    }

    Ok(Options {
        language,
        data_dir,
        command: command.unwrap_or(Command::Help),
    })
}

fn default_data_dir() -> PathBuf {
    env::var_os("PARTNEST_DATA_DIR").map_or_else(|| PathBuf::from("data"), PathBuf::from)
}

fn initialize_database(options: &Options) -> Result<String> {
    fs::create_dir_all(&options.data_dir).map_err(operation_error)?;
    let database_path = database_path(&options.data_dir);
    let connection = open_database(&database_path)?;
    apply_migrations(&connection)?;

    Ok(match options.language {
        Language::English => format!(
            "Initialized PartNest database at {}",
            database_path.display()
        ),
        Language::PortugueseBrazil => format!(
            "Banco de dados do PartNest inicializado em {}",
            database_path.display()
        ),
    })
}

fn inspect_database(options: &Options) -> Result<String> {
    let database_path = database_path(&options.data_dir);
    if !database_path.exists() {
        return Err(AppError::Operation(format!(
            "database not found at {}",
            database_path.display()
        )));
    }

    let connection = open_database(&database_path)?;
    let migration_count: i64 = connection
        .query_row("SELECT COUNT(*) FROM _partnest_migrations", [], |row| {
            row.get(0)
        })
        .map_err(operation_error)?;

    Ok(match options.language {
        Language::English => format!(
            "PartNest database OK: {migration_count} migration(s) at {}",
            database_path.display()
        ),
        Language::PortugueseBrazil => format!(
            "Banco de dados do PartNest OK: {migration_count} migration(ões) em {}",
            database_path.display()
        ),
    })
}

fn database_path(data_dir: &Path) -> PathBuf {
    data_dir.join("partnest.db")
}

fn open_database(path: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(operation_error)?;

    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(operation_error)?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(operation_error)?;
    Ok(connection)
}

fn apply_migrations(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            CREATE TABLE IF NOT EXISTS _partnest_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            ",
        )
        .map_err(operation_error)?;

    let applied = connection
        .query_row(
            "SELECT COUNT(*) FROM _partnest_migrations WHERE version = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(operation_error)?;
    if applied == 0 {
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![1, "bootstrap"],
            )
            .map_err(operation_error)?;
    }

    Ok(())
}

fn operation_error(error: impl Display) -> AppError {
    AppError::Operation(error.to_string())
}

fn version_text() -> String {
    format!("partnest {VERSION}")
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use rusqlite::Connection;

    use super::{AppError, HELP_EN, HELP_PT_BR, VERSION, run};

    fn temporary_data_dir() -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be valid")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("partnest-test-{suffix}"));
        fs::create_dir_all(&directory).expect("temporary directory should be created");
        directory
    }

    #[test]
    fn shows_help_without_arguments() {
        assert_eq!(
            run(["--lang", "en"]).expect("help should be returned"),
            HELP_EN
        );
    }

    #[test]
    fn shows_help_for_help_flags_and_languages() {
        assert_eq!(
            run(["--lang", "en", "--help"]).expect("help should be returned"),
            HELP_EN
        );
        assert_eq!(
            run(["--lang", "en", "-h"]).expect("help should be returned"),
            HELP_EN
        );
        assert_eq!(
            run(["--lang", "pt-BR", "--help"]).expect("help should be returned"),
            HELP_PT_BR
        );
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
        let error = run(["--lang", "en", "unknown"]).expect_err("unknown arguments should fail");

        assert_eq!(
            error,
            AppError::InvalidArguments(format!(
                "error: unexpected argument 'unknown'\n\n{HELP_EN}"
            ))
        );
    }

    #[test]
    fn rejects_unknown_language() {
        let error = run(["--lang", "fr"]).expect_err("unknown language should fail");

        assert_eq!(
            error,
            AppError::InvalidArguments(
                "error: unsupported language 'fr', use 'en' or 'pt-BR'".to_owned()
            )
        );
    }

    #[test]
    fn initializes_database_idempotently() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run(["init", "--data-dir", &argument]).expect("database should reinitialize");

        let connection =
            Connection::open(data_dir.join("partnest.db")).expect("database should open");
        let migration_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM _partnest_migrations", [], |row| {
                row.get(0)
            })
            .expect("migration count should be available");
        assert_eq!(migration_count, 1);

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn doctor_reports_missing_database() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        let error = run(["doctor", "--data-dir", &argument])
            .expect_err("doctor should fail when database is missing");
        assert!(
            matches!(error, AppError::Operation(message) if message.contains("database not found"))
        );

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }
}
