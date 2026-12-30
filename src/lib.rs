//! Core bootstrap functionality for the `PartNest` command-line application.

use std::{
    env,
    fmt::{Display, Formatter},
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags, params};

mod bom;
mod build;
mod catalog;
mod digikey;
mod distributors;
mod farnell;
mod inventory;
mod mouser;
mod transfer;
mod tui;
mod web;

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
    add-part         Add a component to the catalog
    part-import      Import catalog components from CSV
    list-parts       List catalog components
    search           Search catalog components
    part-show        Show component details and related records
    part-update      Update component master data
    part-delete      Delete an unused catalog component
    part-lookup      Query distributors for an MPN without changing the catalog
    part-enrich      Apply exact-match distributor data to an existing component
    reference add/update/delete Add, update or delete a document reference
    alias add/update/delete Add, update or delete an alternate identifier
    parameter add/update/delete Add, update or delete a technical parameter
    tag add/update/delete Add, update or delete a catalog tag
    stock-in         Receive stock manually or from a purchase
    stock-import     Import stock entries from CSV or XML
    stock-out        Issue stock
    stock-move       Transfer stock between locations
    stock-balance-delete Delete an empty stock balance
    stock-lot-delete Delete an empty stock lot
    stock-movement-delete Reverse a stock movement with a compensating entry
    stock            Show persisted stock balances
    stock-report     Show stock quantities and estimated value
    stock-history    Show stock movements for a component
    stock-reconcile  Check persisted balances against stock lots
    daemon           Run the local service for the web and TUI clients
    serve            Start the local web interface
    tui              Start the terminal interface
    board create      Create a board
    board update      Update a board or revision
    board delete      Delete a board and eligible related builds
    bom import        Import a KiCad BOM
    bom import-xml    Import a KiCad XML BOM
    bom check         Check BOM availability
    bom report        Show estimated BOM cost
    bom contents      Show all BOM lines
    bom purchase-list Generate a purchase list
    bom purchase-manual Create a manual purchase list
    bom purchase-show Show purchase list lines
    bom purchase-status Update a purchase list status
    bom purchase-delete Delete a waiting purchase list
    bom purchase-line-update Update a purchase line quantity
    bom substitute-add Add an approved BOM substitute
    bom line-update   Update a BOM line
    bom line-delete   Delete a BOM line
    bom line-link     Link a BOM line to a catalog component
    bom receive       Receive a purchase list line into stock
    build plan        Check buildable quantity
    build prepare     Reserve stock or create a purchase-backed build
    build report      Show build orders, consumption and estimated cost
    build reserve     Reserve stock for a build
    build consume     Consume stock for a build
    build loss        Register assembly loss
    build cancel      Cancel a build and release reservations
    build status      Update a build order status
    build delete      Delete an unexecuted build
    export            Export JSON, component CSV (csv) or stock CSV (stock-csv)
    backup            Create a database backup
    restore           Restore a database backup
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
    add-part         Adiciona um componente ao catálogo
    part-import      Importa componentes do catálogo a partir de CSV
    list-parts       Lista os componentes do catálogo
    search           Pesquisa componentes do catálogo
    part-show        Exibe detalhes e relacionamentos do componente
    part-update      Atualiza os dados principais do componente
    part-delete      Exclui um componente do catálogo sem uso
    part-lookup      Consulta distribuidores para um MPN sem alterar o catálogo
    part-enrich      Aplica dados exatos de distribuidores a um componente existente
    reference add/update/delete Adiciona, atualiza ou exclui uma referência
    alias add/update/delete Adiciona, atualiza ou exclui um identificador alternativo
    parameter add/update/delete Adiciona, atualiza ou exclui um parâmetro
    tag add/update/delete Adiciona, atualiza ou exclui uma tag
    stock-in         Recebe estoque manualmente ou por compra
    stock-import     Importa entradas de estoque de CSV ou XML
    stock-out        Retira estoque
    stock-move       Transfere estoque entre locais
    stock-balance-delete Exclui um saldo de estoque zerado
    stock-lot-delete Exclui um lote de estoque zerado
    stock-movement-delete Estorna uma movimentação de estoque com lançamento compensatório
    stock            Exibe os saldos persistidos
    stock-report     Exibe quantidades e valor estimado do estoque
    stock-history    Exibe o histórico de um componente
    stock-reconcile  Confere saldos persistidos contra lotes de estoque
    daemon           Executa o serviço local para os clientes Web e TUI
    serve            Inicia a interface web local
    tui              Inicia a interface de terminal
    board create      Cria uma placa
    board update      Atualiza uma placa ou revisão
    board delete      Apaga uma placa e montagens relacionadas elegíveis
    bom import        Importa uma BOM do KiCad
    bom import-xml    Importa uma BOM XML do KiCad
    bom check         Verifica a disponibilidade da BOM
    bom report        Exibe o custo estimado da BOM
    bom contents      Exibe todas as linhas da BOM
    bom purchase-list Gera uma lista de compras
    bom purchase-manual Cria uma lista de compras manual
    bom purchase-show Exibe linhas da lista de compras
    bom purchase-status Atualiza o status de uma lista de compras
    bom purchase-delete Exclui uma lista de compras waiting
    bom purchase-line-update Atualiza a quantidade de uma linha de compra
    bom substitute-add Adiciona um substituto aprovado à BOM
    bom line-update   Atualiza uma linha da BOM
    bom line-delete   Exclui uma linha da BOM
    bom line-link     Vincula uma linha da BOM a um componente
    bom receive       Recebe uma linha da lista de compras no estoque
    build plan        Verifica a quantidade montável
    build prepare     Reserva estoque ou cria compra para uma montagem
    build report      Exibe montagens, consumo e custo estimado
    build reserve     Reserva estoque para uma montagem
    build consume     Consome estoque de uma montagem
    build loss        Registra perda durante a montagem
    build cancel      Cancela montagem e libera reservas
    build status      Atualiza o status de uma montagem
    build delete      Apaga uma montagem não executada
    export            Exporta JSON, CSV de componentes (csv) ou estoque (stock-csv)
    backup            Cria um backup do banco
    restore           Restaura um backup do banco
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

#[derive(Debug, Clone, PartialEq)]
struct Options {
    language: Language,
    data_dir: PathBuf,
    command: Command,
}

#[derive(Debug, Clone, PartialEq)]
enum Command {
    Help,
    Version,
    Init,
    Doctor,
    AddPart(catalog::PartInput),
    ImportParts(catalog::PartImportInput),
    ListParts,
    Search(catalog::SearchQuery),
    ShowPart {
        identifier: String,
    },
    UpdatePart(catalog::PartUpdateInput),
    DeletePart {
        identifier: String,
    },
    LookupPart {
        mpn: String,
    },
    EnrichPart {
        identifier: String,
        proposal: Option<distributors::DistributorProposal>,
    },
    AddReference(catalog::ReferenceInput),
    UpdateReference(catalog::ReferenceUpdateInput),
    DeleteReference {
        part_identifier: String,
        id: i64,
    },
    AddAlias(catalog::AliasInput),
    UpdateAlias(catalog::AliasUpdateInput),
    DeleteAlias {
        part_identifier: String,
        id: i64,
    },
    AddParameter(catalog::ParameterInput),
    UpdateParameter(catalog::ParameterUpdateInput),
    DeleteParameter {
        part_identifier: String,
        id: i64,
    },
    AddTag {
        part_identifier: String,
        tag: String,
    },
    UpdateTag {
        part_identifier: String,
        old_tag: String,
        tag: String,
    },
    DeleteTag {
        part_identifier: String,
        tag: String,
    },
    StockIn(inventory::StockInInput),
    StockImport(inventory::StockImportInput),
    StockOut(inventory::StockOutInput),
    StockMove(inventory::StockMoveInput),
    DeleteStockBalance {
        part_identifier: String,
        location: String,
    },
    DeleteStockLot {
        lot_id: i64,
    },
    DeleteStockMovement {
        movement_id: i64,
    },
    Stock {
        search: Option<String>,
    },
    StockReport,
    StockHistory {
        part_identifier: String,
    },
    StockReconcile,
    Daemon {
        bind: String,
        port: u16,
    },
    Serve {
        bind: String,
        port: u16,
    },
    Tui,
    CreateBoard(bom::BoardInput),
    UpdateBoard(bom::BoardUpdateInput),
    DeleteBoard {
        name: String,
        revision: String,
    },
    ImportBom(bom::BomImportInput),
    ImportBomXml(bom::BomXmlImportInput),
    CheckBom {
        board: String,
        revision: String,
    },
    BomContents {
        board: String,
        revision: String,
    },
    BomReport {
        board: String,
        revision: String,
    },
    PurchaseList {
        board: String,
        revision: String,
    },
    ManualPurchase {
        part: String,
        quantity: f64,
        reason: Option<String>,
    },
    PurchaseReceive(bom::PurchaseReceiptInput),
    PurchaseShow {
        list_id: i64,
    },
    PurchaseStatus {
        list_id: i64,
        status: String,
    },
    PurchaseDelete {
        list_id: i64,
    },
    PurchaseLineUpdate {
        list_id: i64,
        line_id: i64,
        required_quantity: f64,
    },
    AddSubstitute(bom::SubstituteInput),
    UpdateBomLine(bom::BomLineUpdateInput),
    DeleteBomLine {
        line_id: i64,
    },
    LinkBomLine {
        line_id: i64,
        part_identifier: String,
    },
    BuildPlan {
        board: String,
        revision: String,
    },
    BuildPrepare {
        board: String,
        revision: String,
        quantity: f64,
    },
    BuildReport,
    BuildReserve(build::BuildReserveInput),
    BuildConsume(build::BuildConsumeInput),
    BuildLoss(build::BuildLossInput),
    BuildCancel {
        order_id: i64,
    },
    BuildStatus {
        order_id: i64,
        status: String,
    },
    BuildDelete {
        order_id: i64,
    },
    Export {
        format: String,
        output: PathBuf,
    },
    Backup {
        output: PathBuf,
    },
    Restore {
        input: PathBuf,
    },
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
    let distributor_settings = distributors::DistributorSettings::from_environment();
    run_with_distributors(arguments, &distributor_settings)
}

#[allow(clippy::too_many_lines)]
fn run_with_distributors<I, T>(
    arguments: I,
    distributor_settings: &distributors::DistributorSettings,
) -> Result<String>
where
    I: IntoIterator<Item = T>,
    T: Into<String>,
{
    let options = parse_options(arguments)?;

    match options.command.clone() {
        Command::Help => Ok(options.language.help().to_owned()),
        Command::Version => Ok(version_text()),
        Command::Init => initialize_database(&options),
        Command::Doctor => inspect_database(&options),
        Command::Daemon { bind, port } | Command::Serve { bind, port } => {
            initialize_database(&options)?;
            web::serve(options.data_dir, options.language, &bind, port)
        }
        Command::Tui => tui::run(options.data_dir, options.language),
        Command::CreateBoard(input) => run_data_command(&options, Command::CreateBoard(input)),
        Command::ImportBom(input) => run_data_command(&options, Command::ImportBom(input)),
        Command::ImportBomXml(input) => run_data_command(&options, Command::ImportBomXml(input)),
        Command::ShowPart { identifier } => {
            run_data_command(&options, Command::ShowPart { identifier })
        }
        Command::UpdatePart(input) => run_data_command(&options, Command::UpdatePart(input)),
        Command::LookupPart { mpn } => {
            let lookup = distributors::lookup(&mpn, &options.data_dir, distributor_settings)?;
            Ok(distributors::format_lookup(&lookup))
        }
        Command::EnrichPart {
            identifier,
            proposal,
        } => {
            let database_path = database_path(&options.data_dir);
            if !database_path.exists() {
                return Err(AppError::Operation(format!(
                    "database not found at {}",
                    database_path.display()
                )));
            }
            let connection = open_database(&database_path)?;
            apply_migrations(&connection)?;
            if let Some(proposal) = proposal {
                distributors::apply_proposal(&connection, &identifier, &proposal)
            } else {
                distributors::enrich_part(
                    &connection,
                    &options.data_dir,
                    &identifier,
                    distributor_settings,
                )
            }
        }
        Command::CheckBom { board, revision } => {
            run_data_command(&options, Command::CheckBom { board, revision })
        }
        Command::BomContents { board, revision } => {
            run_data_command(&options, Command::BomContents { board, revision })
        }
        Command::BomReport { board, revision } => {
            run_data_command(&options, Command::BomReport { board, revision })
        }
        Command::PurchaseList { board, revision } => {
            run_data_command(&options, Command::PurchaseList { board, revision })
        }
        Command::ManualPurchase {
            part,
            quantity,
            reason,
        } => run_data_command(
            &options,
            Command::ManualPurchase {
                part,
                quantity,
                reason,
            },
        ),
        Command::PurchaseReceive(input) => {
            run_data_command(&options, Command::PurchaseReceive(input))
        }
        Command::PurchaseShow { list_id } => {
            run_data_command(&options, Command::PurchaseShow { list_id })
        }
        Command::AddSubstitute(input) => run_data_command(&options, Command::AddSubstitute(input)),
        Command::BuildPlan { board, revision } => {
            run_data_command(&options, Command::BuildPlan { board, revision })
        }
        Command::BuildReport => run_data_command(&options, Command::BuildReport),
        Command::BuildReserve(input) => run_data_command(&options, Command::BuildReserve(input)),
        Command::BuildConsume(input) => run_data_command(&options, Command::BuildConsume(input)),
        Command::BuildLoss(input) => run_data_command(&options, Command::BuildLoss(input)),
        Command::BuildCancel { order_id } => {
            run_data_command(&options, Command::BuildCancel { order_id })
        }
        Command::Export { format, output } => {
            if format == "json" {
                transfer::export_json(&options.data_dir, &output)
            } else if format == "csv" {
                transfer::export_components_csv(&options.data_dir, &output)
            } else if format == "stock-csv" {
                transfer::export_stock_csv(&options.data_dir, &output)
            } else {
                Err(AppError::InvalidArguments(
                    "error: supported export formats are json, csv and stock-csv".to_owned(),
                ))
            }
        }
        Command::Backup { output } => transfer::backup(&options.data_dir, &output),
        Command::Restore { input } => transfer::restore(&options.data_dir, &input),
        command => run_data_command(&options, command),
    }
}

#[allow(clippy::too_many_lines)]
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
            "export" => {
                let (format, output, consumed) = parse_export_command(&arguments[index + 1..])?;
                command = Some(Command::Export { format, output });
                index += consumed + 1;
            }
            "backup" => {
                let (output, consumed) = parse_output_command(&arguments[index + 1..], "backup")?;
                command = Some(Command::Backup { output });
                index += consumed + 1;
            }
            "restore" => {
                let (input, consumed) = parse_input_command(&arguments[index + 1..], "restore")?;
                command = Some(Command::Restore { input });
                index += consumed + 1;
            }
            "add-part" => {
                command = Some(Command::AddPart(parse_part_input(&arguments[index + 1..])?));
                break;
            }
            "part-import" => {
                command = Some(Command::ImportParts(parse_part_import(
                    &arguments[index + 1..],
                )?));
                break;
            }
            "list-parts" => {
                command = Some(Command::ListParts);
                index += 1;
            }
            "search" => {
                command = Some(Command::Search(parse_search_query(
                    &arguments[index + 1..],
                )?));
                break;
            }
            "part-show" => {
                command = Some(Command::ShowPart {
                    identifier: parse_single_identifier(&arguments[index + 1..], "--part")?,
                });
                break;
            }
            "part-update" => {
                command = Some(Command::UpdatePart(parse_part_update(
                    &arguments[index + 1..],
                )?));
                break;
            }
            "part-delete" => {
                command = Some(Command::DeletePart {
                    identifier: parse_single_identifier(&arguments[index + 1..], "--part")?,
                });
                break;
            }
            "part-lookup" => {
                command = Some(Command::LookupPart {
                    mpn: parse_single_identifier(&arguments[index + 1..], "--mpn")?,
                });
                break;
            }
            "part-enrich" => {
                let (identifier, proposal) = parse_part_enrich(&arguments[index + 1..])?;
                command = Some(Command::EnrichPart {
                    identifier,
                    proposal,
                });
                break;
            }
            "reference" => {
                let (subcommand, consumed) = parse_reference_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "alias" => {
                let (subcommand, consumed) = parse_alias_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "parameter" => {
                let (subcommand, consumed) = parse_parameter_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "tag" => {
                let (subcommand, consumed) = parse_tag_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "stock-in" => {
                command = Some(Command::StockIn(parse_stock_in(&arguments[index + 1..])?));
                break;
            }
            "stock-import" => {
                command = Some(Command::StockImport(parse_stock_import(
                    &arguments[index + 1..],
                )?));
                break;
            }
            "stock-out" => {
                command = Some(Command::StockOut(parse_stock_out(&arguments[index + 1..])?));
                break;
            }
            "stock-move" => {
                command = Some(Command::StockMove(parse_stock_move(
                    &arguments[index + 1..],
                )?));
                break;
            }
            "stock-balance-delete" => {
                command = Some(parse_stock_balance_delete(&arguments[index + 1..])?);
                break;
            }
            "stock-lot-delete" => {
                command = Some(parse_stock_id_command(
                    &arguments[index + 1..],
                    "stock-lot-delete",
                    &["--lot", "--id"],
                    |lot_id| Command::DeleteStockLot { lot_id },
                )?);
                break;
            }
            "stock-movement-delete" => {
                command = Some(parse_stock_id_command(
                    &arguments[index + 1..],
                    "stock-movement-delete",
                    &["--movement", "--id"],
                    |movement_id| Command::DeleteStockMovement { movement_id },
                )?);
                break;
            }
            "stock" => {
                command = Some(Command::Stock {
                    search: parse_optional_search(&arguments[index + 1..])?,
                });
                break;
            }
            "stock-report" => {
                if index + 1 != arguments.len() {
                    return Err(AppError::InvalidArguments(
                        "error: stock-report does not accept command options".to_owned(),
                    ));
                }
                command = Some(Command::StockReport);
                break;
            }
            "stock-history" => {
                command = Some(Command::StockHistory {
                    part_identifier: parse_single_identifier(&arguments[index + 1..], "--part")?,
                });
                break;
            }
            "stock-reconcile" => {
                if index + 1 != arguments.len() {
                    return Err(AppError::InvalidArguments(
                        "error: stock-reconcile does not accept command options".to_owned(),
                    ));
                }
                command = Some(Command::StockReconcile);
                break;
            }
            "serve" => {
                let (bind, port) = parse_serve_options(&arguments[index + 1..])?;
                command = Some(Command::Serve { bind, port });
                break;
            }
            "daemon" => {
                let (bind, port) = parse_serve_options(&arguments[index + 1..])?;
                command = Some(Command::Daemon { bind, port });
                break;
            }
            "tui" => {
                if index + 1 != arguments.len() {
                    return Err(AppError::InvalidArguments(
                        "error: tui does not accept command options yet".to_owned(),
                    ));
                }
                command = Some(Command::Tui);
                break;
            }
            "board" => {
                let (subcommand, consumed) = parse_board_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "bom" => {
                let (subcommand, consumed) = parse_bom_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
            }
            "build" => {
                let (subcommand, consumed) = parse_build_command(&arguments[index + 1..])?;
                command = Some(subcommand);
                index += consumed + 1;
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

fn parse_part_input(arguments: &[String]) -> Result<catalog::PartInput> {
    let mut part_number = None;
    let mut company_part_number = None;
    let mut manufacturer = None;
    let mut manufacturer_part_number = None;
    let mut description = None;
    let mut category = None;
    let mut value = None;
    let mut unit = None;
    let mut footprint = None;
    let mut symbol = None;
    let mut index = 0;

    while index < arguments.len() {
        let (option, value_ref) = required_option_value(arguments, index)?;
        match option {
            "--part-number" => part_number = Some(value_ref),
            "--company-part-number" => company_part_number = Some(value_ref),
            "--manufacturer" => manufacturer = Some(value_ref),
            "--manufacturer-part-number" | "--mpn" => manufacturer_part_number = Some(value_ref),
            "--description" => description = Some(value_ref),
            "--category" => category = Some(value_ref),
            "--value" => value = Some(value_ref),
            "--unit" => unit = Some(value_ref),
            "--footprint" => footprint = Some(value_ref),
            "--symbol" => symbol = Some(value_ref),
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected add-part option '{option}'"
                )));
            }
        }
        index += 2;
    }

    Ok(catalog::PartInput {
        part_number: required_value(part_number, "--part-number")?,
        company_part_number: required_value(company_part_number, "--company-part-number")?,
        manufacturer: required_value(manufacturer, "--manufacturer")?,
        manufacturer_part_number: required_value(
            manufacturer_part_number,
            "--manufacturer-part-number",
        )?,
        description: required_value(description, "--description")?,
        category,
        value,
        unit,
        footprint,
        symbol,
    })
}

fn parse_search_query(arguments: &[String]) -> Result<catalog::SearchQuery> {
    if arguments.len() != 2 && arguments.len() != 3 {
        return Err(AppError::InvalidArguments(
            "error: search requires one filter and one value".to_owned(),
        ));
    }
    let field = match arguments.first().map(String::as_str) {
        Some("--text") => catalog::SearchField::Text,
        Some("--part-number") => catalog::SearchField::PartNumber,
        Some("--company-part-number") => catalog::SearchField::CompanyPartNumber,
        Some("--manufacturer-part-number" | "--mpn") => {
            catalog::SearchField::ManufacturerPartNumber
        }
        Some("--tag") => catalog::SearchField::Tag,
        Some("--parameter") => {
            let value = arguments.get(1).ok_or_else(|| {
                AppError::InvalidArguments("error: --parameter requires NAME=VALUE".to_owned())
            })?;
            let (name, parameter_value) = value.split_once('=').ok_or_else(|| {
                AppError::InvalidArguments("error: --parameter requires NAME=VALUE".to_owned())
            })?;
            return Ok(catalog::SearchQuery {
                field: catalog::SearchField::Parameter {
                    name: name.to_owned(),
                    value: parameter_value.to_owned(),
                },
                value: parameter_value.to_owned(),
            });
        }
        Some(option) => {
            return Err(AppError::InvalidArguments(format!(
                "error: unexpected search option '{option}'"
            )));
        }
        None => unreachable!("length was checked above"),
    };

    Ok(catalog::SearchQuery {
        field,
        value: arguments
            .get(1)
            .cloned()
            .ok_or_else(|| AppError::InvalidArguments("error: search needs a value".to_owned()))?,
    })
}

fn parse_reference_command(arguments: &[String]) -> Result<(Command, usize)> {
    let action = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: reference requires add, update, or delete".to_owned())
    })?;
    if !matches!(action, "add" | "update" | "delete") {
        return Err(AppError::InvalidArguments(
            "error: reference supports only 'add', 'update', or 'delete'".to_owned(),
        ));
    }
    let mut id = None;
    let mut part_identifier = None;
    let mut reference_type = None;
    let mut title = None;
    let mut url = None;
    let mut local_path = None;
    let mut description = None;
    let mut index = 1;
    while index < arguments.len() {
        let (option, value) = required_option_value(arguments, index)?;
        match option {
            "--id" => {
                id = Some(value.parse::<i64>().map_err(|_| {
                    AppError::InvalidArguments("error: --id must be an integer".to_owned())
                })?);
            }
            "--part" => part_identifier = Some(value),
            "--type" => reference_type = Some(value),
            "--title" => title = Some(value),
            "--url" => url = Some(value),
            "--local-path" => local_path = Some(value),
            "--description" => description = Some(value),
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected reference option '{option}'"
                )));
            }
        }
        index += 2;
    }
    if action == "delete" {
        return Ok((
            Command::DeleteReference {
                part_identifier: required_value(part_identifier, "--part")?,
                id: required_value(id, "--id")?,
            },
            arguments.len(),
        ));
    }
    if url.is_none() && local_path.is_none() {
        return Err(AppError::InvalidArguments(
            "error: reference requires --url or --local-path".to_owned(),
        ));
    }
    Ok((
        if action == "add" {
            Command::AddReference(catalog::ReferenceInput {
                part_identifier: required_value(part_identifier, "--part")?,
                reference_type: required_value(reference_type, "--type")?,
                title: required_value(title, "--title")?,
                url,
                local_path,
                description,
            })
        } else {
            Command::UpdateReference(catalog::ReferenceUpdateInput {
                id: required_value(id, "--id")?,
                part_identifier: required_value(part_identifier, "--part")?,
                reference_type: required_value(reference_type, "--type")?,
                title: required_value(title, "--title")?,
                url,
                local_path,
                description,
            })
        },
        arguments.len(),
    ))
}

fn parse_alias_command(arguments: &[String]) -> Result<(Command, usize)> {
    let action = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: alias requires add, update, or delete".to_owned())
    })?;
    if !matches!(action, "add" | "update" | "delete") {
        return Err(AppError::InvalidArguments(
            "error: alias supports only 'add', 'update', or 'delete'".to_owned(),
        ));
    }
    let mut id = None;
    let mut part_identifier = None;
    let mut value = None;
    let mut kind = None;
    let mut index = 1;
    while index < arguments.len() {
        let (option, option_value) = required_option_value(arguments, index)?;
        match option {
            "--id" => {
                id = Some(option_value.parse::<i64>().map_err(|_| {
                    AppError::InvalidArguments("error: --id must be an integer".to_owned())
                })?);
            }
            "--part" => part_identifier = Some(option_value),
            "--value" => value = Some(option_value),
            "--kind" => kind = Some(option_value),
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected alias option '{option}'"
                )));
            }
        }
        index += 2;
    }
    Ok((
        if action == "add" {
            Command::AddAlias(catalog::AliasInput {
                part_identifier: required_value(part_identifier, "--part")?,
                value: required_value(value, "--value")?,
                kind: kind.unwrap_or_else(|| "other".to_owned()),
            })
        } else if action == "delete" {
            Command::DeleteAlias {
                part_identifier: required_value(part_identifier, "--part")?,
                id: required_value(id, "--id")?,
            }
        } else {
            Command::UpdateAlias(catalog::AliasUpdateInput {
                id: required_value(id, "--id")?,
                part_identifier: required_value(part_identifier, "--part")?,
                value: required_value(value, "--value")?,
                kind: kind.unwrap_or_else(|| "other".to_owned()),
            })
        },
        arguments.len(),
    ))
}

fn parse_parameter_command(arguments: &[String]) -> Result<(Command, usize)> {
    let action = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: parameter requires add, update, or delete".to_owned())
    })?;
    if !matches!(action, "add" | "update" | "delete") {
        return Err(AppError::InvalidArguments(
            "error: parameter supports only 'add', 'update', or 'delete'".to_owned(),
        ));
    }
    let mut id = None;
    let mut part_identifier = None;
    let mut name = None;
    let mut value = None;
    let mut unit = None;
    let mut tolerance = None;
    let mut index = 1;
    while index < arguments.len() {
        let (option, option_value) = required_option_value(arguments, index)?;
        match option {
            "--id" => {
                id = Some(option_value.parse::<i64>().map_err(|_| {
                    AppError::InvalidArguments("error: --id must be an integer".to_owned())
                })?);
            }
            "--part" => part_identifier = Some(option_value),
            "--name" => name = Some(option_value),
            "--value" => value = Some(option_value),
            "--unit" => unit = Some(option_value),
            "--tolerance" => tolerance = Some(option_value),
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected parameter option '{option}'"
                )));
            }
        }
        index += 2;
    }
    Ok((
        if action == "add" {
            Command::AddParameter(catalog::ParameterInput {
                part_identifier: required_value(part_identifier, "--part")?,
                name: required_value(name, "--name")?,
                value: required_value(value, "--value")?,
                unit,
                tolerance,
            })
        } else if action == "delete" {
            Command::DeleteParameter {
                part_identifier: required_value(part_identifier, "--part")?,
                id: required_value(id, "--id")?,
            }
        } else {
            Command::UpdateParameter(catalog::ParameterUpdateInput {
                id: required_value(id, "--id")?,
                part_identifier: required_value(part_identifier, "--part")?,
                name: required_value(name, "--name")?,
                value: required_value(value, "--value")?,
                unit,
                tolerance,
            })
        },
        arguments.len(),
    ))
}

fn parse_tag_command(arguments: &[String]) -> Result<(Command, usize)> {
    let action = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: tag requires add, update, or delete".to_owned())
    })?;
    if !matches!(action, "add" | "update" | "delete") {
        return Err(AppError::InvalidArguments(
            "error: tag supports only 'add', 'update', or 'delete'".to_owned(),
        ));
    }
    let mut old_tag = None;
    let mut part_identifier = None;
    let mut tag = None;
    let mut index = 1;
    while index < arguments.len() {
        let (option, option_value) = required_option_value(arguments, index)?;
        match option {
            "--part" => part_identifier = Some(option_value),
            "--old" => old_tag = Some(option_value),
            "--tag" => tag = Some(option_value),
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected tag option '{option}'"
                )));
            }
        }
        index += 2;
    }
    Ok((
        if action == "add" {
            Command::AddTag {
                part_identifier: required_value(part_identifier, "--part")?,
                tag: required_value(tag, "--tag")?,
            }
        } else if action == "delete" {
            Command::DeleteTag {
                part_identifier: required_value(part_identifier, "--part")?,
                tag: required_value(tag, "--tag")?,
            }
        } else {
            Command::UpdateTag {
                part_identifier: required_value(part_identifier, "--part")?,
                old_tag: required_value(old_tag, "--old")?,
                tag: required_value(tag, "--tag")?,
            }
        },
        arguments.len(),
    ))
}

fn parse_part_enrich(
    arguments: &[String],
) -> Result<(String, Option<distributors::DistributorProposal>)> {
    if !arguments.len().is_multiple_of(2) {
        return Err(AppError::InvalidArguments(
            "error: every option requires a value".to_owned(),
        ));
    }
    let mut identifier = None;
    let mut mpn = None;
    let mut distributor = None;
    let mut manufacturer = None;
    let mut description = None;
    let mut category = None;
    let mut footprint = None;
    let mut datasheet_url = None;
    let mut product_url = None;
    let mut reference_description = None;
    let mut parameters = Vec::new();
    let mut reviewed = false;
    let mut index = 0;
    while index < arguments.len() {
        let option = arguments[index].as_str();
        let value = arguments[index + 1].clone();
        match option {
            "--part" | "--identifier" => identifier = Some(value),
            "--mpn" => {
                mpn = Some(value);
                reviewed = true;
            }
            "--distributor" => {
                distributor = Some(value);
                reviewed = true;
            }
            "--manufacturer" => {
                manufacturer = Some(value);
                reviewed = true;
            }
            "--description" => {
                description = Some(value);
                reviewed = true;
            }
            "--category" => {
                category = Some(value);
                reviewed = true;
            }
            "--footprint" => {
                footprint = Some(value);
                reviewed = true;
            }
            "--datasheet-url" => {
                datasheet_url = Some(value);
                reviewed = true;
            }
            "--product-url" => {
                product_url = Some(value);
                reviewed = true;
            }
            "--reference-description" => {
                reference_description = Some(value);
                reviewed = true;
            }
            "--parameter" => {
                let (name, parameter_value) = value.split_once('=').ok_or_else(|| {
                    AppError::InvalidArguments("error: --parameter requires NAME=VALUE".to_owned())
                })?;
                parameters.push(distributors::DistributorParameter {
                    name: name.trim().to_owned(),
                    value: parameter_value.trim().to_owned(),
                });
                reviewed = true;
            }
            _ => {
                return Err(AppError::InvalidArguments(format!(
                    "error: unexpected part-enrich option '{option}'"
                )));
            }
        }
        index += 2;
    }
    let identifier = required_value(identifier, "--part")?;
    let proposal = reviewed.then(|| {
        distributors::proposal_from_enrich_fields(
            mpn,
            distributor,
            manufacturer,
            description,
            category,
            footprint,
            datasheet_url,
            product_url,
            reference_description,
            parameters,
        )
    });
    Ok((identifier, proposal))
}

fn parse_part_update(arguments: &[String]) -> Result<catalog::PartUpdateInput> {
    let mut identifier = None;
    let mut part_number = None;
    let mut company_part_number = None;
    let mut manufacturer = None;
    let mut manufacturer_part_number = None;
    let mut description = None;
    let mut category = None;
    let mut value = None;
    let mut unit = None;
    let mut footprint = None;
    let mut symbol = None;
    let mut currency = None;
    parse_pairs(arguments, |option, option_value| match option {
        "--part" | "--identifier" => {
            identifier = Some(option_value);
            Ok(())
        }
        "--part-number" => {
            part_number = Some(option_value);
            Ok(())
        }
        "--company-part-number" => {
            company_part_number = Some(option_value);
            Ok(())
        }
        "--manufacturer" => {
            manufacturer = Some(option_value);
            Ok(())
        }
        "--manufacturer-part-number" => {
            manufacturer_part_number = Some(option_value);
            Ok(())
        }
        "--description" => {
            description = Some(option_value);
            Ok(())
        }
        "--category" => {
            category = Some(option_value);
            Ok(())
        }
        "--value" => {
            value = Some(option_value);
            Ok(())
        }
        "--unit" => {
            unit = Some(option_value);
            Ok(())
        }
        "--footprint" => {
            footprint = Some(option_value);
            Ok(())
        }
        "--symbol" => {
            symbol = Some(option_value);
            Ok(())
        }
        "--currency" => {
            currency = Some(option_value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected part-update option '{option}'"
        ))),
    })?;
    Ok(catalog::PartUpdateInput {
        identifier: required_value(identifier, "--part")?,
        part_number,
        company_part_number,
        manufacturer,
        manufacturer_part_number,
        description,
        category,
        value,
        unit,
        footprint,
        symbol,
        currency,
    })
}

fn parse_stock_in(arguments: &[String]) -> Result<inventory::StockInInput> {
    let mut part_identifier = None;
    let mut quantity = None;
    let mut location = None;
    let mut lot = None;
    let mut unit_cost = None;
    let mut source = "manual".to_owned();
    parse_pairs(arguments, |option, value| match option {
        "--part" | "--mpn" => {
            part_identifier = Some(value);
            Ok(())
        }

        "--quantity" => {
            quantity = Some(parse_number(&value, option)?);
            Ok(())
        }
        "--location" => {
            location = Some(value);
            Ok(())
        }
        "--lot" => {
            lot = Some(value);
            Ok(())
        }
        "--unit-cost" => {
            unit_cost = Some(parse_number(&value, option)?);
            Ok(())
        }
        "--source" => {
            source = value;
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected stock-in option '{option}'"
        ))),
    })?;
    Ok(inventory::StockInInput {
        part_identifier: required_value(part_identifier, "--part")?,
        quantity: required_value(quantity, "--quantity")?,
        location: required_value(location, "--location")?,
        lot,
        unit_cost,
        source,
    })
}

fn parse_stock_import(arguments: &[String]) -> Result<inventory::StockImportInput> {
    let mut file = None;
    parse_pairs(arguments, |option, value| match option {
        "--file" => {
            file = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected stock-import option '{option}'"
        ))),
    })?;
    Ok(inventory::StockImportInput {
        file: PathBuf::from(required_value(file, "--file")?),
    })
}

fn parse_part_import(arguments: &[String]) -> Result<catalog::PartImportInput> {
    let mut file = None;
    parse_pairs(arguments, |option, value| match option {
        "--file" => {
            file = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected part-import option '{option}'"
        ))),
    })?;
    Ok(catalog::PartImportInput {
        file: PathBuf::from(required_value(file, "--file")?),
    })
}

fn parse_stock_out(arguments: &[String]) -> Result<inventory::StockOutInput> {
    let mut part_identifier = None;
    let mut quantity = None;
    let mut location = None;
    let mut reason = "manual".to_owned();
    parse_pairs(arguments, |option, value| match option {
        "--part" | "--mpn" => {
            part_identifier = Some(value);
            Ok(())
        }
        "--quantity" => {
            quantity = Some(parse_number(&value, option)?);
            Ok(())
        }
        "--location" => {
            location = Some(value);
            Ok(())
        }
        "--reason" => {
            reason = value;
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected stock-out option '{option}'"
        ))),
    })?;
    Ok(inventory::StockOutInput {
        part_identifier: required_value(part_identifier, "--part")?,
        quantity: required_value(quantity, "--quantity")?,
        location: required_value(location, "--location")?,
        reason,
    })
}

fn parse_stock_move(arguments: &[String]) -> Result<inventory::StockMoveInput> {
    let mut part_identifier = None;
    let mut quantity = None;
    let mut from = None;
    let mut to = None;
    parse_pairs(arguments, |option, value| match option {
        "--part" | "--mpn" => {
            part_identifier = Some(value);
            Ok(())
        }
        "--quantity" => {
            quantity = Some(parse_number(&value, option)?);
            Ok(())
        }
        "--from" => {
            from = Some(value);
            Ok(())
        }
        "--to" => {
            to = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected stock-move option '{option}'"
        ))),
    })?;
    Ok(inventory::StockMoveInput {
        part_identifier: required_value(part_identifier, "--part")?,
        quantity: required_value(quantity, "--quantity")?,
        from: required_value(from, "--from")?,
        to: required_value(to, "--to")?,
    })
}

fn parse_stock_balance_delete(arguments: &[String]) -> Result<Command> {
    let mut part_identifier = None;
    let mut location = None;
    parse_pairs(arguments, |option, value| match option {
        "--part" | "--mpn" => {
            part_identifier = Some(value);
            Ok(())
        }
        "--location" => {
            location = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected stock-balance-delete option '{option}'"
        ))),
    })?;
    Ok(Command::DeleteStockBalance {
        part_identifier: required_value(part_identifier, "--part")?,
        location: required_value(location, "--location")?,
    })
}

fn parse_stock_id_command(
    arguments: &[String],
    command: &str,
    options: &[&str],
    build: impl FnOnce(i64) -> Command,
) -> Result<Command> {
    let mut id = None;
    parse_pairs(arguments, |option, value| {
        if options.contains(&option) {
            id = Some(value.parse::<i64>().map_err(|_| {
                AppError::InvalidArguments(format!("error: {command} requires an integer id"))
            })?);
            Ok(())
        } else {
            Err(AppError::InvalidArguments(format!(
                "error: unexpected {command} option '{option}'"
            )))
        }
    })?;
    Ok(build(required_value(id, options[0])?))
}

fn parse_bool(value: &str, option: &str) -> Result<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "y" | "on" => Ok(true),
        "false" | "0" | "no" | "n" | "off" => Ok(false),
        _ => Err(AppError::InvalidArguments(format!(
            "error: {option} must be true or false"
        ))),
    }
}

fn parse_optional_search(arguments: &[String]) -> Result<Option<String>> {
    if arguments.is_empty() {
        return Ok(None);
    }
    if arguments.len() == 2 && arguments[0] == "--search" {
        return Ok(Some(arguments[1].clone()));
    }
    Err(AppError::InvalidArguments(
        "error: stock accepts only --search VALUE".to_owned(),
    ))
}

fn parse_serve_options(arguments: &[String]) -> Result<(String, u16)> {
    let mut bind = "127.0.0.1".to_owned();
    let mut port = 8080;
    parse_pairs(arguments, |option, value| match option {
        "--bind" => {
            bind = value;
            Ok(())
        }
        "--port" => {
            port = value.parse::<u16>().map_err(|_| {
                AppError::InvalidArguments("error: --port requires a number".to_owned())
            })?;
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected serve option '{option}'"
        ))),
    })?;
    Ok((bind, port))
}

#[allow(clippy::too_many_lines)]
fn parse_board_command(arguments: &[String]) -> Result<(Command, usize)> {
    let subcommand = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: board requires a subcommand".to_owned())
    })?;
    if !matches!(subcommand, "create" | "update" | "delete") {
        return Err(AppError::InvalidArguments(
            "error: board supports only 'create', 'update' and 'delete'".to_owned(),
        ));
    }
    if subcommand == "update" {
        let mut board = None;
        let mut name = None;
        let mut revision = None;
        let mut description = None;
        let mut revision_name = None;
        let mut source_file = None;
        parse_pairs(&arguments[1..], |option, value| match option {
            "--board" | "--old-name" => {
                board = Some(value);
                Ok(())
            }
            "--name" | "--new-name" => {
                name = Some(value);
                Ok(())
            }
            "--revision" => {
                revision = Some(value);
                Ok(())
            }
            "--description" => {
                description = Some(value);
                Ok(())
            }
            "--revision-name" => {
                revision_name = Some(value);
                Ok(())
            }
            "--source-file" => {
                source_file = Some(value);
                Ok(())
            }
            _ => Err(AppError::InvalidArguments(format!(
                "error: unexpected board update option '{option}'"
            ))),
        })?;
        let board = required_value(board, "--board")?;
        return Ok((
            Command::UpdateBoard(bom::BoardUpdateInput {
                name: name.unwrap_or_else(|| board.clone()),
                board,
                revision,
                description,
                revision_name,
                source_file,
            }),
            arguments.len(),
        ));
    }
    if subcommand == "delete" {
        let mut name = None;
        let mut revision = None;
        parse_pairs(&arguments[1..], |option, value| match option {
            "--name" | "--board" => {
                name = Some(value);
                Ok(())
            }
            "--revision" => {
                revision = Some(value);
                Ok(())
            }
            _ => Err(AppError::InvalidArguments(format!(
                "error: unexpected board delete option '{option}'"
            ))),
        })?;
        return Ok((
            Command::DeleteBoard {
                name: required_value(name, "--name")?,
                revision: required_value(revision, "--revision")?,
            },
            arguments.len(),
        ));
    }
    let mut name = None;
    let mut description = None;
    parse_pairs(&arguments[1..], |option, value| match option {
        "--name" => {
            name = Some(value);
            Ok(())
        }
        "--description" => {
            description = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected board option '{option}'"
        ))),
    })?;
    Ok((
        Command::CreateBoard(bom::BoardInput {
            name: required_value(name, "--name")?,
            description,
        }),
        arguments.len(),
    ))
}

#[allow(clippy::too_many_lines)]
fn parse_bom_command(arguments: &[String]) -> Result<(Command, usize)> {
    let subcommand = arguments
        .first()
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidArguments("error: bom requires a subcommand".to_owned()))?;
    match subcommand {
        "import" => {
            let mut board = None;
            let mut revision = None;
            let mut file = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--board" => {
                    board = Some(value);
                    Ok(())
                }
                "--revision" => {
                    revision = Some(value);
                    Ok(())
                }
                "--file" => {
                    file = Some(PathBuf::from(value));
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom import option '{option}'"
                ))),
            })?;
            Ok((
                Command::ImportBom(bom::BomImportInput {
                    board: board.unwrap_or_default(),
                    revision: required_value(revision, "--revision")?,
                    file: required_value(file, "--file")?,
                }),
                arguments.len(),
            ))
        }
        "import-xml" => {
            let mut board = None;
            let mut revision = None;
            let mut file = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--board" => {
                    board = Some(value);
                    Ok(())
                }
                "--revision" => {
                    revision = Some(value);
                    Ok(())
                }
                "--file" => {
                    file = Some(PathBuf::from(value));
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom import-xml option '{option}'"
                ))),
            })?;
            Ok((
                Command::ImportBomXml(bom::BomXmlImportInput {
                    board: board.unwrap_or_default(),
                    revision: required_value(revision, "--revision")?,
                    file: required_value(file, "--file")?,
                }),
                arguments.len(),
            ))
        }
        "check" | "contents" | "report" | "purchase-list" => {
            let mut board = None;
            let mut revision = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--board" => {
                    board = Some(value);
                    Ok(())
                }
                "--revision" => {
                    revision = Some(value);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom option '{option}'"
                ))),
            })?;
            let board = required_value(board, "--board")?;
            let revision = required_value(revision, "--revision")?;
            let command = if subcommand == "check" {
                Command::CheckBom { board, revision }
            } else if subcommand == "contents" {
                Command::BomContents { board, revision }
            } else if subcommand == "report" {
                Command::BomReport { board, revision }
            } else {
                Command::PurchaseList { board, revision }
            };
            Ok((command, arguments.len()))
        }
        "purchase-manual" => {
            let mut part = None;
            let mut quantity = None;
            let mut reason = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--part" | "--mpn" => {
                    part = Some(value);
                    Ok(())
                }
                "--quantity" => {
                    quantity = Some(parse_number(&value, option)?);
                    Ok(())
                }
                "--reason" => {
                    reason = Some(value);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom purchase-manual option '{option}'"
                ))),
            })?;
            Ok((
                Command::ManualPurchase {
                    part: required_value(part, "--part")?,
                    quantity: required_value(quantity, "--quantity")?,
                    reason,
                },
                arguments.len(),
            ))
        }
        "receive" => {
            let mut list_id = None;
            let mut part = None;
            let mut quantity = None;
            let mut location = None;
            let mut lot = None;
            let mut unit_cost = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--list" => {
                    list_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --list must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--part" | "--mpn" => {
                    part = Some(value);
                    Ok(())
                }
                "--quantity" => {
                    quantity = Some(parse_number(&value, option)?);
                    Ok(())
                }
                "--location" => {
                    location = Some(value);
                    Ok(())
                }
                "--lot" => {
                    lot = Some(value);
                    Ok(())
                }
                "--unit-cost" => {
                    unit_cost = Some(parse_number(&value, option)?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom receive option '{option}'"
                ))),
            })?;
            Ok((
                Command::PurchaseReceive(bom::PurchaseReceiptInput {
                    purchase_list_id: required_value(list_id, "--list")?,
                    part_identifier: required_value(part, "--part")?,
                    quantity: required_value(quantity, "--quantity")?,
                    location: required_value(location, "--location")?,
                    lot,
                    unit_cost,
                }),
                arguments.len(),
            ))
        }
        "purchase-show" => {
            let mut list_id = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--list" => {
                    list_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --list must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom purchase-show option '{option}'"
                ))),
            })?;
            Ok((
                Command::PurchaseShow {
                    list_id: required_value(list_id, "--list")?,
                },
                arguments.len(),
            ))
        }
        "purchase-status" => {
            let mut list_id = None;
            let mut status = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--list" => {
                    list_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --list must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--status" => {
                    status = Some(value);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom purchase-status option '{option}'"
                ))),
            })?;
            Ok((
                Command::PurchaseStatus {
                    list_id: required_value(list_id, "--list")?,
                    status: required_value(status, "--status")?,
                },
                arguments.len(),
            ))
        }
        "purchase-delete" => {
            let mut list_id = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--list" => {
                    list_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --list must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom purchase-delete option '{option}'"
                ))),
            })?;
            Ok((
                Command::PurchaseDelete {
                    list_id: required_value(list_id, "--list")?,
                },
                arguments.len(),
            ))
        }
        "purchase-line-update" => {
            let mut list_id = None;
            let mut line_id = None;
            let mut required_quantity = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--list" => {
                    list_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --list must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--line" => {
                    line_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --line must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--quantity" => {
                    required_quantity = Some(parse_number(&value, option)?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom purchase-line-update option '{option}'"
                ))),
            })?;
            Ok((
                Command::PurchaseLineUpdate {
                    list_id: required_value(list_id, "--list")?,
                    line_id: required_value(line_id, "--line")?,
                    required_quantity: required_value(required_quantity, "--quantity")?,
                },
                arguments.len(),
            ))
        }
        "substitute-add" => {
            let mut line_id = None;
            let mut part = None;
            let mut note = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--line" => {
                    line_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --line must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--part" | "--mpn" => {
                    part = Some(value);
                    Ok(())
                }
                "--note" => {
                    note = Some(value);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom substitute-add option '{option}'"
                ))),
            })?;
            Ok((
                Command::AddSubstitute(bom::SubstituteInput {
                    bom_line_id: required_value(line_id, "--line")?,
                    substitute_identifier: required_value(part, "--part")?,
                    note,
                }),
                arguments.len(),
            ))
        }
        "line-update" => {
            let mut line_id = None;
            let mut identifier = None;
            let mut description = None;
            let mut quantity = None;
            let mut dnp = None;
            let mut expected_loss = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--line" => {
                    line_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --line must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--identifier" => {
                    identifier = Some(value);
                    Ok(())
                }
                "--description" => {
                    description = Some(value);
                    Ok(())
                }
                "--quantity" => {
                    quantity = Some(parse_number(&value, option)?);
                    Ok(())
                }
                "--dnp" => {
                    dnp = Some(parse_bool(&value, option)?);
                    Ok(())
                }
                "--expected-loss" => {
                    expected_loss = Some(parse_number(&value, option)?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom line-update option '{option}'"
                ))),
            })?;
            Ok((
                Command::UpdateBomLine(bom::BomLineUpdateInput {
                    line_id: required_value(line_id, "--line")?,
                    identifier,
                    description,
                    quantity,
                    dnp,
                    expected_loss,
                }),
                arguments.len(),
            ))
        }
        "line-delete" => {
            let mut line_id = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--line" => {
                    line_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --line must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom line-delete option '{option}'"
                ))),
            })?;
            Ok((
                Command::DeleteBomLine {
                    line_id: required_value(line_id, "--line")?,
                },
                arguments.len(),
            ))
        }
        "line-link" => {
            let mut line_id = None;
            let mut part = None;
            parse_pairs(&arguments[1..], |option, value| match option {
                "--line" => {
                    line_id = Some(value.parse::<i64>().map_err(|_| {
                        AppError::InvalidArguments("error: --line must be an integer".to_owned())
                    })?);
                    Ok(())
                }
                "--part" | "--mpn" => {
                    part = Some(value);
                    Ok(())
                }
                _ => Err(AppError::InvalidArguments(format!(
                    "error: unexpected bom line-link option '{option}'"
                ))),
            })?;
            Ok((
                Command::LinkBomLine {
                    line_id: required_value(line_id, "--line")?,
                    part_identifier: required_value(part, "--part")?,
                },
                arguments.len(),
            ))
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unsupported bom subcommand '{subcommand}'"
        ))),
    }
}

#[allow(clippy::too_many_lines)]
fn parse_build_command(arguments: &[String]) -> Result<(Command, usize)> {
    let subcommand = arguments.first().map(String::as_str).ok_or_else(|| {
        AppError::InvalidArguments("error: build requires a subcommand".to_owned())
    })?;
    let mut board = None;
    let mut revision = None;
    let mut order_id = None;
    let mut quantity = None;
    let mut part = None;
    let mut reason = None;
    let mut output_part = None;
    let mut output_location = None;
    let mut status = None;
    parse_pairs(&arguments[1..], |option, value| match option {
        "--board" => {
            board = Some(value);
            Ok(())
        }
        "--revision" => {
            revision = Some(value);
            Ok(())
        }
        "--order" => {
            order_id = Some(value.parse::<i64>().map_err(|_| {
                AppError::InvalidArguments("error: --order must be an integer".to_owned())
            })?);
            Ok(())
        }
        "--quantity" => {
            quantity = Some(value.parse::<f64>().map_err(|_| {
                AppError::InvalidArguments("error: --quantity must be a number".to_owned())
            })?);
            Ok(())
        }
        "--part" => {
            part = Some(value);
            Ok(())
        }
        "--reason" => {
            reason = Some(value);
            Ok(())
        }
        "--output-part" => {
            output_part = Some(value);
            Ok(())
        }
        "--output-location" => {
            output_location = Some(value);
            Ok(())
        }
        "--status" => {
            status = Some(value);
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected build option '{option}'"
        ))),
    })?;
    let command = match subcommand {
        "plan" => Command::BuildPlan {
            board: required_value(board, "--board")?,
            revision: required_value(revision, "--revision")?,
        },
        "prepare" => Command::BuildPrepare {
            board: required_value(board, "--board")?,
            revision: required_value(revision, "--revision")?,
            quantity: required_value(quantity, "--quantity")?,
        },
        "report" => Command::BuildReport,
        "reserve" => Command::BuildReserve(build::BuildReserveInput {
            board: required_value(board, "--board")?,
            revision: required_value(revision, "--revision")?,
            quantity: required_value(quantity, "--quantity")?,
        }),
        "consume" => Command::BuildConsume(build::BuildConsumeInput {
            order_id: required_value(order_id, "--order")?,
            quantity: required_value(quantity, "--quantity")?,
            output_part,
            output_location,
        }),
        "loss" => Command::BuildLoss(build::BuildLossInput {
            order_id: required_value(order_id, "--order")?,
            part: required_value(part, "--part")?,
            quantity: required_value(quantity, "--quantity")?,
            reason: required_value(reason, "--reason")?,
        }),
        "cancel" => Command::BuildCancel {
            order_id: required_value(order_id, "--order")?,
        },
        "status" => Command::BuildStatus {
            order_id: required_value(order_id, "--order")?,
            status: required_value(status, "--status")?,
        },
        "delete" => Command::BuildDelete {
            order_id: required_value(order_id, "--order")?,
        },
        _ => {
            return Err(AppError::InvalidArguments(format!(
                "error: unsupported build subcommand '{subcommand}'"
            )));
        }
    };
    Ok((command, arguments.len()))
}

fn parse_export_command(arguments: &[String]) -> Result<(String, PathBuf, usize)> {
    let mut format = None;
    let mut output = None;
    parse_pairs(arguments, |option, value| match option {
        "--format" => {
            format = Some(value);
            Ok(())
        }
        "--output" => {
            output = Some(PathBuf::from(value));
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected export option '{option}'"
        ))),
    })?;
    Ok((
        required_value(format, "--format")?,
        required_value(output, "--output")?,
        arguments.len(),
    ))
}

fn parse_output_command(arguments: &[String], command: &str) -> Result<(PathBuf, usize)> {
    let mut output = None;
    parse_pairs(arguments, |option, value| match option {
        "--output" => {
            output = Some(PathBuf::from(value));
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected {command} option '{option}'"
        ))),
    })?;
    Ok((required_value(output, "--output")?, arguments.len()))
}

fn parse_input_command(arguments: &[String], command: &str) -> Result<(PathBuf, usize)> {
    let mut input = None;
    parse_pairs(arguments, |option, value| match option {
        "--input" => {
            input = Some(PathBuf::from(value));
            Ok(())
        }
        _ => Err(AppError::InvalidArguments(format!(
            "error: unexpected {command} option '{option}'"
        ))),
    })?;
    Ok((required_value(input, "--input")?, arguments.len()))
}

fn parse_single_identifier(arguments: &[String], option: &str) -> Result<String> {
    if arguments.len() == 2 && arguments[0] == option {
        return Ok(arguments[1].clone());
    }
    Err(AppError::InvalidArguments(format!(
        "error: command requires {option} VALUE"
    )))
}

fn parse_pairs<F>(arguments: &[String], mut callback: F) -> Result<()>
where
    F: FnMut(&str, String) -> Result<()>,
{
    if !arguments.len().is_multiple_of(2) {
        return Err(AppError::InvalidArguments(
            "error: every option requires a value".to_owned(),
        ));
    }
    let mut index = 0;
    while index < arguments.len() {
        callback(&arguments[index], arguments[index + 1].clone())?;
        index += 2;
    }
    Ok(())
}

fn parse_number(value: &str, option: &str) -> Result<f64> {
    value
        .parse::<f64>()
        .map_err(|_| AppError::InvalidArguments(format!("error: {option} requires a number")))
}

fn required_option_value(arguments: &[String], index: usize) -> Result<(&str, String)> {
    let option = arguments
        .get(index)
        .ok_or_else(|| AppError::InvalidArguments("error: missing option".to_owned()))?;
    let value = arguments.get(index + 1).ok_or_else(|| {
        AppError::InvalidArguments(format!("error: option '{option}' needs a value"))
    })?;
    Ok((option, value.clone()))
}

fn required_value<T>(value: Option<T>, option: &str) -> Result<T> {
    value.ok_or_else(|| {
        AppError::InvalidArguments(format!("error: missing required option {option}"))
    })
}

fn default_data_dir() -> PathBuf {
    if let Some(value) = env::var_os("PARTNEST_DATA_DIR") {
        return PathBuf::from(value);
    }
    if let Some(value) = env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(value).join("partnest");
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/partnest");
    }
    PathBuf::from("data")
}

fn initialize_database(options: &Options) -> Result<String> {
    fs::create_dir_all(&options.data_dir).map_err(operation_error)?;
    let database_path = database_path(&options.data_dir);
    let connection = open_database(&database_path)?;
    apply_migrations(&connection)?;
    transfer::ensure_daily_backup(&options.data_dir)?;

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

#[allow(clippy::too_many_lines)]
fn run_data_command(options: &Options, command: Command) -> Result<String> {
    let database_path = database_path(&options.data_dir);
    if !database_path.exists() {
        return Err(AppError::Operation(format!(
            "database not found at {}",
            database_path.display()
        )));
    }
    let connection = open_database(&database_path)?;
    apply_migrations(&connection)?;
    transfer::ensure_daily_backup(&options.data_dir)?;

    match command {
        Command::AddPart(input) => catalog::add_part(&connection, &input),
        Command::ImportParts(input) => catalog::import_parts(&connection, &input),
        Command::ListParts => catalog::list_parts(&connection),
        Command::Search(query) => catalog::search_parts(&connection, &query),
        Command::ShowPart { identifier } => catalog::show_part(&connection, &identifier),
        Command::UpdatePart(input) => catalog::update_part(&connection, &input),
        Command::DeletePart { identifier } => catalog::delete_part(&connection, &identifier),
        Command::AddReference(input) => catalog::add_reference(&connection, &input),
        Command::UpdateReference(input) => catalog::update_reference(&connection, &input),
        Command::DeleteReference {
            part_identifier,
            id,
        } => catalog::delete_reference(&connection, &part_identifier, id),
        Command::AddAlias(input) => catalog::add_alias(&connection, &input),
        Command::UpdateAlias(input) => catalog::update_alias(&connection, &input),
        Command::DeleteAlias {
            part_identifier,
            id,
        } => catalog::delete_alias(&connection, &part_identifier, id),
        Command::AddParameter(input) => catalog::add_parameter(&connection, &input),
        Command::UpdateParameter(input) => catalog::update_parameter(&connection, &input),
        Command::DeleteParameter {
            part_identifier,
            id,
        } => catalog::delete_parameter(&connection, &part_identifier, id),
        Command::AddTag {
            part_identifier,
            tag,
        } => catalog::add_tag(&connection, &part_identifier, &tag),
        Command::UpdateTag {
            part_identifier,
            old_tag,
            tag,
        } => catalog::update_tag(&connection, &part_identifier, &old_tag, &tag),
        Command::DeleteTag {
            part_identifier,
            tag,
        } => catalog::delete_tag(&connection, &part_identifier, &tag),
        Command::StockIn(input) => inventory::stock_in(&connection, &input),
        Command::StockImport(input) => inventory::import_stock(&connection, &input),
        Command::StockOut(input) => inventory::stock_out(&connection, &input),
        Command::StockMove(input) => inventory::stock_move(&connection, &input),
        Command::DeleteStockBalance {
            part_identifier,
            location,
        } => inventory::delete_stock_balance(&connection, &part_identifier, &location),
        Command::DeleteStockLot { lot_id } => inventory::delete_stock_lot(&connection, lot_id),
        Command::DeleteStockMovement { movement_id } => {
            inventory::reverse_stock_movement(&connection, movement_id)
        }
        Command::Stock { search } => inventory::stock(&connection, search.as_deref()),
        Command::StockReport => inventory::report(&connection),
        Command::StockHistory { part_identifier } => {
            inventory::history(&connection, &part_identifier)
        }
        Command::StockReconcile => inventory::reconcile(&connection),
        Command::CreateBoard(input) => bom::create_board(&connection, &input),
        Command::UpdateBoard(input) => bom::update_board(&connection, &input),
        Command::DeleteBoard { name, revision } => bom::delete_board(&connection, &name, &revision),
        Command::ImportBom(input) => bom::import_bom(&connection, &input),
        Command::ImportBomXml(input) => bom::import_bom_xml(&connection, &input),
        Command::CheckBom { board, revision } => bom::check_bom(&connection, &board, &revision),
        Command::BomContents { board, revision } => bom::contents(&connection, &board, &revision),
        Command::BomReport { board, revision } => bom::report(&connection, &board, &revision),
        Command::PurchaseList { board, revision } => {
            bom::create_purchase_list(&connection, &board, &revision)
        }
        Command::ManualPurchase {
            part,
            quantity,
            reason,
        } => bom::create_manual_purchase_list(&connection, &part, quantity, reason.as_deref()),
        Command::PurchaseReceive(input) => bom::receive_purchase(&connection, &input),
        Command::PurchaseShow { list_id } => bom::show_purchase_list(&connection, list_id),
        Command::PurchaseStatus { list_id, status } => {
            bom::update_purchase_status(&connection, list_id, &status)
        }
        Command::PurchaseDelete { list_id } => bom::delete_purchase_list(&connection, list_id),
        Command::PurchaseLineUpdate {
            list_id,
            line_id,
            required_quantity,
        } => bom::update_purchase_line(&connection, list_id, line_id, required_quantity),
        Command::AddSubstitute(input) => bom::add_substitute(&connection, &input),
        Command::UpdateBomLine(input) => bom::update_bom_line(&connection, &input),
        Command::DeleteBomLine { line_id } => bom::delete_bom_line(&connection, line_id),
        Command::LinkBomLine {
            line_id,
            part_identifier,
        } => bom::link_bom_line_part(&connection, line_id, &part_identifier),
        Command::BuildPlan { board, revision } => build::plan(&connection, &board, &revision),
        Command::BuildPrepare {
            board,
            revision,
            quantity,
        } => build::prepare(&connection, &board, &revision, quantity),
        Command::BuildReport => build::report(&connection),
        Command::BuildReserve(input) => build::reserve(&connection, &input),
        Command::BuildConsume(input) => build::consume(&connection, &input),
        Command::BuildLoss(input) => build::loss(&connection, &input),
        Command::BuildCancel { order_id } => build::cancel(&connection, order_id),
        Command::BuildStatus { order_id, status } => {
            build::update_status(&connection, order_id, &status)
        }
        Command::BuildDelete { order_id } => build::delete(&connection, order_id),
        _ => Err(AppError::InvalidArguments(
            "unsupported catalog command".to_owned(),
        )),
    }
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

#[allow(clippy::too_many_lines)]
pub(crate) fn apply_migrations(connection: &Connection) -> Result<()> {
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

    let bootstrap_applied = migration_applied(connection, 1)?;
    if !bootstrap_applied {
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![1, "bootstrap"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 2)? {
        catalog::apply_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![2, "catalog"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 3)? {
        inventory::apply_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![3, "inventory"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 4)? {
        bom::apply_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![4, "bom"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 5)? {
        build::apply_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![5, "build"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 6)? {
        bom::apply_purchase_receiving_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![6, "purchase receiving"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 7)? {
        bom::apply_substitute_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![7, "BOM substitutes"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 8)? {
        inventory::apply_cost_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![8, "historical movement costs"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 9)? {
        catalog::apply_currency_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![9, "part currency"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 10)? {
        bom::apply_purchase_build_link_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![10, "purchase/build links"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 11)? {
        catalog::apply_footprint_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![11, "part footprint"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 12)? {
        catalog::apply_text_normalization_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![12, "catalog text normalization"],
            )
            .map_err(operation_error)?;
    }

    if !migration_applied(connection, 13)? {
        inventory::apply_reversal_migration(connection)?;
        connection
            .execute(
                "INSERT INTO _partnest_migrations (version, name) VALUES (?1, ?2)",
                params![13, "stock movement reversals"],
            )
            .map_err(operation_error)?;
    }

    Ok(())
}

fn migration_applied(connection: &Connection, version: i64) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM _partnest_migrations WHERE version = ?1)",
            params![version],
            |row| row.get(0),
        )
        .map_err(operation_error)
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

    use crate::{
        distributors::{DistributorSettings, test_support::FakeDistributorServer},
        farnell, mouser,
    };

    use super::{AppError, HELP_EN, HELP_PT_BR, VERSION, run, run_with_distributors};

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
        assert_eq!(migration_count, 13);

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

    #[test]
    fn runs_catalog_flow_through_cli() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0001",
            "--company-part-number",
            "CMP-0001",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Regulador linear 5 V",
            "--footprint",
            "Package_TO_SOT_THT:TO-220-3",
            "--symbol",
            "Regulator_Linear:L7805",
        ])
        .expect("part should be created through the cli");
        let result = run(["--data-dir", &argument, "search", "--mpn", "LM7805"])
            .expect("part should be searchable through the cli");
        assert!(result.contains("PART-0001"));
        let by_symbol = run([
            "--data-dir",
            &argument,
            "search",
            "--text",
            "Regulator_Linear",
        ])
        .expect("part should be searchable by symbol");
        assert!(by_symbol.contains("Regulator_Linear:L7805"));
        let shown = run(["--data-dir", &argument, "part-show", "--part", "PART-0001"])
            .expect("part should be shown through the cli");
        assert!(shown.contains("footprint=Package_TO_SOT_THT:TO-220-3"));
        assert!(shown.contains("symbol=Regulator_Linear:L7805"));
        run([
            "--data-dir",
            &argument,
            "part-update",
            "--part",
            "PART-0001",
            "--symbol",
            "Regulator_Linear:L7805A",
        ])
        .expect("symbol should update through the cli");
        let listed = run(["--data-dir", &argument, "list-parts"])
            .expect("part should be listed through the cli");
        assert!(listed.contains("Package_TO_SOT_THT:TO-220-3"));
        assert!(listed.contains("Regulator_Linear:L7805A"));

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn runs_inventory_flow_through_cli() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0002",
            "--company-part-number",
            "CMP-0002",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM1117",
            "--description",
            "Regulador linear",
        ])
        .expect("part should be created");
        run([
            "--data-dir",
            &argument,
            "stock-in",
            "--part",
            "PART-0002",
            "--quantity",
            "10",
            "--location",
            "Drawer A1",
        ])
        .expect("stock should be received");
        run([
            "--data-dir",
            &argument,
            "stock-move",
            "--part",
            "PART-0002",
            "--quantity",
            "2",
            "--from",
            "Drawer A1",
            "--to",
            "Bench",
        ])
        .expect("stock should be moved");
        run([
            "--data-dir",
            &argument,
            "stock-out",
            "--part",
            "PART-0002",
            "--quantity",
            "1",
            "--location",
            "Bench",
        ])
        .expect("stock should be issued");
        let result = run(["--data-dir", &argument, "stock", "--search", "PART-0002"])
            .expect("stock should be searchable");
        assert!(result.contains("Bench\t1\t0\t1\t"));

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn runs_build_consume_with_assembled_board_output_through_cli() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0001",
            "--company-part-number",
            "CMP-0001",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Regulator",
        ])
        .expect("component should be created");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "ASSY-0001",
            "--company-part-number",
            "CMP-ASSY",
            "--manufacturer",
            "Bench",
            "--manufacturer-part-number",
            "ASSY-0001",
            "--description",
            "Assembled board",
        ])
        .expect("assembled board part should be created");
        run([
            "--data-dir",
            &argument,
            "stock-in",
            "--part",
            "PART-0001",
            "--quantity",
            "2",
            "--location",
            "Drawer",
        ])
        .expect("component stock should be received");
        run([
            "--data-dir",
            &argument,
            "board",
            "create",
            "--name",
            "controller",
            "--description",
            "Main",
        ])
        .expect("board should be created");
        let bom_path = data_dir.join("bom.csv");
        fs::write(&bom_path, "Reference,Quantity,MPN\nU1,1,LM7805\n")
            .expect("BOM fixture should be written");
        run([
            "--data-dir",
            &argument,
            "bom",
            "import",
            "--board",
            "controller",
            "--revision",
            "A",
            "--file",
            bom_path.to_str().expect("fixture path should be UTF-8"),
        ])
        .expect("BOM should be imported");
        run([
            "--data-dir",
            &argument,
            "build",
            "reserve",
            "--board",
            "controller",
            "--revision",
            "A",
            "--quantity",
            "2",
        ])
        .expect("build should be reserved");

        let consumed = run([
            "--data-dir",
            &argument,
            "build",
            "consume",
            "--order",
            "1",
            "--quantity",
            "1",
            "--output-part",
            "ASSY-0001",
            "--output-location",
            "Shelf",
        ])
        .expect("build should consume and register the assembled board");
        assert!(consumed.contains("Consumed 1.000"), "{consumed}");

        let error = run([
            "--data-dir",
            &argument,
            "build",
            "consume",
            "--order",
            "1",
            "--quantity",
            "1",
            "--output-part",
            "ASSY-0001",
        ])
        .expect_err("assembled board and location must be provided together");
        assert!(error.to_string().contains("provided together"), "{error}");

        let stock = run(["--data-dir", &argument, "stock", "--search", "ASSY-0001"])
            .expect("stock should be searchable");
        assert!(stock.contains("Shelf\t1\t0\t1\t"), "{stock}");

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn runs_catalog_maintenance_and_stock_deletion_through_cli() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0001",
            "--company-part-number",
            "CMP-0001",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Regulator",
        ])
        .expect("part should be created");

        for command in [
            vec![
                "--data-dir",
                argument.as_str(),
                "alias",
                "add",
                "--part",
                "PART-0001",
                "--value",
                "ALT-1",
                "--kind",
                "legacy",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "alias",
                "delete",
                "--part",
                "PART-0001",
                "--id",
                "1",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "parameter",
                "add",
                "--part",
                "PART-0001",
                "--name",
                "voltage",
                "--value",
                "5",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "parameter",
                "delete",
                "--part",
                "PART-0001",
                "--id",
                "1",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "tag",
                "add",
                "--part",
                "PART-0001",
                "--tag",
                "through-hole",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "tag",
                "delete",
                "--part",
                "PART-0001",
                "--tag",
                "through-hole",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "reference",
                "add",
                "--part",
                "PART-0001",
                "--type",
                "datasheet",
                "--title",
                "Datasheet",
                "--url",
                "https://example.com/lm7805.pdf",
            ],
            vec![
                "--data-dir",
                argument.as_str(),
                "reference",
                "delete",
                "--part",
                "PART-0001",
                "--id",
                "1",
            ],
        ] {
            let result = run(command.clone())
                .unwrap_or_else(|error| panic!("command {command:?} failed: {error}"));
            assert!(
                result.starts_with("Deleted") || result.starts_with("Added"),
                "{result}"
            );
        }

        run([
            "--data-dir",
            &argument,
            "stock-in",
            "--part",
            "PART-0001",
            "--quantity",
            "1",
            "--location",
            "Drawer",
        ])
        .expect("stock should be received");
        run([
            "--data-dir",
            &argument,
            "stock-out",
            "--part",
            "PART-0001",
            "--quantity",
            "1",
            "--location",
            "Drawer",
        ])
        .expect("stock should be issued");
        assert!(
            run(["--data-dir", &argument, "stock-lot-delete", "--lot", "1",])
                .expect("empty lot should delete")
                .contains("Deleted stock lot")
        );
        assert!(
            run([
                "--data-dir",
                &argument,
                "stock-movement-delete",
                "--movement",
                "2",
            ])
            .expect("issue movement should reverse")
            .contains("Reversed stock movement 2 with compensating movement")
        );
        assert!(
            run([
                "--data-dir",
                &argument,
                "stock-movement-delete",
                "--movement",
                "1",
            ])
            .expect("receipt movement should reverse")
            .contains("Reversed stock movement 1 with compensating movement")
        );
        assert!(
            run([
                "--data-dir",
                &argument,
                "stock-balance-delete",
                "--part",
                "PART-0001",
                "--location",
                "Drawer",
            ])
            .expect("empty balance should delete")
            .contains("Deleted stock balance")
        );
        let error = run([
            "--data-dir",
            &argument,
            "part-delete",
            "--part",
            "PART-0001",
        ])
        .expect_err("part with stock history should remain for audit");
        assert!(error.to_string().contains("stock"), "{error}");
        let history = run([
            "--data-dir",
            &argument,
            "stock-history",
            "--part",
            "PART-0001",
        ])
        .expect("stock history should remain");
        assert_eq!(history.matches("movement=").count(), 4);
        assert!(history.contains("reversal_of=1"));
        assert!(history.contains("reversed_by=3"));
        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn runs_bom_line_maintenance_through_cli() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0001",
            "--company-part-number",
            "CMP-0001",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Regulator",
        ])
        .expect("part should be created");
        run([
            "--data-dir",
            &argument,
            "board",
            "create",
            "--name",
            "controller",
        ])
        .expect("board should be created");
        let bom_path = data_dir.join("bom.csv");
        fs::write(&bom_path, "Reference,Quantity,MPN\nU1,1,UNKNOWN-IC\n")
            .expect("BOM fixture should be written");
        run([
            "--data-dir",
            &argument,
            "bom",
            "import",
            "--board",
            "controller",
            "--revision",
            "A",
            "--file",
            bom_path.to_str().expect("fixture path should be UTF-8"),
        ])
        .expect("BOM should be imported");
        run([
            "--data-dir",
            &argument,
            "bom",
            "line-update",
            "--line",
            "1",
            "--quantity",
            "2",
            "--description",
            "Unknown regulator",
        ])
        .expect("BOM line should update");
        run([
            "--data-dir",
            &argument,
            "bom",
            "purchase-list",
            "--board",
            "controller",
            "--revision",
            "A",
        ])
        .expect("purchase list should be created");
        run([
            "--data-dir",
            &argument,
            "bom",
            "line-link",
            "--line",
            "1",
            "--part",
            "LM7805",
        ])
        .expect("BOM line should link");
        run([
            "--data-dir",
            &argument,
            "bom",
            "receive",
            "--list",
            "1",
            "--part",
            "UNKNOWN-IC",
            "--quantity",
            "1",
            "--location",
            "Drawer",
        ])
        .expect("linked line should receive");

        run([
            "--data-dir",
            &argument,
            "board",
            "create",
            "--name",
            "scratch",
        ])
        .expect("scratch board should be created");
        run([
            "--data-dir",
            &argument,
            "bom",
            "import",
            "--board",
            "scratch",
            "--revision",
            "A",
            "--file",
            bom_path.to_str().expect("fixture path should be UTF-8"),
        ])
        .expect("scratch BOM should import");
        let scratch_line: i64 = Connection::open(data_dir.join("partnest.db"))
            .expect("database should open")
            .query_row(
                "SELECT bl.id FROM bom_lines bl
                 JOIN board_revisions br ON br.id = bl.revision_id
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'scratch'",
                [],
                |row| row.get(0),
            )
            .expect("scratch line should exist");
        run([
            "--data-dir",
            &argument,
            "bom",
            "line-delete",
            "--line",
            &scratch_line.to_string(),
        ])
        .expect("scratch BOM line should delete");
        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }
    #[test]
    #[allow(clippy::too_many_lines)]
    fn runs_cli_parity_commands() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        run(["init", "--data-dir", &argument]).expect("database should initialize");

        assert!(HELP_EN.contains("stock-csv"));
        assert!(HELP_PT_BR.contains("stock-csv"));
        let export_output = data_dir.join("ignored.xml");
        let export_output = export_output.to_string_lossy().into_owned();
        let error = run([
            "--data-dir",
            &argument,
            "export",
            "--format",
            "xml",
            "--output",
            &export_output,
        ])
        .expect_err("unsupported export format should fail");
        assert!(
            error
                .to_string()
                .contains("supported export formats are json, csv and stock-csv"),
            "{error}"
        );

        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-0001",
            "--company-part-number",
            "CMP-0001",
            "--manufacturer",
            "Texas Instruments",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Regulator",
            "--category",
            "ic",
            "--value",
            "5",
            "--unit",
            "V",
            "--footprint",
            "TO-220",
        ])
        .expect("part should be created");
        run([
            "--data-dir",
            &argument,
            "part-update",
            "--part",
            "PART-0001",
            "--currency",
            "USD",
        ])
        .expect("currency should update");
        run([
            "--data-dir",
            &argument,
            "part-update",
            "--part",
            "PART-0001",
            "--description",
            "Regulator 5V",
        ])
        .expect("description should update partially");
        let shown = run(["--data-dir", &argument, "part-show", "--part", "PART-0001"])
            .expect("part should be shown");
        assert!(shown.contains("description=Regulator 5V"), "{shown}");
        assert!(shown.contains("category=ic"), "{shown}");
        assert!(shown.contains("value=5"), "{shown}");
        assert!(shown.contains("unit=V"), "{shown}");
        assert!(shown.contains("footprint=TO-220"), "{shown}");
        assert!(shown.contains("currency=USD"), "{shown}");
        run([
            "--data-dir",
            &argument,
            "part-update",
            "--part",
            "PART-0001",
            "--category",
            "",
        ])
        .expect("category should clear");
        let shown = run(["--data-dir", &argument, "part-show", "--part", "PART-0001"])
            .expect("part should be shown after clearing category");
        assert!(shown.contains("category=\nvalue=5"), "{shown}");
        assert!(shown.contains("currency=USD"), "{shown}");

        run([
            "--data-dir",
            &argument,
            "board",
            "create",
            "--name",
            "controller",
        ])
        .expect("board should be created");
        let updated = run([
            "--data-dir",
            &argument,
            "board",
            "update",
            "--board",
            "controller",
            "--name",
            "main",
            "--description",
            "Main board",
        ])
        .expect("board should update");
        assert_eq!(updated, "Updated board main");
        let bom_path = data_dir.join("bom.csv");
        fs::write(&bom_path, "Reference,Quantity,MPN\nU1,1,LM7805\n")
            .expect("BOM fixture should be written");
        run([
            "--data-dir",
            &argument,
            "bom",
            "import",
            "--board",
            "main",
            "--revision",
            "A",
            "--file",
            bom_path.to_str().expect("fixture path should be UTF-8"),
        ])
        .expect("BOM should import");
        let updated = run([
            "--data-dir",
            &argument,
            "board",
            "update",
            "--board",
            "main",
            "--revision",
            "A",
            "--revision-name",
            "B",
            "--source-file",
            "main.kicad_sch",
        ])
        .expect("revision should update");
        assert_eq!(updated, "Updated board main revision B");
        let contents = run([
            "--data-dir",
            &argument,
            "bom",
            "contents",
            "--board",
            "main",
            "--revision",
            "B",
        ])
        .expect("renamed revision should be readable");
        assert!(contents.contains("LM7805"), "{contents}");

        assert_eq!(
            run([
                "--data-dir",
                &argument,
                "bom",
                "purchase-manual",
                "--part",
                "PART-0001",
                "--quantity",
                "2",
            ])
            .expect("manual purchase list should be created"),
            "Created manual purchase list 1"
        );
        assert_eq!(
            run([
                "--data-dir",
                &argument,
                "bom",
                "purchase-status",
                "--list",
                "1",
                "--status",
                "executed",
            ])
            .expect("purchase status should update"),
            "Updated purchase list 1 status to executed"
        );
        let error = run([
            "--data-dir",
            &argument,
            "bom",
            "purchase-delete",
            "--list",
            "1",
        ])
        .expect_err("executed purchase list should not be deleted");
        assert!(error.to_string().contains("cannot be deleted"), "{error}");
        run([
            "--data-dir",
            &argument,
            "bom",
            "purchase-status",
            "--list",
            "1",
            "--status",
            "waiting",
        ])
        .expect("purchase status should return to waiting");
        assert_eq!(
            run([
                "--data-dir",
                &argument,
                "bom",
                "purchase-delete",
                "--list",
                "1",
            ])
            .expect("waiting purchase list should be deleted"),
            "Deleted purchase list 1"
        );

        run([
            "--data-dir",
            &argument,
            "build",
            "prepare",
            "--board",
            "main",
            "--revision",
            "B",
            "--quantity",
            "1",
        ])
        .expect("planned build should be created");
        assert_eq!(
            run([
                "--data-dir",
                &argument,
                "build",
                "status",
                "--order",
                "1",
                "--status",
                "cancelled",
            ])
            .expect("build status should update"),
            "Updated build order 1 status to cancelled"
        );
        run([
            "--data-dir",
            &argument,
            "build",
            "prepare",
            "--board",
            "main",
            "--revision",
            "B",
            "--quantity",
            "1",
        ])
        .expect("second planned build should be created");
        assert_eq!(
            run(["--data-dir", &argument, "build", "cancel", "--order", "2",])
                .expect("planned build should cancel"),
            "Cancelled build order 2"
        );

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }
    const FARNELL_LOOKUP_RESPONSE: &str = r#"{
        "manufacturerPartNumberSearchReturn": {
            "products": [{
                "manufacturerPartNumber": "LM7805",
                "displayName": "Linear regulator",
                "brandName": "Texas Instruments",
                "datasheets": [{
                    "description": "LM7805 datasheet",
                    "url": "https://example.com/lm7805.pdf"
                }],
                "attributes": [
                    {"attributeLabel": "Package / Case", "attributeValue": "TO-220-3"},
                    {"attributeLabel": "Output Voltage", "attributeValue": "5 V"}
                ]
            }]
        }
    }"#;

    const FARNELL_OTHER_LOOKUP_RESPONSE: &str = r#"{
        "manufacturerPartNumberSearchReturn": {
            "products": [{
                "manufacturerPartNumber": "OTHER-PART",
                "displayName": "Other regulator",
                "brandName": "Acme"
            }]
        }
    }"#;

    const MOUSER_LOOKUP_RESPONSE: &str = r#"{
        "SearchResults": {
            "Parts": [{
                "ManufacturerPartNumber": "LM7805",
                "Manufacturer": "Texas Instruments",
                "Description": "Mouser regulator",
                "Category": "PMIC",
                "DataSheetUrl": "https://example.com/mouser.pdf",
                "ProductAttributes": [
                    {"AttributeName": "Package / Case", "AttributeValue": "TO-220"}
                ]
            }]
        }
    }"#;

    fn farnell_settings(base_url: &str) -> DistributorSettings {
        DistributorSettings {
            digikey: None,
            farnell: Some(farnell::Config {
                api_key: "test-key".to_owned(),
                store_id: "pt.farnell.com".to_owned(),
                api_url: format!("{base_url}/farnell"),
            }),
            mouser: None,
        }
    }

    fn mouser_settings(base_url: &str) -> DistributorSettings {
        DistributorSettings {
            digikey: None,
            farnell: None,
            mouser: Some(mouser::Config {
                api_key: "test-key".to_owned(),
                api_url: format!("{base_url}/mouser"),
            }),
        }
    }

    #[test]
    fn cli_lookup_reviews_and_part_enrich_applies_distributor_data() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        let server = FakeDistributorServer::start(|_, _| (200, FARNELL_LOOKUP_RESPONSE.to_owned()));
        let settings = farnell_settings(&server.base_url);

        assert!(HELP_EN.contains("part-lookup"));
        assert!(HELP_EN.contains("part-enrich"));
        assert!(HELP_PT_BR.contains("part-lookup"));
        assert!(HELP_PT_BR.contains("part-enrich"));

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-LM7805",
            "--company-part-number",
            "CMP-LM7805",
            "--manufacturer",
            "Old maker",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Old description",
        ])
        .expect("part should be created");

        let lookup_output = run_with_distributors(
            ["--data-dir", &argument, "part-lookup", "--mpn", "LM7805"],
            &settings,
        )
        .expect("lookup should render proposal");
        assert!(lookup_output.contains("matched=yes"), "{lookup_output}");
        assert!(
            lookup_output.contains("distributor=Farnell"),
            "{lookup_output}"
        );
        assert!(
            lookup_output.contains("manufacturer=Texas Instruments"),
            "{lookup_output}"
        );
        assert!(
            lookup_output.contains("description=Linear regulator"),
            "{lookup_output}"
        );
        assert!(
            lookup_output.contains("footprint=TO-220-3"),
            "{lookup_output}"
        );
        assert!(
            lookup_output.contains("Output Voltage=5 V"),
            "{lookup_output}"
        );

        let before = run([
            "--data-dir",
            &argument,
            "part-show",
            "--part",
            "PART-LM7805",
        ])
        .expect("part should be shown before enrichment");
        assert!(before.contains("manufacturer=Old maker"), "{before}");
        assert!(before.contains("description=Old description"), "{before}");

        let enriched = run_with_distributors(
            [
                "--data-dir",
                &argument,
                "part-enrich",
                "--part",
                "PART-LM7805",
            ],
            &settings,
        )
        .expect("enrichment should apply exact match");
        assert_eq!(enriched, "Enriched part PART-LM7805 from Farnell (LM7805)");

        let after = run([
            "--data-dir",
            &argument,
            "part-show",
            "--part",
            "PART-LM7805",
        ])
        .expect("part should be shown after enrichment");
        assert!(after.contains("manufacturer=Texas Instruments"), "{after}");
        assert!(after.contains("description=Linear regulator"), "{after}");
        assert!(after.contains("manufacturer_part_number=LM7805"), "{after}");
        assert!(after.contains("footprint=TO-220-3"), "{after}");
        assert!(after.contains("Output Voltage=5 V"), "{after}");
        assert!(
            after.contains("url=https://example.com/lm7805.pdf"),
            "{after}"
        );

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn cli_part_enrich_applies_explicit_reviewed_fields_without_network() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-LM7805",
            "--company-part-number",
            "CMP-LM7805",
            "--manufacturer",
            "Old maker",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Old description",
        ])
        .expect("part should be created");

        let enriched = run_with_distributors(
            [
                "--data-dir",
                &argument,
                "part-enrich",
                "--part",
                "PART-LM7805",
                "--mpn",
                "LM9999",
                "--distributor",
                "ManualReview",
                "--manufacturer",
                "Reviewed Maker",
                "--description",
                "Reviewed regulator",
                "--category",
                "ic",
                "--footprint",
                "TO-220-3",
                "--datasheet-url",
                "https://example.com/reviewed.pdf",
                "--product-url",
                "https://example.com/product",
                "--reference-description",
                "Reviewed documentation",
                "--parameter",
                "Output Voltage=5V",
                "--parameter",
                "Current=1A",
            ],
            &DistributorSettings::default(),
        )
        .expect("reviewed fields should apply without configured distributors");
        assert_eq!(
            enriched,
            "Enriched part PART-LM7805 from ManualReview (LM9999)"
        );

        let shown = run([
            "--data-dir",
            &argument,
            "part-show",
            "--part",
            "PART-LM7805",
        ])
        .expect("part should be shown");
        assert!(shown.contains("manufacturer=Reviewed Maker"), "{shown}");
        assert!(shown.contains("description=Reviewed regulator"), "{shown}");
        assert!(shown.contains("category=ic"), "{shown}");
        assert!(shown.contains("footprint=TO-220-3"), "{shown}");
        assert!(shown.contains("Output Voltage=5V"), "{shown}");
        assert!(shown.contains("Current=1A"), "{shown}");
        assert!(
            shown.contains("url=https://example.com/reviewed.pdf"),
            "{shown}"
        );
        assert!(
            shown.contains("description=Reviewed documentation"),
            "{shown}"
        );

        let error = run_with_distributors(
            [
                "--data-dir",
                &argument,
                "part-enrich",
                "--part",
                "PART-LM7805",
                "--parameter",
                "InvalidReviewValue",
            ],
            &DistributorSettings::default(),
        )
        .expect_err("parameters must use NAME=VALUE");
        assert!(error.to_string().contains("NAME=VALUE"), "{error}");

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn cli_lookup_and_enrich_handle_no_match_without_changes() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        let server =
            FakeDistributorServer::start(|_, _| (200, FARNELL_OTHER_LOOKUP_RESPONSE.to_owned()));
        let settings = farnell_settings(&server.base_url);

        run(["init", "--data-dir", &argument]).expect("database should initialize");
        run([
            "--data-dir",
            &argument,
            "add-part",
            "--part-number",
            "PART-LM7805",
            "--company-part-number",
            "CMP-LM7805",
            "--manufacturer",
            "Old maker",
            "--manufacturer-part-number",
            "LM7805",
            "--description",
            "Old description",
        ])
        .expect("part should be created");

        let lookup_output = run_with_distributors(
            ["--data-dir", &argument, "part-lookup", "--mpn", "LM7805"],
            &settings,
        )
        .expect("lookup without exact match should still report result");
        assert!(lookup_output.contains("matched=no"), "{lookup_output}");
        assert!(
            lookup_output.contains("Farnell: no exact match for LM7805; API returned OTHER-PART"),
            "{lookup_output}"
        );
        assert!(lookup_output.contains("nothing applied"), "{lookup_output}");

        let error = run_with_distributors(
            [
                "--data-dir",
                &argument,
                "part-enrich",
                "--part",
                "PART-LM7805",
            ],
            &settings,
        )
        .expect_err("enrichment should fail without an exact match");
        assert!(error.to_string().contains("no exact match for LM7805"));
        let after = run([
            "--data-dir",
            &argument,
            "part-show",
            "--part",
            "PART-LM7805",
        ])
        .expect("part should be shown");
        assert!(after.contains("manufacturer=Old maker"), "{after}");
        assert!(after.contains("description=Old description"), "{after}");

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn cli_lookup_reports_errors_and_uses_only_configured_providers() {
        let data_dir = temporary_data_dir();
        let argument = data_dir.to_string_lossy().into_owned();
        let server = FakeDistributorServer::start(|path, _| {
            if path.starts_with("/farnell") {
                (500, r#"{"error":"down"}"#.to_owned())
            } else {
                (200, MOUSER_LOOKUP_RESPONSE.to_owned())
            }
        });

        let error = run_with_distributors(
            ["--data-dir", &argument, "part-lookup", "--mpn", "LM7805"],
            &DistributorSettings::default(),
        )
        .expect_err("lookup without configured distributors should fail");
        assert!(error.to_string().contains("no distributor is configured"));

        let error = run_with_distributors(
            ["--data-dir", &argument, "part-lookup", "--mpn", "LM7805"],
            &farnell_settings(&server.base_url),
        )
        .expect_err("provider error should fail when it is the only provider");
        let message = error.to_string();
        assert!(message.contains("distributor lookup failed"), "{message}");
        assert!(
            message.contains("Farnell product search failed (500"),
            "{message}"
        );

        let output = run_with_distributors(
            ["--data-dir", &argument, "part-lookup", "--mpn", "LM7805"],
            &mouser_settings(&server.base_url),
        )
        .expect("Mouser-only lookup should succeed");
        assert!(output.contains("matched=yes"), "{output}");
        assert!(output.contains("distributor=Mouser"), "{output}");
        assert!(output.contains("description=Mouser regulator"), "{output}");
        assert!(output.contains("footprint=TO-220"), "{output}");

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }
}
