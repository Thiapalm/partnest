use std::{
    io::{self, Stdout},
    path::PathBuf,
    time::Duration,
};

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
};

use crate::{
    AppError, Language, Result, bom, build, catalog, database_path, inventory, open_database,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Parts,
    Stock,
    Boards,
    Builds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardKind {
    ReceiveStock,
    IssueStock,
    MoveStock,
    CheckBom,
    BomReport,
    PlanBuild,
    ReserveBuild,
    ConsumeBuild,
    RegisterLoss,
    AddPart,
    CreateBoard,
    ImportBom,
    ImportBomXml,
    PurchaseList,
    PurchaseShow,
    PurchaseReceive,
    AddSubstitute,
    AddReference,
    UpdateReference,
    AddAlias,
    UpdateAlias,
    AddParameter,
    UpdateParameter,
    AddTag,
    UpdateTag,
    Export,
    Backup,
    Restore,
    CancelBuild,
    ReconcileStock,
    StockReport,
    BuildReport,
    ShowPart,
    BomContents,
    ManualPurchase,
    EditPart,
}

#[derive(Debug)]
struct Wizard {
    kind: Option<WizardKind>,
    step: usize,
    values: Vec<String>,
    input: String,
}

impl Wizard {
    fn menu() -> Self {
        Self {
            kind: None,
            step: 0,
            values: Vec::new(),
            input: String::new(),
        }
    }

    fn start(&mut self, kind: WizardKind) {
        self.kind = Some(kind);
        self.step = 0;
        self.values.clear();
        self.input.clear();
    }

    #[allow(clippy::too_many_lines)]
    fn prompt(&self, language: Language) -> &'static str {
        let pt = matches!(language, Language::PortugueseBrazil);
        match self.kind {
            Some(WizardKind::ReceiveStock) => {
                if pt {
                    ["Componente", "Quantidade", "Local", "Lote (opcional)"][self.step]
                } else {
                    ["Part", "Quantity", "Location", "Lot (optional)"][self.step]
                }
            }
            Some(WizardKind::IssueStock) => {
                if pt {
                    ["Componente", "Quantidade", "Local", "Motivo"][self.step]
                } else {
                    ["Part", "Quantity", "Location", "Reason"][self.step]
                }
            }
            Some(WizardKind::MoveStock) => {
                if pt {
                    ["Componente", "Quantidade", "Origem", "Destino"][self.step]
                } else {
                    ["Part", "Quantity", "From", "To"][self.step]
                }
            }
            Some(
                WizardKind::CheckBom
                | WizardKind::BomReport
                | WizardKind::PlanBuild
                | WizardKind::PurchaseList
                | WizardKind::BomContents,
            ) => {
                if pt {
                    ["Placa", "Revisão"][self.step]
                } else {
                    ["Board", "Revision"][self.step]
                }
            }
            Some(WizardKind::PurchaseReceive) => {
                if pt {
                    [
                        "ID da lista",
                        "Componente",
                        "Quantidade",
                        "Local",
                        "Lote (opcional)",
                        "Custo unitário (opcional)",
                    ][self.step]
                } else {
                    [
                        "List ID",
                        "Part",
                        "Quantity",
                        "Location",
                        "Lot (optional)",
                        "Unit cost (optional)",
                    ][self.step]
                }
            }
            Some(WizardKind::PurchaseShow) => {
                if pt {
                    "ID da lista"
                } else {
                    "List ID"
                }
            }
            Some(WizardKind::ShowPart) => {
                if pt {
                    "Componente"
                } else {
                    "Part"
                }
            }
            Some(WizardKind::EditPart) => [
                if pt {
                    "Componente atual"
                } else {
                    "Current part"
                },
                if pt {
                    "Código interno"
                } else {
                    "Company part number"
                },
                if pt { "Fabricante" } else { "Manufacturer" },
                "MPN",
                if pt { "Descrição" } else { "Description" },
                if pt {
                    "Categoria (opcional)"
                } else {
                    "Category (optional)"
                },
                if pt {
                    "Valor (opcional)"
                } else {
                    "Value (optional)"
                },
                if pt {
                    "Unidade (opcional)"
                } else {
                    "Unit (optional)"
                },
                if pt { "Moeda" } else { "Currency" },
            ][self.step],
            Some(WizardKind::ManualPurchase) => {
                if pt {
                    ["Componente", "Quantidade", "Motivo (opcional)"][self.step]
                } else {
                    ["Part", "Quantity", "Reason (optional)"][self.step]
                }
            }
            Some(WizardKind::AddSubstitute) => {
                if pt {
                    [
                        "ID da linha da BOM",
                        "Componente substituto",
                        "Observação (opcional)",
                    ][self.step]
                } else {
                    ["BOM line ID", "Substitute part", "Note (optional)"][self.step]
                }
            }
            Some(WizardKind::ReserveBuild) => {
                if pt {
                    ["Placa", "Revisão", "Quantidade"][self.step]
                } else {
                    ["Board", "Revision", "Quantity"][self.step]
                }
            }
            Some(WizardKind::ConsumeBuild) => {
                if pt {
                    ["ID da ordem", "Quantidade"][self.step]
                } else {
                    ["Order ID", "Quantity"][self.step]
                }
            }
            Some(WizardKind::RegisterLoss) => {
                if pt {
                    ["ID da ordem", "Componente", "Quantidade", "Motivo"][self.step]
                } else {
                    ["Order ID", "Part", "Quantity", "Reason"][self.step]
                }
            }
            Some(WizardKind::AddPart) => [
                if pt {
                    "Número da peça"
                } else {
                    "Part number"
                },
                if pt {
                    "Código interno"
                } else {
                    "Company part number"
                },
                if pt { "Fabricante" } else { "Manufacturer" },
                "MPN",
                if pt { "Descrição" } else { "Description" },
                if pt {
                    "Categoria (opcional)"
                } else {
                    "Category (optional)"
                },
            ][self.step],
            Some(WizardKind::CreateBoard) => {
                if pt {
                    ["Nome da placa", "Descrição (opcional)"][self.step]
                } else {
                    ["Board name", "Description (optional)"][self.step]
                }
            }
            Some(WizardKind::ImportBom) => {
                if pt {
                    ["Placa", "Revisão", "Arquivo CSV"][self.step]
                } else {
                    ["Board", "Revision", "CSV file"][self.step]
                }
            }
            Some(WizardKind::ImportBomXml) => {
                if pt {
                    ["Placa", "Revisão", "Arquivo XML"][self.step]
                } else {
                    ["Board", "Revision", "XML file"][self.step]
                }
            }
            Some(WizardKind::AddReference) => [
                if pt { "Componente" } else { "Part" },
                if pt { "Tipo" } else { "Kind" },
                if pt { "Título" } else { "Title" },
                "URL",
                if pt {
                    "Arquivo local (opcional)"
                } else {
                    "Local file (optional)"
                },
                if pt {
                    "Descrição (opcional)"
                } else {
                    "Description (optional)"
                },
            ][self.step],
            Some(WizardKind::UpdateReference) => [
                if pt {
                    "ID da referência"
                } else {
                    "Reference ID"
                },
                if pt { "Componente" } else { "Part" },
                if pt { "Tipo" } else { "Kind" },
                if pt { "Título" } else { "Title" },
                "URL",
                if pt { "Arquivo local" } else { "Local file" },
                if pt { "Descrição" } else { "Description" },
            ][self.step],
            Some(WizardKind::AddAlias) => {
                if pt {
                    ["Componente", "Alias", "Tipo"][self.step]
                } else {
                    ["Part", "Alias", "Kind"][self.step]
                }
            }
            Some(WizardKind::UpdateAlias) => {
                if pt {
                    ["ID do alias", "Componente", "Alias", "Tipo"][self.step]
                } else {
                    ["Alias ID", "Part", "Alias", "Kind"][self.step]
                }
            }
            Some(WizardKind::AddParameter) => [
                if pt { "Componente" } else { "Part" },
                if pt { "Nome" } else { "Name" },
                if pt { "Valor" } else { "Value" },
                if pt { "Unidade" } else { "Unit" },
                if pt {
                    "Tolerância (opcional)"
                } else {
                    "Tolerance (optional)"
                },
            ][self.step],
            Some(WizardKind::UpdateParameter) => [
                if pt {
                    "ID do parâmetro"
                } else {
                    "Parameter ID"
                },
                if pt { "Componente" } else { "Part" },
                if pt { "Nome" } else { "Name" },
                if pt { "Valor" } else { "Value" },
                if pt { "Unidade" } else { "Unit" },
                if pt { "Tolerância" } else { "Tolerance" },
            ][self.step],
            Some(WizardKind::AddTag) => {
                if pt {
                    ["Componente", "Tag"][self.step]
                } else {
                    ["Part", "Tag"][self.step]
                }
            }
            Some(WizardKind::UpdateTag) => {
                if pt {
                    ["Componente", "Tag atual", "Nova tag"][self.step]
                } else {
                    ["Part", "Old tag", "New tag"][self.step]
                }
            }
            Some(WizardKind::Export) => {
                if pt {
                    ["Arquivo JSON de saída"][self.step]
                } else {
                    ["Output JSON file"][self.step]
                }
            }
            Some(WizardKind::Backup) => {
                if pt {
                    ["Arquivo de backup de saída"][self.step]
                } else {
                    ["Output backup file"][self.step]
                }
            }
            Some(WizardKind::Restore) => {
                if pt {
                    ["Arquivo de backup de entrada"][self.step]
                } else {
                    ["Input backup file"][self.step]
                }
            }
            Some(WizardKind::CancelBuild) => {
                if pt {
                    ["ID da ordem"][self.step]
                } else {
                    ["Order ID"][self.step]
                }
            }
            Some(
                WizardKind::ReconcileStock | WizardKind::StockReport | WizardKind::BuildReport,
            )
            | None => "",
        }
    }

    fn prompts(&self) -> usize {
        match self.kind {
            Some(
                WizardKind::ReceiveStock
                | WizardKind::IssueStock
                | WizardKind::MoveStock
                | WizardKind::RegisterLoss
                | WizardKind::UpdateAlias,
            ) => 4,
            Some(
                WizardKind::CheckBom
                | WizardKind::BomReport
                | WizardKind::PlanBuild
                | WizardKind::ConsumeBuild
                | WizardKind::PurchaseList
                | WizardKind::BomContents
                | WizardKind::CreateBoard
                | WizardKind::AddTag,
            ) => 2,
            Some(
                WizardKind::PurchaseReceive
                | WizardKind::AddPart
                | WizardKind::AddReference
                | WizardKind::UpdateParameter,
            ) => 6,
            Some(WizardKind::UpdateReference) => 7,
            Some(WizardKind::EditPart) => 9,
            Some(
                WizardKind::AddSubstitute
                | WizardKind::ReserveBuild
                | WizardKind::ImportBom
                | WizardKind::ImportBomXml
                | WizardKind::AddAlias
                | WizardKind::ManualPurchase
                | WizardKind::UpdateTag,
            ) => 3,
            Some(WizardKind::AddParameter) => 5,
            Some(
                WizardKind::PurchaseShow
                | WizardKind::ShowPart
                | WizardKind::Export
                | WizardKind::Backup
                | WizardKind::Restore
                | WizardKind::CancelBuild,
            ) => 1,
            Some(
                WizardKind::ReconcileStock | WizardKind::StockReport | WizardKind::BuildReport,
            )
            | None => 0,
        }
    }
}

#[derive(Debug)]
struct App {
    data_dir: PathBuf,
    language: Language,
    screen: Screen,
    parts: String,
    stock: String,
    boards: String,
    builds: String,
    status: String,
    command_line: Option<String>,
    wizard: Option<Wizard>,
}

impl App {
    fn new(data_dir: PathBuf, language: Language) -> Self {
        Self {
            data_dir,
            language,
            screen: Screen::Parts,
            parts: if matches!(language, Language::PortugueseBrazil) {
                "Carregando..."
            } else {
                "Loading..."
            }
            .to_owned(),
            stock: if matches!(language, Language::PortugueseBrazil) {
                "Carregando..."
            } else {
                "Loading..."
            }
            .to_owned(),
            boards: if matches!(language, Language::PortugueseBrazil) {
                "Carregando..."
            } else {
                "Loading..."
            }
            .to_owned(),
            builds: if matches!(language, Language::PortugueseBrazil) {
                "Carregando..."
            } else {
                "Loading..."
            }
            .to_owned(),
            status: if matches!(language, Language::PortugueseBrazil) {
                "Pressione p para componentes, s para estoque, b para placas, r para atualizar, q para sair."
            } else {
                "Press p for parts, s for stock, b for boards, r to refresh, q to quit."
            }
            .to_owned(),
            command_line: None,
            wizard: None,
        }
    }

    fn refresh(&mut self) -> Result<()> {
        let path = database_path(&self.data_dir);
        if !path.exists() {
            return Err(AppError::Operation(format!(
                "database not found at {}",
                path.display()
            )));
        }
        let connection = open_database(&path)?;
        self.parts = catalog::list_parts(&connection)?;
        self.stock = inventory::stock(&connection, None)?;
        self.boards = bom::list_boards(&connection)?;
        let build_report = build::report(&connection)?;
        let purchase_lists = bom::list_purchase_lists(&connection)?;
        self.builds = format!(
            "{}\n\n{}\n{}",
            if matches!(self.language, Language::PortugueseBrazil) {
                "Montagens"
            } else {
                "Builds"
            },
            build_report,
            if matches!(self.language, Language::PortugueseBrazil) {
                "Listas de compras"
            } else {
                "Purchase lists"
            },
        );
        self.builds.push('\n');
        self.builds.push_str(&purchase_lists);
        if matches!(self.language, Language::PortugueseBrazil) {
            "Dados atualizados.".clone_into(&mut self.status);
        } else {
            "Data refreshed.".clone_into(&mut self.status);
        }
        Ok(())
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.kind != KeyEventKind::Press {
            return false;
        }
        if self.command_line.is_some() {
            return self.handle_command_key(key);
        }
        if self.wizard.is_some() {
            return self.handle_wizard_key(key);
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => true,
            KeyCode::Char(':') => {
                self.command_line = Some(String::new());
                false
            }
            KeyCode::Char('a') => {
                self.wizard = Some(Wizard::menu());
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Ações: 1 receber, 2 retirar, 3 transferir, 4 BOM, 5 planejar, 6 reservar, 7 consumir, 8 perda, 9 componente, 0 placa, i importar, f conteúdo BOM, d detalhe, E editar, l compras, w compra manual, n receber compra, r referência, R editar referência, y alias, A editar alias, t parâmetro, T editar parâmetro, g tag, G editar tag, e exportar, k backup, z restaurar, c cancelar montagem, h conferir saldos."
                        .clone_into(&mut self.status);
                } else {
                    "Actions: 1 receive, 2 issue, 3 move, 4 BOM, 5 plan, 6 reserve, 7 consume, 8 loss, 9 part, 0 board, i import, f BOM contents, d part details, E edit, l purchase list, w manual purchase, n receive purchase, r reference, R edit reference, y alias, A edit alias, t parameter, T edit parameter, g tag, G edit tag, e export, k backup, z restore, c cancel build."
                        .clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('p') => {
                self.screen = Screen::Parts;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Componentes selecionados.".clone_into(&mut self.status);
                } else {
                    "Parts selected.".clone_into(&mut self.status);
                }
                false
            }

            KeyCode::Char('s') => {
                self.screen = Screen::Stock;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Estoque selecionado.".clone_into(&mut self.status);
                } else {
                    "Stock selected.".clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('b') => {
                self.screen = Screen::Boards;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Placas selecionadas.".clone_into(&mut self.status);
                } else {
                    "Boards selected.".clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('m') => {
                self.screen = Screen::Builds;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Montagens selecionadas.".clone_into(&mut self.status);
                } else {
                    "Builds selected.".clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('r') => {
                if let Err(error) = self.refresh() {
                    self.status = error.to_string();
                }
                false
            }
            _ => false,
        }
    }

    fn handle_wizard_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            self.wizard = None;
            if matches!(self.language, Language::PortugueseBrazil) {
                "Ação cancelada.".clone_into(&mut self.status);
            } else {
                "Action cancelled.".clone_into(&mut self.status);
            }
            return false;
        }
        let Some(wizard) = &mut self.wizard else {
            return false;
        };
        if wizard.kind.is_none() {
            if let KeyCode::Char(choice) = key.code {
                let kind = match choice {
                    '1' => Some(WizardKind::ReceiveStock),
                    '2' => Some(WizardKind::IssueStock),
                    '3' => Some(WizardKind::MoveStock),
                    '4' => Some(WizardKind::CheckBom),
                    'o' => Some(WizardKind::BomReport),
                    '5' => Some(WizardKind::PlanBuild),
                    '6' => Some(WizardKind::ReserveBuild),
                    '7' => Some(WizardKind::ConsumeBuild),
                    '8' => Some(WizardKind::RegisterLoss),
                    '9' => Some(WizardKind::AddPart),
                    '0' => Some(WizardKind::CreateBoard),
                    'i' => Some(WizardKind::ImportBom),
                    'x' => Some(WizardKind::ImportBomXml),
                    'l' => Some(WizardKind::PurchaseList),
                    'n' => Some(WizardKind::PurchaseReceive),
                    'v' => Some(WizardKind::PurchaseShow),
                    'u' => Some(WizardKind::AddSubstitute),
                    'r' => Some(WizardKind::AddReference),
                    'y' => Some(WizardKind::AddAlias),
                    't' => Some(WizardKind::AddParameter),
                    'g' => Some(WizardKind::AddTag),
                    'e' => Some(WizardKind::Export),
                    'k' => Some(WizardKind::Backup),
                    'z' => Some(WizardKind::Restore),
                    'c' => Some(WizardKind::CancelBuild),
                    'h' => Some(WizardKind::ReconcileStock),
                    'j' => Some(WizardKind::StockReport),
                    'm' => Some(WizardKind::BuildReport),
                    'd' => Some(WizardKind::ShowPart),
                    'f' => Some(WizardKind::BomContents),
                    'w' => Some(WizardKind::ManualPurchase),
                    'E' => Some(WizardKind::EditPart),
                    'R' => Some(WizardKind::UpdateReference),
                    'A' => Some(WizardKind::UpdateAlias),
                    'T' => Some(WizardKind::UpdateParameter),
                    'G' => Some(WizardKind::UpdateTag),
                    _ => None,
                };
                if let Some(kind) = kind {
                    if matches!(
                        kind,
                        WizardKind::ReconcileStock
                            | WizardKind::StockReport
                            | WizardKind::BuildReport
                    ) {
                        self.wizard = None;
                        self.execute_tokens(wizard_tokens(kind, &[]));
                    } else {
                        wizard.start(kind);
                    }
                }
            }
            return false;
        }
        match key.code {
            KeyCode::Char(character) => wizard.input.push(character),
            KeyCode::Backspace => {
                wizard.input.pop();
            }
            KeyCode::Enter => {
                let value = std::mem::take(&mut wizard.input);
                wizard.values.push(value);
                wizard.step += 1;
                if wizard.step == wizard.prompts() {
                    let values = std::mem::take(&mut wizard.values);
                    let kind = wizard.kind.expect("wizard kind should be selected");
                    self.wizard = None;
                    self.execute_tokens(wizard_tokens(kind, &values));
                }
            }
            _ => {}
        }
        false
    }

    fn handle_command_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => self.command_line = None,
            KeyCode::Char(character) => {
                if let Some(command) = &mut self.command_line {
                    command.push(character);
                }
            }
            KeyCode::Backspace => {
                if let Some(command) = &mut self.command_line {
                    command.pop();
                }
            }
            KeyCode::Enter => {
                let command = self.command_line.take().unwrap_or_default();
                self.execute_command(&command);
            }
            _ => {}
        }
        false
    }

    fn execute_command(&mut self, command: &str) {
        let tokens = match tokenize(command) {
            Ok(tokens) => tokens,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if tokens.is_empty() {
            if matches!(self.language, Language::PortugueseBrazil) {
                "Comando vazio.".clone_into(&mut self.status);
            } else {
                "Empty command.".clone_into(&mut self.status);
            }
            return;
        }
        if tokens.iter().any(|token| token == "tui") {
            if matches!(self.language, Language::PortugueseBrazil) {
                "A TUI já está em execução.".clone_into(&mut self.status);
            } else {
                "The TUI is already running.".clone_into(&mut self.status);
            }
            return;
        }
        self.execute_tokens(tokens);
    }

    fn execute_tokens(&mut self, tokens: Vec<String>) {
        let mut arguments = vec![
            "--lang".to_owned(),
            match self.language {
                Language::English => "en".to_owned(),
                Language::PortugueseBrazil => "pt-BR".to_owned(),
            },
            "--data-dir".to_owned(),
            self.data_dir.to_string_lossy().into_owned(),
        ];
        arguments.extend(tokens);
        match crate::run(arguments) {
            Ok(output) => {
                if let Err(error) = self.refresh() {
                    self.status = error.to_string();
                } else {
                    self.status = output.replace('\n', " | ");
                }
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}

pub(crate) fn run(data_dir: PathBuf, language: Language) -> Result<String> {
    let mut terminal = setup_terminal()?;
    let result = run_loop(&mut terminal, data_dir, language);
    restore_terminal(&mut terminal)?;
    result
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode().map_err(io_error)?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(io_error)?;
    Terminal::new(CrosstermBackend::new(stdout)).map_err(io_error)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode().map_err(io_error)?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen).map_err(io_error)?;
    terminal.show_cursor().map_err(io_error)
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    data_dir: PathBuf,
    language: Language,
) -> Result<String> {
    let mut app = App::new(data_dir, language);
    app.refresh()?;

    loop {
        terminal.draw(|frame| draw(frame, &app)).map_err(io_error)?;
        if event::poll(Duration::from_millis(250)).map_err(io_error)?
            && let Event::Key(key) = event::read().map_err(io_error)?
            && app.handle_key(key)
        {
            return Ok("PartNest TUI closed.".to_owned());
        }
    }
}

#[allow(clippy::too_many_lines)]
fn draw(frame: &mut ratatui::Frame<'_>, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .split(frame.area());

    let selected = match app.screen {
        Screen::Parts => 0,
        Screen::Stock => 1,
        Screen::Boards => 2,
        Screen::Builds => 3,
    };
    let pt = matches!(app.language, Language::PortugueseBrazil);
    let tabs = Tabs::new(if pt {
        ["Componentes", "Estoque", "Placas", "Montagens"]
    } else {
        ["Parts", "Stock", "Boards", "Builds"]
    })
    .select(selected)
    .highlight_style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )
    .block(Block::default().borders(Borders::ALL).title("PartNest"));
    frame.render_widget(tabs, layout[0]);

    let (title, content) = if let Some(wizard) = &app.wizard {
        (
            if pt {
                "Ações guiadas"
            } else {
                "Guided actions"
            },
            wizard_display(wizard, app.language),
        )
    } else {
        let content = match app.screen {
            Screen::Parts => app.parts.clone(),
            Screen::Stock => app.stock.clone(),
            Screen::Boards => app.boards.clone(),
            Screen::Builds => app.builds.clone(),
        };
        let title = match app.screen {
            Screen::Parts => {
                if pt {
                    "Catálogo"
                } else {
                    "Catalog"
                }
            }
            Screen::Stock => {
                if pt {
                    "Saldos de estoque"
                } else {
                    "Stock balances"
                }
            }
            Screen::Boards => {
                if pt {
                    "Placas e revisões de BOM"
                } else {
                    "Boards and BOM revisions"
                }
            }
            Screen::Builds => {
                if pt {
                    "Montagens e compras"
                } else {
                    "Builds and purchases"
                }
            }
        };
        (title, content)
    };
    let body = Paragraph::new(content)
        .block(Block::default().borders(Borders::ALL).title(title))
        .wrap(Wrap { trim: false });
    frame.render_widget(body, layout[1]);

    let status_text = if let Some(command) = &app.command_line {
        format!(": {command}")
    } else if app.wizard.is_some() {
        if pt {
            " Enter próximo  Esc cancelar"
        } else {
            " Enter next  Esc cancel"
        }
        .to_owned()
    } else if pt {
        format!(
            " p componentes  s estoque  b placas  a ações  : avançado  r atualizar  q sair  |  {}",
            app.status
        )
    } else {
        format!(
            " p parts  s stock  b boards  a actions  : advanced  r refresh  q quit  |  {}",
            app.status
        )
    };
    let status = Paragraph::new(Line::from(vec![
        Span::styled(
            if app.command_line.is_some() {
                " Enter "
            } else {
                " p "
            },
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(status_text),
    ]));
    frame.render_widget(status, layout[2]);
}

fn wizard_display(wizard: &Wizard, language: Language) -> String {
    let pt = matches!(language, Language::PortugueseBrazil);
    if wizard.kind.is_none() {
        return if pt {
            "Ações guiadas\n\n\
                1  Receber estoque\n\
                2  Retirar estoque\n\
                3  Transferir estoque\n\
                4  Verificar BOM\n\
                o  Relatório de custo da BOM\n\
                5  Planejar montagem\n\
                6  Reservar montagem\n\
                7  Consumir montagem\n\
                8  Registrar perda\n\
                9  Adicionar componente\n\
                0  Criar placa\n\
                i  Importar BOM\n\
                x  Importar BOM XML\n\
                f  Ver conteúdo da BOM\n\
                d  Ver detalhes do componente\n\
                E  Editar componente\n\
                l  Gerar lista de compras\n\n\
                w  Criar compra manual\n\n\
                n  Receber compra\n\n\
                v  Consultar lista de compras\n\n\
                u  Adicionar substituto aprovado\n\n\
                h  Conferir saldos\n\n\
                j  Relatório de estoque\n\n\
                m  Relatório de montagem\n\n\
                r  Adicionar referência\n\
                R  Editar referência\n\
                y  Adicionar alias\n\
                A  Editar alias\n\
                t  Adicionar parâmetro\n\
                T  Editar parâmetro\n\
                g  Adicionar tag\n\n\
                G  Editar tag\n\n\
                e  Exportar JSON\n\n\
                k  Criar backup\n\
                z  Restaurar backup\n\n\
                c  Cancelar montagem\n\n\
                Escolha uma opção ou pressione Esc."
        } else {
            "Guided actions\n\n\
                1  Receive stock\n\
                2  Issue stock\n\
                3  Move stock\n\
                4  Check BOM\n\
                o  BOM cost report\n\
                5  Plan build\n\
                6  Reserve build\n\
                7  Consume build\n\
                8  Register loss\n\
                9  Add part\n\
                0  Create board\n\
                i  Import BOM\n\
                x  Import XML BOM\n\
                f  Show BOM contents\n\
                d  Show part details\n\
                E  Edit part\n\
                l  Generate purchase list\n\n\
                w  Create manual purchase\n\n\
                n  Receive purchase\n\n\
                v  Show purchase list\n\n\
                u  Add approved substitute\n\n\
                h  Reconcile balances\n\n\
                j  Stock report\n\n\
                m  Build report\n\n\
                r  Add reference\n\
                R  Edit reference\n\
                y  Add alias\n\
                A  Edit alias\n\
                t  Add parameter\n\
                T  Edit parameter\n\
                g  Add tag\n\n\
                G  Edit tag\n\n\
                e  Export JSON\n\n\
                k  Create backup\n\
                z  Restore backup\n\n\
                c  Cancel build\n\n\
                Choose an option or press Esc."
        }
        .to_owned();
    }
    format!(
        "{}: {}\n\n{} {}/{}\n{}: {}",
        if pt { "Ação" } else { "Action" },
        wizard_title(wizard.kind.expect("wizard kind"), language),
        if pt { "Campo" } else { "Field" },
        wizard.step + 1,
        wizard.prompts(),
        wizard.prompt(language),
        wizard.input
    )
}

#[allow(clippy::too_many_lines)]
fn wizard_title(kind: WizardKind, language: Language) -> &'static str {
    let pt = matches!(language, Language::PortugueseBrazil);
    match kind {
        WizardKind::ReceiveStock => {
            if pt {
                "Receber estoque"
            } else {
                "Receive stock"
            }
        }
        WizardKind::IssueStock => {
            if pt {
                "Retirar estoque"
            } else {
                "Issue stock"
            }
        }
        WizardKind::MoveStock => {
            if pt {
                "Transferir estoque"
            } else {
                "Move stock"
            }
        }
        WizardKind::CheckBom => {
            if pt {
                "Verificar BOM"
            } else {
                "Check BOM"
            }
        }
        WizardKind::BomReport => {
            if pt {
                "Relatório de custo da BOM"
            } else {
                "BOM cost report"
            }
        }
        WizardKind::PlanBuild => {
            if pt {
                "Planejar montagem"
            } else {
                "Plan build"
            }
        }
        WizardKind::ReserveBuild => {
            if pt {
                "Reservar montagem"
            } else {
                "Reserve build"
            }
        }
        WizardKind::ConsumeBuild => {
            if pt {
                "Consumir montagem"
            } else {
                "Consume build"
            }
        }
        WizardKind::RegisterLoss => {
            if pt {
                "Registrar perda"
            } else {
                "Register loss"
            }
        }
        WizardKind::AddPart => {
            if pt {
                "Adicionar componente"
            } else {
                "Add part"
            }
        }
        WizardKind::CreateBoard => {
            if pt {
                "Criar placa"
            } else {
                "Create board"
            }
        }
        WizardKind::ImportBom => {
            if pt {
                "Importar BOM"
            } else {
                "Import BOM"
            }
        }
        WizardKind::ImportBomXml => {
            if pt {
                "Importar BOM XML"
            } else {
                "Import XML BOM"
            }
        }
        WizardKind::PurchaseList => {
            if pt {
                "Gerar lista de compras"
            } else {
                "Generate purchase list"
            }
        }
        WizardKind::PurchaseShow => {
            if pt {
                "Consultar lista de compras"
            } else {
                "Show purchase list"
            }
        }
        WizardKind::ShowPart => {
            if pt {
                "Detalhes do componente"
            } else {
                "Part details"
            }
        }
        WizardKind::BomContents => {
            if pt {
                "Conteúdo da BOM"
            } else {
                "BOM contents"
            }
        }
        WizardKind::ManualPurchase => {
            if pt {
                "Compra manual"
            } else {
                "Manual purchase"
            }
        }
        WizardKind::EditPart => {
            if pt {
                "Editar componente"
            } else {
                "Edit part"
            }
        }
        WizardKind::PurchaseReceive => {
            if pt {
                "Receber compra"
            } else {
                "Receive purchase"
            }
        }
        WizardKind::AddSubstitute => {
            if pt {
                "Adicionar substituto aprovado"
            } else {
                "Add approved substitute"
            }
        }
        WizardKind::AddReference => {
            if pt {
                "Adicionar referência"
            } else {
                "Add reference"
            }
        }
        WizardKind::UpdateReference => {
            if pt {
                "Editar referência"
            } else {
                "Edit reference"
            }
        }
        WizardKind::AddAlias => {
            if pt {
                "Adicionar alias"
            } else {
                "Add alias"
            }
        }
        WizardKind::UpdateAlias => {
            if pt {
                "Editar alias"
            } else {
                "Edit alias"
            }
        }
        WizardKind::AddParameter => {
            if pt {
                "Adicionar parâmetro"
            } else {
                "Add parameter"
            }
        }
        WizardKind::UpdateParameter => {
            if pt {
                "Editar parâmetro"
            } else {
                "Edit parameter"
            }
        }
        WizardKind::AddTag => {
            if pt {
                "Adicionar tag"
            } else {
                "Add tag"
            }
        }
        WizardKind::UpdateTag => {
            if pt {
                "Editar tag"
            } else {
                "Edit tag"
            }
        }
        WizardKind::Export => {
            if pt {
                "Exportar JSON"
            } else {
                "Export JSON"
            }
        }
        WizardKind::Backup => {
            if pt {
                "Criar backup"
            } else {
                "Create backup"
            }
        }
        WizardKind::Restore => {
            if pt {
                "Restaurar backup"
            } else {
                "Restore backup"
            }
        }
        WizardKind::CancelBuild => {
            if pt {
                "Cancelar montagem"
            } else {
                "Cancel build"
            }
        }
        WizardKind::ReconcileStock => {
            if pt {
                "Conferir saldos"
            } else {
                "Reconcile balances"
            }
        }
        WizardKind::StockReport => {
            if pt {
                "Relatório de estoque"
            } else {
                "Stock report"
            }
        }
        WizardKind::BuildReport => {
            if pt {
                "Relatório de montagem"
            } else {
                "Build report"
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
fn wizard_tokens(kind: WizardKind, values: &[String]) -> Vec<String> {
    match kind {
        WizardKind::ReceiveStock => {
            let mut tokens = vec![
                "stock-in".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--quantity".to_owned(),
                values[1].clone(),
                "--location".to_owned(),
                values[2].clone(),
            ];
            if !values[3].is_empty() {
                tokens.extend(["--lot".to_owned(), values[3].clone()]);
            }
            tokens
        }
        WizardKind::IssueStock => vec![
            "stock-out".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--quantity".to_owned(),
            values[1].clone(),
            "--location".to_owned(),
            values[2].clone(),
            "--reason".to_owned(),
            values[3].clone(),
        ],
        WizardKind::BomReport => vec![
            "bom".to_owned(),
            "report".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
        WizardKind::MoveStock => vec![
            "stock-move".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--quantity".to_owned(),
            values[1].clone(),
            "--from".to_owned(),
            values[2].clone(),
            "--to".to_owned(),
            values[3].clone(),
        ],
        WizardKind::CheckBom => vec![
            "bom".to_owned(),
            "check".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
        WizardKind::PlanBuild => vec![
            "build".to_owned(),
            "plan".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
        WizardKind::ReserveBuild => vec![
            "build".to_owned(),
            "reserve".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
            "--quantity".to_owned(),
            values[2].clone(),
        ],
        WizardKind::ConsumeBuild => vec![
            "build".to_owned(),
            "consume".to_owned(),
            "--order".to_owned(),
            values[0].clone(),
            "--quantity".to_owned(),
            values[1].clone(),
        ],
        WizardKind::RegisterLoss => vec![
            "build".to_owned(),
            "loss".to_owned(),
            "--order".to_owned(),
            values[0].clone(),
            "--part".to_owned(),
            values[1].clone(),
            "--quantity".to_owned(),
            values[2].clone(),
            "--reason".to_owned(),
            values[3].clone(),
        ],
        WizardKind::AddPart => {
            let mut tokens = vec![
                "add-part".to_owned(),
                "--part-number".to_owned(),
                values[0].clone(),
                "--company-part-number".to_owned(),
                values[1].clone(),
                "--manufacturer".to_owned(),
                values[2].clone(),
                "--manufacturer-part-number".to_owned(),
                values[3].clone(),
                "--description".to_owned(),
                values[4].clone(),
            ];
            if !values[5].is_empty() {
                tokens.extend(["--category".to_owned(), values[5].clone()]);
            }
            tokens
        }
        WizardKind::CreateBoard => {
            let mut tokens = vec![
                "board".to_owned(),
                "create".to_owned(),
                "--name".to_owned(),
                values[0].clone(),
            ];
            if !values[1].is_empty() {
                tokens.extend(["--description".to_owned(), values[1].clone()]);
            }
            tokens
        }
        WizardKind::ImportBom => vec![
            "bom".to_owned(),
            "import".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
            "--file".to_owned(),
            values[2].clone(),
        ],
        WizardKind::ImportBomXml => vec![
            "bom".to_owned(),
            "import-xml".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
            "--file".to_owned(),
            values[2].clone(),
        ],
        WizardKind::PurchaseList => vec![
            "bom".to_owned(),
            "purchase-list".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
        WizardKind::PurchaseReceive => {
            let mut tokens = vec![
                "bom".to_owned(),
                "receive".to_owned(),
                "--list".to_owned(),
                values[0].clone(),
                "--part".to_owned(),
                values[1].clone(),
                "--quantity".to_owned(),
                values[2].clone(),
                "--location".to_owned(),
                values[3].clone(),
            ];
            if !values[4].is_empty() {
                tokens.extend(["--lot".to_owned(), values[4].clone()]);
            }
            if !values[5].is_empty() {
                tokens.extend(["--unit-cost".to_owned(), values[5].clone()]);
            }
            tokens
        }
        WizardKind::PurchaseShow => vec![
            "bom".to_owned(),
            "purchase-show".to_owned(),
            "--list".to_owned(),
            values[0].clone(),
        ],
        WizardKind::ShowPart => vec![
            "part-show".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
        ],
        WizardKind::BomContents => vec![
            "bom".to_owned(),
            "contents".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
        WizardKind::ManualPurchase => {
            let mut tokens = vec![
                "bom".to_owned(),
                "purchase-manual".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--quantity".to_owned(),
                values[1].clone(),
            ];
            if !values[2].is_empty() {
                tokens.extend(["--reason".to_owned(), values[2].clone()]);
            }
            tokens
        }
        WizardKind::EditPart => {
            let mut tokens = vec![
                "part-update".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--company-part-number".to_owned(),
                values[1].clone(),
                "--manufacturer".to_owned(),
                values[2].clone(),
                "--manufacturer-part-number".to_owned(),
                values[3].clone(),
                "--description".to_owned(),
                values[4].clone(),
                "--currency".to_owned(),
                values[8].clone(),
            ];
            for (option, value) in [
                ("--category", &values[5]),
                ("--value", &values[6]),
                ("--unit", &values[7]),
            ] {
                if !value.is_empty() {
                    tokens.extend([option.to_owned(), value.clone()]);
                }
            }
            tokens
        }
        WizardKind::AddSubstitute => {
            let mut tokens = vec![
                "bom".to_owned(),
                "substitute-add".to_owned(),
                "--line".to_owned(),
                values[0].clone(),
                "--part".to_owned(),
                values[1].clone(),
            ];
            if !values[2].is_empty() {
                tokens.extend(["--note".to_owned(), values[2].clone()]);
            }
            tokens
        }
        WizardKind::AddReference => {
            let mut tokens = vec![
                "reference".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--type".to_owned(),
                values[1].clone(),
                "--title".to_owned(),
                values[2].clone(),
            ];
            if !values[3].is_empty() {
                tokens.extend(["--url".to_owned(), values[3].clone()]);
            }
            if !values[4].is_empty() {
                tokens.extend(["--local-path".to_owned(), values[4].clone()]);
            }
            if !values[5].is_empty() {
                tokens.extend(["--description".to_owned(), values[5].clone()]);
            }
            tokens
        }
        WizardKind::UpdateReference => {
            let mut tokens = vec![
                "reference".to_owned(),
                "update".to_owned(),
                "--id".to_owned(),
                values[0].clone(),
                "--part".to_owned(),
                values[1].clone(),
                "--type".to_owned(),
                values[2].clone(),
                "--title".to_owned(),
                values[3].clone(),
            ];
            if !values[4].is_empty() {
                tokens.extend(["--url".to_owned(), values[4].clone()]);
            }
            if !values[5].is_empty() {
                tokens.extend(["--local-path".to_owned(), values[5].clone()]);
            }
            if !values[6].is_empty() {
                tokens.extend(["--description".to_owned(), values[6].clone()]);
            }
            tokens
        }
        WizardKind::AddAlias => vec![
            "alias".to_owned(),
            "add".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--value".to_owned(),
            values[1].clone(),
            "--kind".to_owned(),
            values[2].clone(),
        ],
        WizardKind::UpdateAlias => vec![
            "alias".to_owned(),
            "update".to_owned(),
            "--id".to_owned(),
            values[0].clone(),
            "--part".to_owned(),
            values[1].clone(),
            "--value".to_owned(),
            values[2].clone(),
            "--kind".to_owned(),
            values[3].clone(),
        ],
        WizardKind::AddParameter => {
            let mut tokens = vec![
                "parameter".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--name".to_owned(),
                values[1].clone(),
                "--value".to_owned(),
                values[2].clone(),
            ];
            if !values[3].is_empty() {
                tokens.extend(["--unit".to_owned(), values[3].clone()]);
            }
            if !values[4].is_empty() {
                tokens.extend(["--tolerance".to_owned(), values[4].clone()]);
            }
            tokens
        }
        WizardKind::UpdateParameter => {
            let mut tokens = vec![
                "parameter".to_owned(),
                "update".to_owned(),
                "--id".to_owned(),
                values[0].clone(),
                "--part".to_owned(),
                values[1].clone(),
                "--name".to_owned(),
                values[2].clone(),
                "--value".to_owned(),
                values[3].clone(),
            ];
            if !values[4].is_empty() {
                tokens.extend(["--unit".to_owned(), values[4].clone()]);
            }
            if !values[5].is_empty() {
                tokens.extend(["--tolerance".to_owned(), values[5].clone()]);
            }
            tokens
        }
        WizardKind::AddTag => vec![
            "tag".to_owned(),
            "add".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--tag".to_owned(),
            values[1].clone(),
        ],
        WizardKind::UpdateTag => vec![
            "tag".to_owned(),
            "update".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--old".to_owned(),
            values[1].clone(),
            "--tag".to_owned(),
            values[2].clone(),
        ],
        WizardKind::Export => vec![
            "export".to_owned(),
            "--format".to_owned(),
            "json".to_owned(),
            "--output".to_owned(),
            values[0].clone(),
        ],
        WizardKind::Backup => vec![
            "backup".to_owned(),
            "--output".to_owned(),
            values[0].clone(),
        ],
        WizardKind::Restore => vec![
            "restore".to_owned(),
            "--input".to_owned(),
            values[0].clone(),
        ],
        WizardKind::CancelBuild => vec![
            "build".to_owned(),
            "cancel".to_owned(),
            "--order".to_owned(),
            values[0].clone(),
        ],
        WizardKind::ReconcileStock => vec!["stock-reconcile".to_owned()],
        WizardKind::StockReport => vec!["stock-report".to_owned()],
        WizardKind::BuildReport => vec!["build".to_owned(), "report".to_owned()],
    }
}

fn tokenize(command: &str) -> std::result::Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for character in command.chars() {
        match (quote, character) {
            (None, '\'' | '"') => quote = Some(character),
            (Some(expected), character) if expected == character => quote = None,
            (None, character) if character.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            (_, character) => current.push(character),
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote in command.".to_owned());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn io_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{App, Language, Screen};

    #[test]
    fn keyboard_navigation_changes_screen_and_quits() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::English);
        assert_eq!(app.screen, Screen::Parts);

        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE,)));
        assert_eq!(app.screen, Screen::Stock);

        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE,)));
        assert_eq!(app.screen, Screen::Boards);

        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE,)));
    }

    #[test]
    fn tokenizes_quoted_command_arguments() {
        assert_eq!(
            super::tokenize("build loss --reason \"assembly damage\"").expect("command"),
            vec!["build", "loss", "--reason", "assembly damage"]
        );
        assert!(super::tokenize("build --board 'controller").is_err());
    }

    #[test]
    fn builds_tokens_for_guided_component_and_bom_actions() {
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::AddPart,
                &[
                    "PART-1".to_owned(),
                    "CMP-1".to_owned(),
                    "TI".to_owned(),
                    "LM7805".to_owned(),
                    "Regulator".to_owned(),
                    String::new(),
                ],
            ),
            vec![
                "add-part",
                "--part-number",
                "PART-1",
                "--company-part-number",
                "CMP-1",
                "--manufacturer",
                "TI",
                "--manufacturer-part-number",
                "LM7805",
                "--description",
                "Regulator",
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::PurchaseList,
                &["controller".to_owned(), "A".to_owned()],
            ),
            vec![
                "bom",
                "purchase-list",
                "--board",
                "controller",
                "--revision",
                "A",
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(super::WizardKind::Export, &["data.json".to_owned()]),
            vec!["export", "--format", "json", "--output", "data.json"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn command_palette_runs_domain_commands() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-command-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command("stock-in --part LM7805 --quantity 2 --location Drawer");
        app.execute_command("stock");
        assert!(app.status.contains("PART-1"), "{}", app.status);
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn guided_stock_receipt_avoids_command_syntax() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-guided-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::PortugueseBrazil);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(key(KeyCode::Char('a')));
        app.handle_key(key(KeyCode::Char('1')));
        for value in ["LM7805", "2", "Drawer", ""] {
            for character in value.chars() {
                app.handle_key(key(KeyCode::Char(character)));
            }
            app.handle_key(key(KeyCode::Enter));
        }
        assert!(app.status.contains("Added 2.000 units"));
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }
}
