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

#[derive(Debug)]
struct App {
    data_dir: PathBuf,
    screen: Screen,
    parts: String,
    stock: String,
    boards: String,
    status: String,
    command_line: Option<String>,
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
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => true,
            KeyCode::Char(':') => {
                self.command_line = Some(String::new());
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

    let content = match app.screen {
        Screen::Parts => &app.parts,
        Screen::Stock => &app.stock,
        Screen::Boards => &app.boards,
    };
    let title = match app.screen {
        Screen::Parts => "Catalog",
        Screen::Stock => "Stock balances",
        Screen::Boards => "Boards and BOM revisions",
    };
    let body = Paragraph::new(content.as_str())
        .block(Block::default().borders(Borders::ALL).title(title))
        .wrap(Wrap { trim: false });
    frame.render_widget(body, layout[1]);

    let status_text = if let Some(command) = &app.command_line {
        format!(": {command}")
    } else {
        format!(
            " p parts  s stock  b boards  : command  r refresh  q quit  |  {}",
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
}
