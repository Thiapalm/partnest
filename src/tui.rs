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

use crate::{AppError, Result, bom, catalog, database_path, inventory, open_database};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Parts,
    Stock,
    Boards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardKind {
    ReceiveStock,
    IssueStock,
    MoveStock,
    CheckBom,
    PlanBuild,
    ReserveBuild,
    ConsumeBuild,
    RegisterLoss,
    AddPart,
    CreateBoard,
    ImportBom,
    PurchaseList,
    AddReference,
    AddAlias,
    AddParameter,
    AddTag,
    Export,
    Backup,
    Restore,
    CancelBuild,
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

    fn prompt(&self) -> &'static str {
        match self.kind {
            Some(WizardKind::ReceiveStock) => {
                ["Componente", "Quantidade", "Local", "Lote (opcional)"][self.step]
            }
            Some(WizardKind::IssueStock) => {
                ["Componente", "Quantidade", "Local", "Motivo"][self.step]
            }
            Some(WizardKind::MoveStock) => {
                ["Componente", "Quantidade", "Origem", "Destino"][self.step]
            }
            Some(WizardKind::CheckBom | WizardKind::PlanBuild | WizardKind::PurchaseList) => {
                ["Placa", "Revisão"][self.step]
            }
            Some(WizardKind::ReserveBuild) => ["Placa", "Revisão", "Quantidade"][self.step],
            Some(WizardKind::ConsumeBuild) => ["ID da ordem", "Quantidade"][self.step],
            Some(WizardKind::RegisterLoss) => {
                ["ID da ordem", "Componente", "Quantidade", "Motivo"][self.step]
            }
            Some(WizardKind::AddPart) => [
                "Part number",
                "Company part number",
                "Fabricante",
                "MPN",
                "Descrição",
                "Categoria (opcional)",
            ][self.step],
            Some(WizardKind::CreateBoard) => ["Nome da placa", "Descrição (opcional)"][self.step],
            Some(WizardKind::ImportBom) => ["Placa", "Revisão", "Arquivo CSV"][self.step],
            Some(WizardKind::AddReference) => [
                "Componente",
                "Tipo",
                "Título",
                "URL",
                "Arquivo local (opcional)",
                "Descrição (opcional)",
            ][self.step],
            Some(WizardKind::AddAlias) => ["Componente", "Alias", "Tipo"][self.step],
            Some(WizardKind::AddParameter) => [
                "Componente",
                "Nome",
                "Valor",
                "Unidade",
                "Tolerância (opcional)",
            ][self.step],
            Some(WizardKind::AddTag) => ["Componente", "Tag"][self.step],
            Some(WizardKind::Export) => ["Arquivo JSON de saída"][self.step],
            Some(WizardKind::Backup) => ["Arquivo de backup de saída"][self.step],
            Some(WizardKind::Restore) => ["Arquivo de backup de entrada"][self.step],
            Some(WizardKind::CancelBuild) => ["ID da ordem"][self.step],
            None => "",
        }
    }

    fn prompts(&self) -> usize {
        match self.kind {
            Some(
                WizardKind::ReceiveStock
                | WizardKind::IssueStock
                | WizardKind::MoveStock
                | WizardKind::RegisterLoss,
            ) => 4,
            Some(
                WizardKind::CheckBom
                | WizardKind::PlanBuild
                | WizardKind::ConsumeBuild
                | WizardKind::PurchaseList
                | WizardKind::CreateBoard
                | WizardKind::AddTag,
            ) => 2,
            Some(WizardKind::ReserveBuild | WizardKind::ImportBom | WizardKind::AddAlias) => 3,
            Some(WizardKind::AddPart | WizardKind::AddReference) => 6,
            Some(WizardKind::AddParameter) => 5,
            Some(
                WizardKind::Export
                | WizardKind::Backup
                | WizardKind::Restore
                | WizardKind::CancelBuild,
            ) => 1,
            None => 0,
        }
    }
}

#[derive(Debug)]
struct App {
    data_dir: PathBuf,
    screen: Screen,
    parts: String,
    stock: String,
    boards: String,
    status: String,
    command_line: Option<String>,
    wizard: Option<Wizard>,
}

impl App {
    fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            screen: Screen::Parts,
            parts: "Loading...".to_owned(),
            stock: "Loading...".to_owned(),
            boards: "Loading...".to_owned(),
            status: "Press p for parts, s for stock, b for boards, r to refresh, q to quit."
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
        "Data refreshed.".clone_into(&mut self.status);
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
                "Ações: 1 receber, 2 retirar, 3 transferir, 4 BOM, 5 planejar, 6 reservar, 7 consumir, 8 perda, 9 componente, 0 placa, i importar, l compras, r referência, y alias, t parâmetro, g tag, e exportar, k backup, z restaurar, c cancelar montagem."
                    .clone_into(&mut self.status);
                false
            }
            KeyCode::Char('p') => {
                self.screen = Screen::Parts;
                "Parts selected.".clone_into(&mut self.status);
                false
            }

            KeyCode::Char('s') => {
                self.screen = Screen::Stock;
                "Stock selected.".clone_into(&mut self.status);
                false
            }
            KeyCode::Char('b') => {
                self.screen = Screen::Boards;
                "Boards selected.".clone_into(&mut self.status);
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
            "Action cancelled.".clone_into(&mut self.status);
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
                    '5' => Some(WizardKind::PlanBuild),
                    '6' => Some(WizardKind::ReserveBuild),
                    '7' => Some(WizardKind::ConsumeBuild),
                    '8' => Some(WizardKind::RegisterLoss),
                    '9' => Some(WizardKind::AddPart),
                    '0' => Some(WizardKind::CreateBoard),
                    'i' => Some(WizardKind::ImportBom),
                    'l' => Some(WizardKind::PurchaseList),
                    'r' => Some(WizardKind::AddReference),
                    'y' => Some(WizardKind::AddAlias),
                    't' => Some(WizardKind::AddParameter),
                    'g' => Some(WizardKind::AddTag),
                    'e' => Some(WizardKind::Export),
                    'k' => Some(WizardKind::Backup),
                    'z' => Some(WizardKind::Restore),
                    'c' => Some(WizardKind::CancelBuild),
                    _ => None,
                };
                if let Some(kind) = kind {
                    wizard.start(kind);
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
            "Empty command.".clone_into(&mut self.status);
            return;
        }
        if tokens.iter().any(|token| token == "tui") {
            "The TUI is already running.".clone_into(&mut self.status);
            return;
        }
        self.execute_tokens(tokens);
    }

    fn execute_tokens(&mut self, tokens: Vec<String>) {
        let mut arguments = vec![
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

pub(crate) fn run(data_dir: PathBuf) -> Result<String> {
    let mut terminal = setup_terminal()?;
    let result = run_loop(&mut terminal, data_dir);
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
) -> Result<String> {
    let mut app = App::new(data_dir);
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
    };
    let tabs = Tabs::new(["Parts", "Stock", "Boards"])
        .select(selected)
        .highlight_style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .block(Block::default().borders(Borders::ALL).title("PartNest"));
    frame.render_widget(tabs, layout[0]);

    let (title, content) = if let Some(wizard) = &app.wizard {
        ("Guided actions", wizard_display(wizard))
    } else {
        let content = match app.screen {
            Screen::Parts => app.parts.clone(),
            Screen::Stock => app.stock.clone(),
            Screen::Boards => app.boards.clone(),
        };
        let title = match app.screen {
            Screen::Parts => "Catalog",
            Screen::Stock => "Stock balances",
            Screen::Boards => "Boards and BOM revisions",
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
        " Enter next  Esc cancel".to_owned()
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

fn wizard_display(wizard: &Wizard) -> String {
    if wizard.kind.is_none() {
        return "Ações guiadas\n\n\
                1  Receber estoque\n\
                2  Retirar estoque\n\
                3  Transferir estoque\n\
                4  Verificar BOM\n\
                5  Planejar montagem\n\
                6  Reservar montagem\n\
                7  Consumir montagem\n\
                8  Registrar perda\n\
                9  Adicionar componente\n\
                0  Criar placa\n\
                i  Importar BOM\n\
                l  Gerar lista de compras\n\n\
                r  Adicionar referência\n\
                y  Adicionar alias\n\
                t  Adicionar parâmetro\n\
                g  Adicionar tag\n\n\
                e  Exportar JSON\n\n\
                k  Criar backup\n\
                z  Restaurar backup\n\n\
                c  Cancelar montagem\n\n\
                Escolha uma opção ou pressione Esc."
            .to_owned();
    }
    format!(
        "Ação: {}\n\nCampo {}/{}\n{}: {}",
        wizard_title(wizard.kind.expect("wizard kind")),
        wizard.step + 1,
        wizard.prompts(),
        wizard.prompt(),
        wizard.input
    )
}

fn wizard_title(kind: WizardKind) -> &'static str {
    match kind {
        WizardKind::ReceiveStock => "Receber estoque",
        WizardKind::IssueStock => "Retirar estoque",
        WizardKind::MoveStock => "Transferir estoque",
        WizardKind::CheckBom => "Verificar BOM",
        WizardKind::PlanBuild => "Planejar montagem",
        WizardKind::ReserveBuild => "Reservar montagem",
        WizardKind::ConsumeBuild => "Consumir montagem",
        WizardKind::RegisterLoss => "Registrar perda",
        WizardKind::AddPart => "Adicionar componente",
        WizardKind::CreateBoard => "Criar placa",
        WizardKind::ImportBom => "Importar BOM",
        WizardKind::PurchaseList => "Gerar lista de compras",
        WizardKind::AddReference => "Adicionar referência",
        WizardKind::AddAlias => "Adicionar alias",
        WizardKind::AddParameter => "Adicionar parâmetro",
        WizardKind::AddTag => "Adicionar tag",
        WizardKind::Export => "Exportar JSON",
        WizardKind::Backup => "Criar backup",
        WizardKind::Restore => "Restaurar backup",
        WizardKind::CancelBuild => "Cancelar montagem",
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
        WizardKind::PurchaseList => vec![
            "bom".to_owned(),
            "purchase-list".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
        ],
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
        WizardKind::AddTag => vec![
            "tag".to_owned(),
            "add".to_owned(),
            "--part".to_owned(),
            values[0].clone(),
            "--tag".to_owned(),
            values[1].clone(),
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

    use super::{App, Screen};

    #[test]
    fn keyboard_navigation_changes_screen_and_quits() {
        let mut app = App::new("/tmp/partnest-test".into());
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
        let mut app = App::new(data_dir.clone());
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
        let mut app = App::new(data_dir.clone());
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
