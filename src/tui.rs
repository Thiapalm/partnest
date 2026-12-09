use std::{
    io::{self, Stdout},
    path::PathBuf,
    time::Duration,
};

use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState, Tabs, Wrap},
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
enum BuildSection {
    Orders,
    Purchases,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardKind {
    ReceiveStock,
    IssueStock,
    MoveStock,
    CheckBom,
    BomReport,
    PlanBuild,
    PrepareBuild,
    ReserveBuild,
    ConsumeBuild,
    RegisterLoss,
    AddPart,
    CreateBoard,
    ImportBom,
    ImportBomXml,
    PurchaseList,
    PurchaseShow,
    UpdatePurchaseLine,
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

#[derive(Debug, Clone)]
enum EditAction {
    Part(usize),
    Alias {
        id: String,
        part: String,
        value: String,
        kind: String,
    },
    Tag {
        part: String,
        tag: String,
    },
    Parameter {
        id: String,
        part: String,
        name: String,
        value: String,
        unit: String,
        tolerance: String,
    },
    Reference {
        id: String,
        part: String,
        kind: String,
        title: String,
        url: String,
        local_path: String,
        description: String,
    },
    NewAlias {
        part: String,
    },
    NewTag {
        part: String,
    },
    NewParameter {
        part: String,
    },
    NewReference {
        part: String,
    },
}

#[derive(Debug)]
struct Wizard {
    kind: Option<WizardKind>,
    step: usize,
    edit_field: usize,
    add_field: usize,
    selected_option: usize,
    options: Vec<String>,
    values: Vec<String>,
    input: String,
    edit_actions: Vec<EditAction>,
}

impl Wizard {
    fn menu() -> Self {
        Self {
            kind: None,
            step: 0,
            edit_field: 0,
            add_field: 0,
            selected_option: 0,
            options: Vec::new(),
            values: Vec::new(),
            input: String::new(),
            edit_actions: Vec::new(),
        }
    }

    fn start(&mut self, kind: WizardKind) {
        self.kind = Some(kind);
        self.step = 0;
        self.edit_field = 0;
        self.add_field = 0;
        self.selected_option = 0;
        self.options.clear();
        self.values.clear();
        self.input.clear();
        self.edit_actions.clear();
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
                | WizardKind::PrepareBuild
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
            Some(WizardKind::UpdatePurchaseLine) => {
                if pt {
                    ["ID da lista", "ID da linha", "Quantidade necessária"][self.step]
                } else {
                    ["List ID", "Line ID", "Required quantity"][self.step]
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
                if pt { "Categoria" } else { "Category" },
                if pt { "Valor" } else { "Value" },
                if pt { "Unidade" } else { "Unit" },
                if pt { "Moeda" } else { "Currency" },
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
                | WizardKind::PrepareBuild
                | WizardKind::ImportBom
                | WizardKind::ImportBomXml
                | WizardKind::AddAlias
                | WizardKind::ManualPurchase
                | WizardKind::UpdateTag
                | WizardKind::UpdatePurchaseLine,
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
    build_orders: String,
    purchase_lists: String,
    build_section: BuildSection,
    selected_row: usize,
    sort_column: Option<usize>,
    sort_descending: bool,
    column_offset: usize,
    filter: String,
    search_line: Option<String>,
    detail: Option<String>,
    detail_scroll: u16,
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
            build_orders: String::new(),
            purchase_lists: String::new(),
            build_section: BuildSection::Orders,
            selected_row: 0,
            sort_column: None,
            sort_descending: false,
            column_offset: 0,
            filter: String::new(),
            search_line: None,
            detail: None,
            detail_scroll: 0,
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
        self.build_orders = build_report;
        self.purchase_lists = bom::list_purchase_lists(&connection)?;
        self.selected_row = self
            .selected_row
            .min(self.current_row_count().saturating_sub(1));
        if matches!(self.language, Language::PortugueseBrazil) {
            "Dados atualizados.".clone_into(&mut self.status);
        } else {
            "Data refreshed.".clone_into(&mut self.status);
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.kind != KeyEventKind::Press {
            return false;
        }
        if key.code == KeyCode::Char('q') {
            return true;
        }
        if let Some(result) = self.handle_detail_key(key) {
            return result;
        }
        if self.search_line.is_some() {
            return self.handle_search_key(key);
        }
        if self.command_line.is_some() {
            return self.handle_command_key(key);
        }
        if self.wizard.is_some() {
            return self.handle_wizard_key(key);
        }
        if self.handle_context_action_key(key) {
            return false;
        }
        match key.code {
            KeyCode::Esc => true,
            KeyCode::Up => {
                self.selected_row = self.selected_row.saturating_sub(1);
                false
            }
            KeyCode::Down => {
                let count = self.current_row_count();
                if count > 0 {
                    self.selected_row = (self.selected_row + 1).min(count - 1);
                }
                false
            }
            KeyCode::Left => {
                self.column_offset = self.column_offset.saturating_sub(1);
                false
            }
            KeyCode::Right => {
                self.column_offset = self.column_offset.saturating_add(1);
                false
            }
            KeyCode::Enter => {
                self.open_selected_item();
                false
            }
            KeyCode::Tab if matches!(self.screen, Screen::Builds) => {
                self.build_section = match self.build_section {
                    BuildSection::Orders => BuildSection::Purchases,
                    BuildSection::Purchases => BuildSection::Orders,
                };
                self.selected_row = 0;
                self.column_offset = 0;
                false
            }
            KeyCode::Char('v') if matches!(self.screen, Screen::Builds) => {
                self.show_selected_purchase_list();
                false
            }
            KeyCode::Char('E') if matches!(self.screen, Screen::Parts) => {
                self.edit_selected_part();
                false
            }
            KeyCode::Char('I') if matches!(self.screen, Screen::Stock) => {
                self.receive_selected_stock();
                false
            }
            KeyCode::Char('O') if matches!(self.screen, Screen::Stock) => {
                self.issue_selected_stock();
                false
            }
            KeyCode::Char('M') if matches!(self.screen, Screen::Stock) => {
                self.move_selected_stock();
                false
            }
            KeyCode::Char('H') if matches!(self.screen, Screen::Stock) => {
                self.show_selected_stock_history();
                false
            }
            KeyCode::Char('J') if matches!(self.screen, Screen::Stock) => {
                self.execute_tokens(vec!["stock-report".to_owned()]);
                false
            }
            KeyCode::Char('K') if matches!(self.screen, Screen::Boards) => {
                self.execute_selected_board("check");
                false
            }
            KeyCode::Char('R') if matches!(self.screen, Screen::Boards) => {
                self.execute_selected_board("report");
                false
            }
            KeyCode::Char('L') if matches!(self.screen, Screen::Boards) => {
                self.execute_selected_board("purchase-list");
                false
            }
            KeyCode::Char('n') if matches!(self.screen, Screen::Builds) => {
                self.receive_selected_purchase_list();
                false
            }
            KeyCode::Char('U')
                if matches!(self.screen, Screen::Builds)
                    && matches!(self.build_section, BuildSection::Purchases) =>
            {
                self.update_selected_purchase_line();
                false
            }
            KeyCode::Char('C')
                if matches!(self.screen, Screen::Builds)
                    && matches!(self.build_section, BuildSection::Orders) =>
            {
                self.consume_selected_build();
                false
            }
            KeyCode::Char('L')
                if matches!(self.screen, Screen::Builds)
                    && matches!(self.build_section, BuildSection::Orders) =>
            {
                self.record_selected_build_loss();
                false
            }
            KeyCode::Char('X')
                if matches!(self.screen, Screen::Builds)
                    && matches!(self.build_section, BuildSection::Orders) =>
            {
                self.cancel_selected_build();
                false
            }
            KeyCode::Char('P')
                if matches!(self.screen, Screen::Builds)
                    && matches!(self.build_section, BuildSection::Orders) =>
            {
                self.prepare_selected_build();
                false
            }
            KeyCode::Char(':') => {
                self.command_line = Some(String::new());
                false
            }
            KeyCode::Char('/') => {
                self.search_line = Some(self.filter.clone());
                false
            }
            KeyCode::Char('d') => {
                self.show_dashboard();
                false
            }
            KeyCode::Char('1') => {
                self.select_screen(Screen::Parts);
                false
            }
            KeyCode::Char('2') => {
                self.select_screen(Screen::Stock);
                false
            }
            KeyCode::Char('3') => {
                self.select_screen(Screen::Boards);
                false
            }
            KeyCode::Char('4') => {
                self.select_screen(Screen::Builds);
                false
            }
            KeyCode::Char('p') => {
                self.screen = Screen::Parts;
                self.selected_row = 0;
                self.column_offset = 0;
                self.filter.clear();
                self.detail = None;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Componentes selecionados.".clone_into(&mut self.status);
                } else {
                    "Parts selected.".clone_into(&mut self.status);
                }
                false
            }

            KeyCode::Char('s') => {
                self.screen = Screen::Stock;
                self.selected_row = 0;
                self.column_offset = 0;
                self.filter.clear();
                self.detail = None;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Estoque selecionado.".clone_into(&mut self.status);
                } else {
                    "Stock selected.".clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('b') => {
                self.screen = Screen::Boards;
                self.selected_row = 0;
                self.column_offset = 0;
                self.filter.clear();
                self.detail = None;
                if matches!(self.language, Language::PortugueseBrazil) {
                    "Placas selecionadas.".clone_into(&mut self.status);
                } else {
                    "Boards selected.".clone_into(&mut self.status);
                }
                false
            }
            KeyCode::Char('m') => {
                self.screen = Screen::Builds;
                self.selected_row = 0;
                self.column_offset = 0;
                self.filter.clear();
                self.detail = None;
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

    fn select_screen(&mut self, screen: Screen) {
        self.screen = screen;
        self.selected_row = 0;
        self.column_offset = 0;
        self.sort_column = None;
        self.sort_descending = false;
        self.filter.clear();
        self.detail = None;
        self.detail_scroll = 0;
        match (self.language, screen) {
            (Language::PortugueseBrazil, Screen::Parts) => "Componentes selecionados.",
            (Language::PortugueseBrazil, Screen::Stock) => "Estoque selecionado.",
            (Language::PortugueseBrazil, Screen::Boards) => "Placas selecionadas.",
            (Language::PortugueseBrazil, Screen::Builds) => "Montagens selecionadas.",
            (Language::English, Screen::Parts) => "Parts selected.",
            (Language::English, Screen::Stock) => "Stock selected.",
            (Language::English, Screen::Boards) => "Boards selected.",
            (Language::English, Screen::Builds) => "Builds selected.",
        }
        .clone_into(&mut self.status);
    }

    fn handle_detail_key(&mut self, key: KeyEvent) -> Option<bool> {
        self.detail.as_ref()?;
        match key.code {
            KeyCode::Esc => {
                self.detail = None;
                self.detail_scroll = 0;
            }
            KeyCode::Up => {
                self.detail_scroll = self.detail_scroll.saturating_sub(1);
            }
            KeyCode::Down => {
                self.detail_scroll = self.detail_scroll.saturating_add(1);
            }
            _ => {}
        }
        Some(false)
    }

    fn handle_context_action_key(&mut self, key: KeyEvent) -> bool {
        let KeyCode::Char(choice) = key.code else {
            return false;
        };
        match (self.screen, choice) {
            (Screen::Parts, 'A') => self.start_wizard(WizardKind::AddPart),
            (Screen::Parts, 'E') => self.edit_selected_part(),
            (Screen::Parts, 'D') => {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Exclusão de componentes ainda não implementada.".to_owned()
                } else {
                    "Part deletion is not implemented yet.".to_owned()
                };
            }
            (Screen::Parts | Screen::Boards, 'V') => self.open_selected_item(),
            (Screen::Stock, 'A') => self.receive_selected_stock(),
            (Screen::Stock, 'E') => self.move_selected_stock(),
            (Screen::Stock, 'D') => {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Exclusão de estoque ainda não implementada.".to_owned()
                } else {
                    "Stock deletion is not implemented yet.".to_owned()
                };
            }
            (Screen::Stock, 'V') => self.show_selected_stock_history(),
            (Screen::Boards, 'A') => self.start_wizard(WizardKind::CreateBoard),
            (Screen::Boards, 'E') => self.start_wizard(WizardKind::AddSubstitute),
            (Screen::Boards, 'D') => {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Exclusão de placas ainda não implementada.".to_owned()
                } else {
                    "Board deletion is not implemented yet.".to_owned()
                };
            }
            (Screen::Builds, 'A') => self.start_wizard(WizardKind::PlanBuild),
            (Screen::Builds, 'E') => {
                if matches!(self.build_section, BuildSection::Purchases) {
                    self.update_selected_purchase_line();
                } else {
                    self.consume_selected_build();
                }
            }
            (Screen::Builds, 'D') => self.cancel_selected_build(),
            (Screen::Builds, 'V') => {
                if matches!(self.build_section, BuildSection::Purchases) {
                    self.show_selected_purchase_list();
                } else {
                    self.execute_tokens(vec!["build".to_owned(), "report".to_owned()]);
                }
            }
            _ => return false,
        }
        true
    }

    fn start_wizard(&mut self, kind: WizardKind) {
        let mut wizard = Wizard::menu();
        wizard.start(kind);
        if matches!(kind, WizardKind::AddPart) {
            wizard.values = vec![String::new(); 18];
        }
        self.wizard = Some(wizard);
    }

    fn sort_selected_table(&mut self, column: usize) {
        if self.sort_column == Some(column) {
            self.sort_descending = !self.sort_descending;
        } else {
            self.sort_column = Some(column);
            self.sort_descending = false;
        }
        let descending = self.sort_descending;
        match (self.screen, self.build_section) {
            (Screen::Parts, _) => sort_raw_lines(&mut self.parts, column, descending),
            (Screen::Stock, _) => sort_raw_lines(&mut self.stock, column, descending),
            (Screen::Boards, _) => sort_raw_lines(&mut self.boards, column, descending),
            (Screen::Builds, BuildSection::Orders) => {
                sort_raw_lines(&mut self.build_orders, column, descending);
            }
            (Screen::Builds, BuildSection::Purchases) => {
                sort_raw_lines(&mut self.purchase_lists, column, descending);
            }
        }
        self.selected_row = 0;
    }

    #[allow(clippy::too_many_lines)]
    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(5),
                Constraint::Min(1),
                Constraint::Length(3),
            ])
            .split(area);
        let tabs_area = layout[0];
        if mouse.row > tabs_area.y
            && mouse.row < tabs_area.y + tabs_area.height.saturating_sub(1)
            && mouse.column > tabs_area.x
            && mouse.column < tabs_area.x + tabs_area.width.saturating_sub(1)
        {
            let labels = if matches!(self.language, Language::PortugueseBrazil) {
                ["1 Componentes", "2 Estoque", "3 Placas", "4 Montagens"]
            } else {
                ["1 Parts", "2 Stock", "3 Boards", "4 Builds"]
            };
            let inner_x = tabs_area.x + 1;
            let mut cursor = inner_x;
            for (index, label) in labels.iter().enumerate() {
                cursor = cursor.saturating_add(1);
                let label_width = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
                let label_start = cursor;
                let label_end = label_start.saturating_add(label_width);
                let hit_end = label_end.saturating_add(2);
                if mouse.column >= label_start && mouse.column < hit_end {
                    let screen = match index {
                        0 => Screen::Parts,
                        1 => Screen::Stock,
                        2 => Screen::Boards,
                        _ => Screen::Builds,
                    };
                    self.wizard = None;
                    self.detail = None;
                    self.search_line = None;
                    self.command_line = None;
                    self.select_screen(screen);
                    return;
                }
                cursor = label_end.saturating_add(2);
            }
        }
        if self.wizard.is_some()
            || self.detail.is_some()
            || self.search_line.is_some()
            || self.command_line.is_some()
        {
            return;
        }
        let content_area = layout[2];
        if mouse.row >= content_area.y
            && mouse.row < content_area.y + content_area.height
            && mouse.column >= content_area.x
            && mouse.column < content_area.x + content_area.width
        {
            let (table_area, header_count) = match self.screen {
                Screen::Builds => {
                    let sections = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Min(6), Constraint::Min(6)])
                        .split(content_area);
                    if mouse.row < sections[1].y {
                        (sections[0], 9)
                    } else {
                        (sections[1], 8)
                    }
                }
                Screen::Parts => (content_area, 9),
                Screen::Stock => (content_area, 7),
                Screen::Boards => (content_area, 4),
            };
            let inner_x = table_area.x.saturating_add(1);
            let inner_width = table_area.width.saturating_sub(2).max(1);
            let column_width = inner_width / u16::try_from(header_count).unwrap_or(1).max(1);
            let relative = mouse.column.saturating_sub(inner_x);
            let clicked_column = usize::from(relative / column_width.max(1)).min(header_count - 1);
            if mouse.row == table_area.y.saturating_add(1) {
                self.sort_selected_table(clicked_column);
                return;
            }
            if mouse.row >= table_area.y.saturating_add(2)
                && mouse.row
                    < table_area
                        .y
                        .saturating_add(table_area.height.saturating_sub(1))
            {
                let row = usize::from(mouse.row.saturating_sub(table_area.y.saturating_add(2)));
                if row < self.current_row_count() {
                    self.selected_row = row;
                }
                return;
            }
        }
        let action_area = layout[1];
        if mouse.column <= action_area.x
            || mouse.column >= action_area.x + action_area.width.saturating_sub(1)
            || mouse.row <= action_area.y
            || mouse.row >= action_area.y + action_area.height.saturating_sub(1)
        {
            return;
        }
        let line_index = usize::from(mouse.row - action_area.y - 1);
        let lines = action_menu_lines(self.language, self.screen);
        let Some(line) = lines.get(line_index) else {
            return;
        };
        let mut column = action_area.x + 1;
        let mut segment_start: Option<u16> = None;
        let mut segment_key: Option<char> = None;
        for span in &line.spans {
            let width = u16::try_from(span.content.chars().count()).unwrap_or(u16::MAX);
            if span.content == " | " {
                if let (Some(start), Some(key)) = (segment_start, segment_key)
                    && mouse.column >= start
                    && mouse.column < column
                {
                    self.handle_context_action_key(KeyEvent::new(
                        KeyCode::Char(key),
                        crossterm::event::KeyModifiers::NONE,
                    ));
                    return;
                }
                segment_start = None;
                segment_key = None;
            } else {
                if segment_start.is_none() {
                    segment_start = Some(column);
                }
                if segment_key.is_none()
                    && span.style.add_modifier.contains(Modifier::UNDERLINED)
                    && let Some(key) = span.content.chars().next()
                {
                    segment_key = Some(key);
                }
            }
            column = column.saturating_add(width);
        }
        if let (Some(start), Some(key)) = (segment_start, segment_key)
            && mouse.column >= start
            && mouse.column < column
        {
            self.handle_context_action_key(KeyEvent::new(
                KeyCode::Char(key),
                crossterm::event::KeyModifiers::NONE,
            ));
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => {
                self.search_line = None;
            }
            KeyCode::Backspace => {
                if let Some(search) = &mut self.search_line {
                    search.pop();
                }
            }
            KeyCode::Char(character) => {
                if let Some(search) = &mut self.search_line {
                    search.push(character);
                }
            }
            KeyCode::Enter => {
                self.filter = self.search_line.take().unwrap_or_default();
                self.selected_row = 0;
            }
            _ => {}
        }
        false
    }

    fn current_row_count(&self) -> usize {
        match self.screen {
            Screen::Parts => visible_row_count(&self.parts, &self.filter, false),
            Screen::Stock => visible_row_count(&self.stock, &self.filter, true),
            Screen::Boards => visible_row_count(&self.boards, &self.filter, false),
            Screen::Builds => match self.build_section {
                BuildSection::Orders => visible_row_count(&self.build_orders, &self.filter, false),
                BuildSection::Purchases => {
                    if self.purchase_lists == "No purchase lists found" {
                        0
                    } else {
                        visible_row_count(&self.purchase_lists, &self.filter, false)
                    }
                }
            },
        }
    }

    fn open_selected_item(&mut self) {
        match self.screen {
            Screen::Parts => {
                if let Some(identifier) =
                    selected_first_column(&self.parts, self.selected_row, &self.filter)
                {
                    self.execute_tokens(vec![
                        "part-show".to_owned(),
                        "--part".to_owned(),
                        identifier,
                    ]);
                }
            }

            Screen::Boards => {
                if let Some((board, revision)) =
                    selected_board(&self.boards, self.selected_row, &self.filter)
                {
                    self.execute_tokens(vec![
                        "bom".to_owned(),
                        "contents".to_owned(),
                        "--board".to_owned(),
                        board,
                        "--revision".to_owned(),
                        revision,
                    ]);
                }
            }
            Screen::Builds => match self.build_section {
                BuildSection::Orders => {}
                BuildSection::Purchases => self.show_selected_purchase_list(),
            },
            Screen::Stock => {}
        }
    }

    fn edit_selected_part(&mut self) {
        if let Some(identifier) =
            selected_first_column(&self.parts, self.selected_row, &self.filter)
        {
            match self.selected_part_edit_data(&identifier) {
                Ok(Some((values, edit_actions))) => {
                    let mut wizard = Wizard::menu();
                    wizard.start(WizardKind::EditPart);
                    wizard.values = values;
                    wizard.edit_actions = edit_actions;
                    self.wizard = Some(wizard);
                }
                Ok(None) => {
                    self.status = format!("part not found: {identifier}");
                }
                Err(error) => {
                    self.status = error.to_string();
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn selected_part_edit_data(
        &self,
        identifier: &str,
    ) -> Result<Option<(Vec<String>, Vec<EditAction>)>> {
        let connection = open_database(&database_path(&self.data_dir))?;
        let values = match connection.query_row(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description,
                    COALESCE(p.category, ''), COALESCE(p.value, ''),
                    COALESCE(p.unit, ''), COALESCE(p.currency, 'BRL')
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.part_number = ?1
                OR p.company_part_number = ?1
                OR p.manufacturer_part_number = ?1",
            [identifier],
            |row| {
                Ok(vec![
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                ])
            },
        ) {
            Ok(values) => values,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(error) => return Err(AppError::Operation(error.to_string())),
        };
        let part = values[0].clone();
        let part_id: i64 = connection
            .query_row(
                "SELECT id FROM parts WHERE part_number = ?1",
                [&part],
                |row| row.get(0),
            )
            .map_err(|error| AppError::Operation(error.to_string()))?;
        let mut edit_actions = (0..8).map(EditAction::Part).collect::<Vec<_>>();
        {
            let mut statement = connection
                .prepare(
                    "SELECT id, value, kind FROM part_aliases WHERE part_id = ?1 ORDER BY value",
                )
                .map_err(|error| AppError::Operation(error.to_string()))?;
            let aliases = statement
                .query_map([part_id], |row| {
                    Ok(EditAction::Alias {
                        id: row.get::<_, i64>(0)?.to_string(),
                        part: part.clone(),
                        value: row.get(1)?,
                        kind: row.get(2)?,
                    })
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(aliases);
        }
        {
            let mut statement = connection
                .prepare("SELECT tag FROM part_tags WHERE part_id = ?1 ORDER BY tag")
                .map_err(|error| AppError::Operation(error.to_string()))?;
            let tags = statement
                .query_map([part_id], |row| {
                    Ok(EditAction::Tag {
                        part: part.clone(),
                        tag: row.get(0)?,
                    })
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(tags);
        }
        {
            let mut statement = connection
                .prepare(
                    "SELECT id, name, value, COALESCE(unit, ''), COALESCE(tolerance, '')
                     FROM part_parameters WHERE part_id = ?1 ORDER BY name",
                )
                .map_err(|error| AppError::Operation(error.to_string()))?;
            let parameters = statement
                .query_map([part_id], |row| {
                    Ok(EditAction::Parameter {
                        id: row.get::<_, i64>(0)?.to_string(),
                        part: part.clone(),
                        name: row.get(1)?,
                        value: row.get(2)?,
                        unit: row.get(3)?,
                        tolerance: row.get(4)?,
                    })
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(parameters);
        }
        {
            let mut statement = connection
                .prepare(
                    "SELECT cr.id, cr.reference_type, cr.title, COALESCE(cr.url, ''),
                            COALESCE(cr.local_path, ''), COALESCE(cr.description, '')
                     FROM catalog_references cr
                     JOIN part_references pr ON pr.reference_id = cr.id
                     WHERE pr.part_id = ?1 ORDER BY cr.title",
                )
                .map_err(|error| AppError::Operation(error.to_string()))?;
            let references = statement
                .query_map([part_id], |row| {
                    Ok(EditAction::Reference {
                        id: row.get::<_, i64>(0)?.to_string(),
                        part: part.clone(),
                        kind: row.get(1)?,
                        title: row.get(2)?,
                        url: row.get(3)?,
                        local_path: row.get(4)?,
                        description: row.get(5)?,
                    })
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(references);
        }
        edit_actions.extend([
            EditAction::NewAlias { part: part.clone() },
            EditAction::NewTag { part: part.clone() },
            EditAction::NewParameter { part: part.clone() },
            EditAction::NewReference { part },
        ]);
        Ok(Some((values, edit_actions)))
    }

    fn selected_stock(&self) -> Option<(String, String)> {
        let mut columns = selected_line(&self.stock, self.selected_row, &self.filter)?.split('\t');
        Some((columns.next()?.to_owned(), columns.next()?.to_owned()))
    }

    fn receive_selected_stock(&mut self) {
        if let Some((part, _)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::ReceiveStock);
            wizard.values.push(part);
            wizard.step = 1;
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::ReceiveStock);
        }
    }

    fn issue_selected_stock(&mut self) {
        if let Some((part, _)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::IssueStock);
            wizard.values.push(part);
            wizard.step = 1;
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::IssueStock);
        }
    }

    fn move_selected_stock(&mut self) {
        if let Some((part, _)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::MoveStock);
            wizard.values.push(part);
            wizard.step = 1;
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::MoveStock);
        }
    }

    fn show_selected_stock_history(&mut self) {
        if let Some((part, _)) = self.selected_stock() {
            self.execute_tokens(vec!["stock-history".to_owned(), "--part".to_owned(), part]);
        }
    }

    fn show_dashboard(&mut self) {
        let pt = matches!(self.language, Language::PortugueseBrazil);
        let detail = if pt {
            format!(
                "Resumo do PartNest\n\ncomponentes={}\nlinhas de estoque={}\nplacas/revisões={}\nordens de montagem={}\nlistas de compras={}\n\nAtalhos:\n↑↓ selecionar  / filtrar  Enter abrir  a ações",
                visible_row_count(&self.parts, "", false),
                visible_row_count(&self.stock, "", true),
                visible_row_count(&self.boards, "", false),
                visible_row_count(&self.build_orders, "", false),
                visible_row_count(&self.purchase_lists, "", false),
            )
        } else {
            format!(
                "PartNest overview\n\nparts={}\nstock rows={}\nboards/revisions={}\nbuild orders={}\npurchase lists={}\n\nShortcuts:\n↑↓ select  / filter  Enter open  a actions",
                visible_row_count(&self.parts, "", false),
                visible_row_count(&self.stock, "", true),
                visible_row_count(&self.boards, "", false),
                visible_row_count(&self.build_orders, "", false),
                visible_row_count(&self.purchase_lists, "", false),
            )
        };
        self.detail = Some(detail);
        self.detail_scroll = 0;
    }

    fn execute_selected_board(&mut self, action: &str) {
        if let Some((board, revision)) =
            selected_board(&self.boards, self.selected_row, &self.filter)
        {
            self.execute_tokens(vec![
                "bom".to_owned(),
                action.to_owned(),
                "--board".to_owned(),
                board,
                "--revision".to_owned(),
                revision,
            ]);
        }
    }

    fn show_selected_purchase_list(&mut self) {
        if let Some(list_id) =
            selected_purchase_list_id(&self.purchase_lists, self.selected_row, &self.filter)
        {
            self.execute_tokens(vec![
                "bom".to_owned(),
                "purchase-show".to_owned(),
                "--list".to_owned(),
                list_id,
            ]);
        }
    }

    fn receive_selected_purchase_list(&mut self) {
        if let Some(list_id) =
            selected_purchase_list_id(&self.purchase_lists, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::PurchaseReceive);
            wizard.values.push(list_id);
            wizard.step = 1;
            self.wizard = Some(wizard);
        }
    }

    fn update_selected_purchase_line(&mut self) {
        if let Some(list_id) =
            selected_purchase_list_id(&self.purchase_lists, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::UpdatePurchaseLine);
            wizard.values.push(list_id);
            wizard.step = 1;
            self.wizard = Some(wizard);
        }
    }

    fn consume_selected_build(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::ConsumeBuild);
            wizard.values.push(order_id);
            wizard.step = 1;
            self.wizard = Some(wizard);
        }
    }

    fn record_selected_build_loss(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::RegisterLoss);
            wizard.values.push(order_id);
            wizard.step = 1;
            self.wizard = Some(wizard);
        }
    }

    fn cancel_selected_build(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            self.execute_tokens(vec![
                "build".to_owned(),
                "cancel".to_owned(),
                "--order".to_owned(),
                order_id,
            ]);
        }
    }

    fn prepare_selected_build(&mut self) {
        if let Some((board, revision)) =
            selected_build_board_revision(&self.build_orders, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::PrepareBuild);
            wizard.values.extend([board, revision]);
            wizard.step = 2;
            self.wizard = Some(wizard);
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
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::EditPart)))
        {
            return self.handle_edit_part_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::AddPart)))
        {
            return self.handle_add_part_key(key);
        }
        if self.wizard.as_ref().is_some_and(|wizard| {
            matches!(wizard.kind, Some(WizardKind::UpdateTag)) && wizard.step == 0
        }) {
            return self.handle_update_tag_selection(key);
        }
        let Some(wizard) = &mut self.wizard else {
            return false;
        };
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

    fn handle_add_part_key(&mut self, key: KeyEvent) -> bool {
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.add_field = wizard.add_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.add_field = (wizard.add_field + 1).min(17);
                    }
                    KeyCode::Enter => {
                        wizard.step = 1;
                        wizard.input = wizard.values[wizard.add_field].clone();
                    }
                    _ => {}
                }
            } else {
                match key.code {
                    KeyCode::Char(character) => wizard.input.push(character),
                    KeyCode::Backspace => {
                        wizard.input.pop();
                    }
                    KeyCode::Enter => {
                        wizard.values[wizard.add_field] = std::mem::take(&mut wizard.input);
                        if wizard.add_field == 17 {
                            let values = std::mem::take(&mut wizard.values);
                            self.wizard = None;
                            self.execute_add_part(&values);
                        } else {
                            wizard.add_field += 1;
                            wizard.step = 0;
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }

    fn execute_add_part(&mut self, values: &[String]) {
        self.execute_tokens(wizard_tokens(WizardKind::AddPart, values));
        if !values[6].is_empty() && !values[7].is_empty() {
            self.execute_tokens(vec![
                "alias".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--value".to_owned(),
                values[6].clone(),
                "--kind".to_owned(),
                values[7].clone(),
            ]);
        }
        if !values[8].is_empty() {
            self.execute_tokens(vec![
                "tag".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--tag".to_owned(),
                values[8].clone(),
            ]);
        }
        if !values[9].is_empty() && !values[10].is_empty() {
            self.execute_tokens(vec![
                "parameter".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--name".to_owned(),
                values[9].clone(),
                "--value".to_owned(),
                values[10].clone(),
                "--unit".to_owned(),
                values[11].clone(),
                "--tolerance".to_owned(),
                values[12].clone(),
            ]);
        }
        if !values[13].is_empty()
            && !values[14].is_empty()
            && (!values[15].is_empty() || !values[16].is_empty())
        {
            let mut tokens = vec![
                "reference".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--type".to_owned(),
                values[13].clone(),
                "--title".to_owned(),
                values[14].clone(),
            ];
            if !values[15].is_empty() {
                tokens.extend(["--url".to_owned(), values[15].clone()]);
            }
            if !values[16].is_empty() {
                tokens.extend(["--local-path".to_owned(), values[16].clone()]);
            }
            if !values[17].is_empty() {
                tokens.extend(["--description".to_owned(), values[17].clone()]);
            }
            self.execute_tokens(tokens);
        }
    }

    fn handle_update_tag_selection(&mut self, key: KeyEvent) -> bool {
        let Some(wizard) = &mut self.wizard else {
            return false;
        };
        match key.code {
            KeyCode::Up => {
                wizard.selected_option = wizard.selected_option.saturating_sub(1);
            }
            KeyCode::Down => {
                wizard.selected_option =
                    (wizard.selected_option + 1).min(wizard.options.len().saturating_sub(1));
            }
            KeyCode::Enter => {
                let old_tag = wizard.options[wizard.selected_option].clone();
                wizard.values.push(old_tag);
                wizard.step = 2;
                wizard.input.clear();
            }
            _ => {}
        }
        false
    }

    #[allow(clippy::too_many_lines)]
    fn handle_edit_part_key(&mut self, key: KeyEvent) -> bool {
        let mut tokens = None;
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1)
                            .min(wizard.edit_actions.len().saturating_sub(1));
                    }
                    KeyCode::Enter => match wizard.edit_actions.get(wizard.edit_field).cloned() {
                        Some(EditAction::Part(_)) => {
                            wizard.step = 1;
                            wizard.input.clear();
                        }
                        Some(EditAction::Alias {
                            id,
                            part,
                            value,
                            kind,
                        }) => {
                            wizard.kind = Some(WizardKind::UpdateAlias);
                            wizard.values = vec![id, part, value, kind];
                            wizard.step = 2;
                        }
                        Some(EditAction::Tag { part, tag }) => {
                            wizard.kind = Some(WizardKind::UpdateTag);
                            wizard.values = vec![part, tag];
                            wizard.step = 2;
                        }
                        Some(EditAction::Parameter {
                            id,
                            part,
                            name,
                            value,
                            unit,
                            tolerance,
                        }) => {
                            wizard.kind = Some(WizardKind::UpdateParameter);
                            wizard.values = vec![id, part, name, value, unit, tolerance];
                            wizard.step = 2;
                        }
                        Some(EditAction::Reference {
                            id,
                            part,
                            kind,
                            title,
                            url,
                            local_path,
                            description,
                        }) => {
                            wizard.kind = Some(WizardKind::UpdateReference);
                            wizard.values =
                                vec![id, part, kind, title, url, local_path, description];
                            wizard.step = 2;
                        }
                        Some(EditAction::NewAlias { part }) => {
                            wizard.kind = Some(WizardKind::AddAlias);
                            wizard.values = vec![part];
                            wizard.step = 1;
                        }
                        Some(EditAction::NewTag { part }) => {
                            wizard.kind = Some(WizardKind::AddTag);
                            wizard.values = vec![part];
                            wizard.step = 1;
                        }
                        Some(EditAction::NewParameter { part }) => {
                            wizard.kind = Some(WizardKind::AddParameter);
                            wizard.values = vec![part];
                            wizard.step = 1;
                        }
                        Some(EditAction::NewReference { part }) => {
                            wizard.kind = Some(WizardKind::AddReference);
                            wizard.values = vec![part];
                            wizard.step = 1;
                        }
                        None => {}
                    },
                    _ => {}
                }
            } else {
                match key.code {
                    KeyCode::Char(character) => wizard.input.push(character),
                    KeyCode::Backspace => {
                        wizard.input.pop();
                    }
                    KeyCode::Enter => {
                        let value = std::mem::take(&mut wizard.input);
                        if let Some(EditAction::Part(value_index)) =
                            wizard.edit_actions.get(wizard.edit_field)
                        {
                            wizard.values[value_index + 1] = value;
                            tokens = Some(wizard_tokens(WizardKind::EditPart, &wizard.values));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(tokens) = tokens {
            self.wizard = None;
            self.execute_tokens(tokens);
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
                    self.detail = output.contains('\n').then_some(output.clone());
                    self.detail_scroll = 0;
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
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture).map_err(io_error)?;
    Terminal::new(CrosstermBackend::new(stdout)).map_err(io_error)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode().map_err(io_error)?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    )
    .map_err(io_error)?;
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
        if event::poll(Duration::from_millis(250)).map_err(io_error)? {
            match event::read().map_err(io_error)? {
                Event::Key(key) if app.handle_key(key) => {
                    return Ok("PartNest TUI closed.".to_owned());
                }
                Event::Mouse(mouse) => {
                    let size = terminal.size().map_err(io_error)?;
                    let area = Rect::new(0, 0, size.width, size.height);
                    app.handle_mouse(mouse, area);
                }
                _ => {}
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
fn draw(frame: &mut ratatui::Frame<'_>, app: &App) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(5),
            Constraint::Min(1),
            Constraint::Length(3),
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
        ["1 Componentes", "2 Estoque", "3 Placas", "4 Montagens"]
    } else {
        ["1 Parts", "2 Stock", "3 Boards", "4 Builds"]
    })
    .select(selected)
    .highlight_style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )
    .block(Block::default().borders(Borders::ALL).title("PartNest"));
    frame.render_widget(tabs, layout[0]);

    let mut action_lines = action_menu_lines(app.language, app.screen);
    if let Some(search) = &app.search_line {
        action_lines.push(Line::from(vec![
            Span::raw("/"),
            Span::styled(
                search.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  Enter aplicar  Esc cancelar"),
        ]));
    } else if let Some(command) = &app.command_line {
        action_lines.push(Line::from(format!(": {command}")));
    } else if app.wizard.is_some() {
        action_lines.push(Line::from(if pt {
            "Enter próximo  Esc cancelar"
        } else {
            "Enter next  Esc cancel"
        }));
    }
    frame.render_widget(
        Paragraph::new(Text::from(action_lines))
            .block(Block::default().borders(Borders::ALL).title(if pt {
                "Comandos"
            } else {
                "Commands"
            }))
            .wrap(Wrap { trim: false }),
        layout[1],
    );

    if let Some(detail) = &app.detail {
        let body = Paragraph::new(detail_text(detail))
            .block(Block::default().borders(Borders::ALL).title(if pt {
                "Detalhes"
            } else {
                "Details"
            }))
            .scroll((app.detail_scroll, 0))
            .wrap(Wrap { trim: false });
        frame.render_widget(body, layout[2]);
    } else if let Some(wizard) = &app.wizard {
        let body = Paragraph::new(wizard_display(wizard, app.language, app.screen))
            .block(Block::default().borders(Borders::ALL).title(if pt {
                "Ações guiadas"
            } else {
                "Guided actions"
            }))
            .wrap(Wrap { trim: false });
        frame.render_widget(body, layout[2]);
    } else {
        match app.screen {
            Screen::Parts => render_table(
                frame,
                layout[2],
                if pt { "Catálogo" } else { "Catalog" },
                &app.parts,
                &[
                    if pt { "Componente" } else { "Part" },
                    if pt {
                        "Código interno"
                    } else {
                        "Company part"
                    },
                    if pt { "Fabricante" } else { "Manufacturer" },
                    "MPN",
                    if pt { "Descrição" } else { "Description" },
                    if pt { "Categoria" } else { "Category" },
                    if pt { "Valor" } else { "Value" },
                    if pt { "Unidade" } else { "Unit" },
                    if pt { "Moeda" } else { "Currency" },
                ],
                &app.filter,
                app.column_offset,
                app.selected_row,
                false,
            ),
            Screen::Stock => render_table(
                frame,
                layout[2],
                if pt {
                    "Saldos de estoque"
                } else {
                    "Stock balances"
                },
                &app.stock,
                &[
                    if pt { "Componente" } else { "Part" },
                    if pt { "Local" } else { "Location" },
                    if pt { "Em estoque" } else { "On hand" },
                    if pt { "Reservado" } else { "Reserved" },
                    if pt { "Disponível" } else { "Available" },
                    if pt {
                        "Código interno"
                    } else {
                        "Company part"
                    },
                    "MPN",
                ],
                &app.filter,
                app.column_offset,
                app.selected_row,
                true,
            ),
            Screen::Boards => render_table(
                frame,
                layout[2],
                if pt {
                    "Placas e revisões de BOM"
                } else {
                    "Boards and BOM revisions"
                },
                &app.boards,
                &[
                    if pt { "Placa" } else { "Board" },
                    if pt { "Revisão" } else { "Revision" },
                    if pt { "Descrição" } else { "Description" },
                    if pt { "Arquivo fonte" } else { "Source file" },
                ],
                &app.filter,
                app.column_offset,
                app.selected_row,
                false,
            ),
            Screen::Builds => {
                let sections = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Min(6), Constraint::Min(6)])
                    .split(layout[2]);
                render_table(
                    frame,
                    sections[0],
                    if pt { "Montagens" } else { "Builds" },
                    &app.build_orders,
                    &[
                        "ID",
                        if pt { "Placa" } else { "Board" },
                        if pt { "Revisão" } else { "Revision" },
                        "Status",
                        if pt { "Planejado" } else { "Planned" },
                        if pt { "Consumido" } else { "Consumed" },
                        if pt { "Instalado" } else { "Installed" },
                        if pt { "Perdido" } else { "Lost" },
                        if pt { "Custo" } else { "Cost" },
                    ],
                    &app.filter,
                    app.column_offset,
                    if matches!(app.build_section, BuildSection::Orders) {
                        app.selected_row
                    } else {
                        usize::MAX
                    },
                    false,
                );
                render_table(
                    frame,
                    sections[1],
                    if pt {
                        "Listas de compras"
                    } else {
                        "Purchase lists"
                    },
                    &app.purchase_lists,
                    &[
                        "ID",
                        if pt { "Placa" } else { "Board" },
                        if pt { "Revisão" } else { "Revision" },
                        "Status",
                        if pt { "Montagem" } else { "Build" },
                        if pt { "Linhas" } else { "Lines" },
                        if pt { "Faltante" } else { "Missing" },
                        if pt { "Recebido" } else { "Received" },
                    ],
                    &app.filter,
                    app.column_offset,
                    if matches!(app.build_section, BuildSection::Purchases) {
                        app.selected_row
                    } else {
                        usize::MAX
                    },
                    false,
                );
            }
        }
    }

    let message = if pt {
        format!("Mensagem: {}", app.status)
    } else {
        format!("Message: {}", app.status)
    };
    frame.render_widget(
        Paragraph::new(message)
            .block(Block::default().borders(Borders::ALL).title(if pt {
                "Mensagens"
            } else {
                "Messages"
            }))
            .wrap(Wrap { trim: false }),
        layout[3],
    );
}

#[allow(clippy::too_many_arguments)]
fn detail_text(detail: &str) -> Text<'static> {
    let width = detail
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, _)| key.len())
        .max()
        .unwrap_or(0);
    let mut in_tags = false;
    let lines = detail
        .lines()
        .map(|line| {
            if line.is_empty() {
                in_tags = false;
                return Line::raw("");
            }
            if matches!(line, "aliases" | "tags" | "parameters" | "references") {
                in_tags = line == "tags";
                return Line::from(Span::styled(
                    line.to_owned(),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            if in_tags {
                return Line::from(Span::styled(
                    line.to_owned(),
                    Style::default().fg(Color::Rgb(255, 165, 0)),
                ));
            }
            if let Some((key, value)) = line.split_once('=') {
                return Line::from(vec![
                    Span::styled(format!("{key:width$} = "), Style::default().fg(Color::Gray)),
                    Span::raw(value.to_owned()),
                ]);
            }
            Line::raw(line.to_owned())
        })
        .collect::<Vec<_>>();
    Text::from(lines)
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    title: &str,
    raw: &str,
    headers: &[&str],
    filter: &str,
    _column_offset: usize,
    selected_row: usize,
    skip_header: bool,
) {
    let column_offset = 0;
    let visible_headers = headers
        .iter()
        .skip(column_offset)
        .copied()
        .collect::<Vec<_>>();
    let rows = raw
        .lines()
        .enumerate()
        .filter(|(index, line)| !(skip_header && *index == 0 && line.starts_with("part\t")))
        .filter(|(_, line)| {
            filter.is_empty() || line.to_lowercase().contains(&filter.to_lowercase())
        })
        .map(|(_, line)| {
            let cells = line
                .split('\t')
                .skip(column_offset)
                .take(visible_headers.len())
                .map(|value| Cell::from(display_cell(value)))
                .collect::<Vec<_>>();
            Row::new(cells)
        })
        .collect::<Vec<_>>();
    let widths = visible_headers
        .iter()
        .map(|_| {
            Constraint::Ratio(
                1,
                u32::try_from(visible_headers.len().max(1)).unwrap_or(u32::MAX),
            )
        })
        .collect::<Vec<_>>();
    let styled_rows = rows.into_iter().enumerate().map(|(index, row)| {
        if index == selected_row {
            row.style(
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            row
        }
    });
    let table = Table::new(styled_rows, widths)
        .header(
            Row::new(visible_headers.iter().map(|header| Cell::from(*header)))
                .style(Style::default().add_modifier(Modifier::BOLD)),
        )
        .column_spacing(1)
        .block(Block::default().borders(Borders::ALL).title(title));
    let mut state = TableState::default();
    if selected_row != usize::MAX && !visible_headers.is_empty() {
        state.select(Some(selected_row));
    }
    frame.render_stateful_widget(table, area, &mut state);
}

fn sort_raw_lines(raw: &mut String, column: usize, descending: bool) {
    let mut lines = raw.lines().map(str::to_owned).collect::<Vec<_>>();
    lines.sort_by(|left, right| {
        let left_value = left.split('\t').nth(column).unwrap_or_default().trim();
        let right_value = right.split('\t').nth(column).unwrap_or_default().trim();
        let comparison = match (left_value.parse::<f64>(), right_value.parse::<f64>()) {
            (Ok(left_number), Ok(right_number)) => left_number
                .partial_cmp(&right_number)
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => left_value.to_lowercase().cmp(&right_value.to_lowercase()),
        };
        if descending {
            comparison.reverse()
        } else {
            comparison
        }
    });
    *raw = lines.join("\n");
}

fn display_cell(value: &str) -> String {
    [
        "list=",
        "board=",
        "revision=",
        "status=",
        "build=",
        "lines=",
        "missing=",
        "received=",
    ]
    .iter()
    .find_map(|prefix| value.strip_prefix(prefix))
    .map_or_else(|| value.to_owned(), str::to_owned)
}

fn selected_line<'a>(raw: &'a str, row_index: usize, filter: &str) -> Option<&'a str> {
    let filter = filter.to_lowercase();
    raw.lines()
        .filter(|line| filter.is_empty() || line.to_lowercase().contains(&filter))
        .nth(row_index)
}

fn selected_first_column(raw: &str, row_index: usize, filter: &str) -> Option<String> {
    selected_line(raw, row_index, filter)
        .and_then(|line| line.split('\t').next())
        .filter(|value| !value.is_empty() && !value.starts_with("No "))
        .map(str::to_owned)
}

fn selected_board(raw: &str, row_index: usize, filter: &str) -> Option<(String, String)> {
    let mut columns = selected_line(raw, row_index, filter)?.split('\t');
    Some((columns.next()?.to_owned(), columns.next()?.to_owned()))
}

fn selected_purchase_list_id(raw: &str, row_index: usize, filter: &str) -> Option<String> {
    selected_line(raw, row_index, filter)?
        .split('\t')
        .find_map(|column| column.strip_prefix("list="))
        .map(str::to_owned)
}

fn selected_build_order_id(raw: &str, row_index: usize, filter: &str) -> Option<String> {
    selected_first_column(raw, row_index, filter)
}

fn selected_build_board_revision(
    raw: &str,
    row_index: usize,
    filter: &str,
) -> Option<(String, String)> {
    let mut columns = selected_line(raw, row_index, filter)?.split('\t');
    Some((columns.nth(1)?.to_owned(), columns.next()?.to_owned()))
}

fn visible_row_count(raw: &str, filter: &str, skip_header: bool) -> usize {
    let filter = filter.to_lowercase();
    raw.lines()
        .enumerate()
        .filter(|(index, line)| !(skip_header && *index == 0 && line.starts_with("part\t")))
        .filter(|(_, line)| !line.starts_with("No "))
        .filter(|(_, line)| filter.is_empty() || line.to_lowercase().contains(&filter))
        .count()
}

fn action_menu_text(language: Language, screen: Screen) -> String {
    let pt = matches!(language, Language::PortugueseBrazil);
    let text = match (screen, pt) {
        (Screen::Parts, true) => {
            "a adicionar, d detalhes, E Editar, r referência, R editar Referência, l alias, A editar Alias, t parâmetro, P editar Parâmetro, g tag, T editar Tag."
        }
        (Screen::Parts, false) => {
            "a add, d details, E Edit, r reference, R edit Reference, l alias, A edit Alias, t parameter, P edit Parameter, g tag, T edit Tag."
        }
        (Screen::Stock, true) => "rEceber, reTirar, Mover, Conferir saldos, Relatório de estoque.",
        (Screen::Stock, false) => "rEceive, isSue, Move, Check balances, Report stock.",
        (Screen::Boards, true) => {
            "Nova placa, Importar CSV, importar XML, Verificar, Relatório, Conteúdo, Lista de compras, mAnual, substituto."
        }
        (Screen::Boards, false) => {
            "New board, Import CSV, import XML, Verify, Report, Contents, List purchases, mAnual, substitute."
        }
        (Screen::Builds, true) => {
            "pLanejar, pReparar, reserVar, consumir, Dano/perda, cAncelar, relaTório. Tab alterna compras; rEceber, moStrar e atUalizar compras."
        }
        (Screen::Builds, false) => {
            "pLan, pRepare, reserVe, consume, Damage/loss, cAncel, reporT. Tab switches purchases; rEceive, Show and UpDate purchases."
        }
    };
    text.to_owned()
}

fn shortcut(key: &str) -> Span<'static> {
    Span::styled(
        key.to_owned(),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
    )
}

#[allow(clippy::too_many_lines, dead_code)]
fn legacy_action_menu_lines(language: Language, screen: Screen) -> Vec<Line<'static>> {
    let pt = matches!(language, Language::PortugueseBrazil);
    match (screen, pt) {
        (Screen::Parts, true) => vec![Line::from(vec![
            shortcut("9"),
            Span::raw(" adicionar, "),
            shortcut("d"),
            Span::raw(" detalhes, "),
            shortcut("E"),
            Span::raw(" editar, "),
            shortcut("r"),
            Span::raw(" referência, "),
            shortcut("R"),
            Span::raw(" editar referência, "),
            shortcut("y"),
            Span::raw(" alias, "),
            shortcut("A"),
            Span::raw(" editar alias, "),
            shortcut("t"),
            Span::raw(" parâmetro, "),
            shortcut("T"),
            Span::raw(" editar parâmetro, "),
            shortcut("g"),
            Span::raw(" tag, "),
            shortcut("G"),
            Span::raw(" editar tag"),
        ])],
        (Screen::Parts, false) => vec![Line::from(vec![
            shortcut("9"),
            Span::raw(" add, "),
            shortcut("d"),
            Span::raw(" details, "),
            shortcut("E"),
            Span::raw(" edit, "),
            shortcut("r"),
            Span::raw(" reference, "),
            shortcut("R"),
            Span::raw(" edit reference, "),
            shortcut("y"),
            Span::raw(" alias, "),
            shortcut("A"),
            Span::raw(" edit alias, "),
            shortcut("t"),
            Span::raw(" parameter, "),
            shortcut("T"),
            Span::raw(" edit parameter, "),
            shortcut("g"),
            Span::raw(" tag, "),
            shortcut("G"),
            Span::raw(" edit tag"),
        ])],
        (Screen::Stock, true) => vec![
            Line::from(vec![
                shortcut("1"),
                Span::raw(" receber, "),
                shortcut("2"),
                Span::raw(" retirar, "),
                shortcut("3"),
                Span::raw(" transferir, "),
                shortcut("h"),
                Span::raw(" conferir saldos, "),
                shortcut("j"),
                Span::raw(" relatório de estoque"),
            ]),
            Line::from(vec![
                shortcut("I/O/M/H/J"),
                Span::raw(" usam a linha selecionada"),
            ]),
        ],
        (Screen::Stock, false) => vec![
            Line::from(vec![
                shortcut("1"),
                Span::raw(" receive, "),
                shortcut("2"),
                Span::raw(" issue, "),
                shortcut("3"),
                Span::raw(" move, "),
                shortcut("h"),
                Span::raw(" reconcile, "),
                shortcut("j"),
                Span::raw(" stock report"),
            ]),
            Line::from(vec![
                shortcut("I/O/M/H/J"),
                Span::raw(" use the selected row"),
            ]),
        ],
        (Screen::Boards, true) => vec![
            Line::from(vec![
                shortcut("0"),
                Span::raw(" criar placa, "),
                shortcut("i"),
                Span::raw(" importar CSV, "),
                shortcut("x"),
                Span::raw(" importar XML, "),
                shortcut("4"),
                Span::raw(" verificar, "),
                shortcut("o"),
                Span::raw(" relatório, "),
                shortcut("f"),
                Span::raw(" conteúdo, "),
            ]),
            Line::from(vec![
                shortcut("l"),
                Span::raw(" compras, "),
                shortcut("w"),
                Span::raw(" compra manual, "),
                shortcut("u"),
                Span::raw(" substituto. "),
                shortcut("Enter/K/R/L"),
                Span::raw(" usam a placa selecionada"),
            ]),
        ],
        (Screen::Boards, false) => vec![
            Line::from(vec![
                shortcut("0"),
                Span::raw(" create board, "),
                shortcut("i"),
                Span::raw(" import CSV, "),
                shortcut("x"),
                Span::raw(" import XML, "),
                shortcut("4"),
                Span::raw(" check, "),
                shortcut("o"),
                Span::raw(" report, "),
                shortcut("f"),
                Span::raw(" contents, "),
            ]),
            Line::from(vec![
                shortcut("l"),
                Span::raw(" purchase list, "),
                shortcut("w"),
                Span::raw(" manual purchase, "),
                shortcut("u"),
                Span::raw(" substitute. "),
                shortcut("Enter/K/R/L"),
                Span::raw(" use the selected board"),
            ]),
        ],
        (Screen::Builds, true) => vec![
            Line::from(vec![
                shortcut("5"),
                Span::raw(" planejar, "),
                shortcut("P"),
                Span::raw(" preparar, "),
                shortcut("6"),
                Span::raw(" reservar, "),
                shortcut("7"),
                Span::raw(" consumir, "),
                shortcut("8"),
                Span::raw(" perda, "),
                shortcut("c"),
                Span::raw(" cancelar, "),
                shortcut("m"),
                Span::raw(" relatório"),
            ]),
            Line::from(vec![
                shortcut("Tab"),
                Span::raw(" alterna compras; "),
                shortcut("n/v/U"),
                Span::raw(" operam a lista"),
            ]),
        ],
        (Screen::Builds, false) => vec![
            Line::from(vec![
                shortcut("5"),
                Span::raw(" plan, "),
                shortcut("P"),
                Span::raw(" prepare, "),
                shortcut("6"),
                Span::raw(" reserve, "),
                shortcut("7"),
                Span::raw(" consume, "),
                shortcut("8"),
                Span::raw(" loss, "),
                shortcut("c"),
                Span::raw(" cancel, "),
                shortcut("m"),
                Span::raw(" report"),
            ]),
            Line::from(vec![
                shortcut("Tab"),
                Span::raw(" switches purchases; "),
                shortcut("n/v/U"),
                Span::raw(" operate the list"),
            ]),
        ],
    }
}

#[allow(clippy::too_many_lines)]
fn action_menu_lines(language: Language, screen: Screen) -> Vec<Line<'static>> {
    let pt = matches!(language, Language::PortugueseBrazil);
    match (screen, pt) {
        (_, true) => vec![action_line(&[
            ("A", "Adicionar"),
            ("E", "Editar"),
            ("D", "Deletar"),
            ("V", "Visualizar"),
        ])],
        (_, false) => vec![action_line(&[
            ("A", "Add"),
            ("E", "Edit"),
            ("D", "Delete"),
            ("V", "View"),
        ])],
    }
}

fn action_line(actions: &[(&str, &str)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, (key, label)) in actions.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" | "));
        }
        if let Some(label_spans) = styled_action_word(label, key) {
            spans.extend(label_spans);
        } else {
            spans.push(shortcut(key));
            spans.push(Span::raw(format!(" {label}")));
        }
    }
    Line::from(spans)
}

fn styled_action_word(word: &str, key: &str) -> Option<Vec<Span<'static>>> {
    let key = key.chars().next()?.to_ascii_lowercase();
    let (start, character) = word
        .char_indices()
        .find(|(_, character)| character.to_ascii_lowercase() == key)?;
    let end = start + character.len_utf8();
    let mut spans = Vec::new();
    if start > 0 {
        spans.push(Span::raw(word[..start].to_owned()));
    }
    spans.push(shortcut(&character.to_string()));
    if end < word.len() {
        spans.push(Span::raw(word[end..].to_owned()));
    }
    Some(spans)
}

#[allow(clippy::too_many_lines)]
fn wizard_display(wizard: &Wizard, language: Language, screen: Screen) -> String {
    let pt = matches!(language, Language::PortugueseBrazil);
    if wizard.kind.is_none() {
        return format!(
            "{}\n\n{}\n\n{}",
            if pt {
                "Ações guiadas"
            } else {
                "Guided actions"
            },
            action_menu_text(language, screen),
            if pt {
                "Escolha uma opção ou pressione Esc."
            } else {
                "Choose an option or press Esc."
            }
        );
    }
    if matches!(wizard.kind, Some(WizardKind::AddPart)) {
        let fields = add_part_field_labels(language);
        if wizard.step == 0 {
            let rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.add_field { ">" } else { " " };
                    format!(
                        "{marker} {field}: {}",
                        wizard.values.get(index).map_or("", String::as_str)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                if pt {
                    "Adicionar componente"
                } else {
                    "Add part"
                },
                rows,
                if pt {
                    "↑↓ selecionar campo  Enter editar  Esc cancelar"
                } else {
                    "↑↓ select field  Enter edit  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n{}\n\n{}",
            if pt {
                "Adicionar componente"
            } else {
                "Add part"
            },
            if pt { "Campo" } else { "Field" },
            fields[wizard.add_field],
            if pt { "Valor" } else { "Value" },
            wizard.input
        );
    }
    if matches!(wizard.kind, Some(WizardKind::EditPart)) {
        if wizard.step == 0 {
            let rows = wizard
                .edit_actions
                .iter()
                .enumerate()
                .map(|(index, action)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    format!(
                        "{marker} {}",
                        edit_action_display(action, &wizard.values, language)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                if pt { "Editar componente" } else { "Edit part" },
                rows,
                if pt {
                    "↑↓ selecionar campo  Enter editar  Esc cancelar"
                } else {
                    "↑↓ select field  Enter edit  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n{}\n\n{}",
            if pt { "Editar componente" } else { "Edit part" },
            if pt { "Campo" } else { "Field" },
            edit_action_display(
                &wizard.edit_actions[wizard.edit_field],
                &wizard.values,
                language,
            ),
            if pt { "Novo valor" } else { "New value" },
            wizard.input
        );
    }
    if matches!(wizard.kind, Some(WizardKind::UpdateTag)) && wizard.step == 0 {
        let rows = wizard
            .options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                let marker = if index == wizard.selected_option {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {option}")
            })
            .collect::<Vec<_>>()
            .join("\n");
        return format!(
            "{}\n\n{}\n\n{}",
            if pt { "Editar tag" } else { "Edit tag" },
            rows,
            if pt {
                "↑↓ selecionar tag  Enter editar  Esc cancelar"
            } else {
                "↑↓ select tag  Enter edit  Esc cancel"
            }
        );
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

fn add_part_field_labels(language: Language) -> [&'static str; 18] {
    if matches!(language, Language::PortugueseBrazil) {
        [
            "Número da peça",
            "Código interno",
            "Fabricante",
            "MPN",
            "Descrição",
            "Categoria (opcional)",
            "Alias (opcional)",
            "Tipo do alias (opcional)",
            "Tag (opcional)",
            "Nome do parâmetro (opcional)",
            "Valor do parâmetro (opcional)",
            "Unidade do parâmetro (opcional)",
            "Tolerância do parâmetro (opcional)",
            "Tipo da referência (opcional)",
            "Título da referência (opcional)",
            "URL da referência (opcional)",
            "Arquivo local da referência (opcional)",
            "Descrição da referência (opcional)",
        ]
    } else {
        [
            "Part number",
            "Company part number",
            "Manufacturer",
            "MPN",
            "Description",
            "Category (optional)",
            "Alias (optional)",
            "Alias kind (optional)",
            "Tag (optional)",
            "Parameter name (optional)",
            "Parameter value (optional)",
            "Parameter unit (optional)",
            "Parameter tolerance (optional)",
            "Reference type (optional)",
            "Reference title (optional)",
            "Reference URL (optional)",
            "Reference local file (optional)",
            "Reference description (optional)",
        ]
    }
}

fn edit_part_field_labels(language: Language) -> [&'static str; 8] {
    if matches!(language, Language::PortugueseBrazil) {
        [
            "Código interno",
            "Fabricante",
            "MPN",
            "Descrição",
            "Categoria",
            "Valor",
            "Unidade",
            "Moeda",
        ]
    } else {
        [
            "Company part number",
            "Manufacturer",
            "MPN",
            "Description",
            "Category",
            "Value",
            "Unit",
            "Currency",
        ]
    }
}

fn edit_action_display(action: &EditAction, values: &[String], language: Language) -> String {
    let labels = edit_part_field_labels(language);
    match action {
        EditAction::Part(index) => format!(
            "{}: {}",
            labels[*index],
            values.get(index + 1).map_or("", String::as_str)
        ),
        EditAction::Alias { value, kind, .. } => format!("Alias: {value} ({kind})"),
        EditAction::Tag { tag, .. } => format!("Tag: {tag}"),
        EditAction::Parameter {
            name,
            value,
            unit,
            tolerance,
            ..
        } => {
            let suffix = if tolerance.is_empty() {
                String::new()
            } else {
                format!(" ±{tolerance}")
            };
            format!(
                "{}: {name}={value} {}{suffix}",
                if matches!(language, Language::PortugueseBrazil) {
                    "Parâmetro"
                } else {
                    "Parameter"
                },
                unit
            )
        }
        EditAction::Reference { kind, title, .. } => format!(
            "{}: {title} [{kind}]",
            if matches!(language, Language::PortugueseBrazil) {
                "Referência"
            } else {
                "Reference"
            }
        ),
        EditAction::NewAlias { .. } => {
            if matches!(language, Language::PortugueseBrazil) {
                "Novo alias".to_owned()
            } else {
                "New alias".to_owned()
            }
        }
        EditAction::NewTag { .. } => {
            if matches!(language, Language::PortugueseBrazil) {
                "Nova tag".to_owned()
            } else {
                "New tag".to_owned()
            }
        }
        EditAction::NewParameter { .. } => {
            if matches!(language, Language::PortugueseBrazil) {
                "Novo parâmetro".to_owned()
            } else {
                "New parameter".to_owned()
            }
        }
        EditAction::NewReference { .. } => {
            if matches!(language, Language::PortugueseBrazil) {
                "Nova referência".to_owned()
            } else {
                "New reference".to_owned()
            }
        }
    }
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
        WizardKind::PrepareBuild => {
            if pt {
                "Preparar montagem"
            } else {
                "Prepare build"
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
        WizardKind::UpdatePurchaseLine => {
            if pt {
                "Editar linha de compra"
            } else {
                "Update purchase line"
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
        WizardKind::PrepareBuild => vec![
            "build".to_owned(),
            "prepare".to_owned(),
            "--board".to_owned(),
            values[0].clone(),
            "--revision".to_owned(),
            values[1].clone(),
            "--quantity".to_owned(),
            values[2].clone(),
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
        WizardKind::UpdatePurchaseLine => vec![
            "bom".to_owned(),
            "purchase-line-update".to_owned(),
            "--list".to_owned(),
            values[0].clone(),
            "--line".to_owned(),
            values[1].clone(),
            "--quantity".to_owned(),
            values[2].clone(),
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
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::{layout::Rect, style::Modifier};

    use super::{App, Language, Screen};

    #[test]
    fn sorts_table_rows_by_clicked_column() {
        let mut raw = "B\t20\tblue\nA\t10\tred\nC\t30\tgreen".to_owned();
        super::sort_raw_lines(&mut raw, 1, false);
        assert_eq!(raw, "A\t10\tred\nB\t20\tblue\nC\t30\tgreen");
        super::sort_raw_lines(&mut raw, 1, true);
        assert_eq!(raw, "C\t30\tgreen\nB\t20\tblue\nA\t10\tred");
    }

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
    fn escape_closes_detail_panel_before_quitting() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::English);
        app.detail = Some("part_number=R1\nmanufacturer=Example".to_owned());
        assert!(!app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.detail.is_none());
        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)));
    }

    #[test]
    fn mouse_clicks_anywhere_in_action_text() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::English);
        let area = Rect::new(0, 0, 100, 30);
        app.handle_mouse(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 2,
                row: 4,
                modifiers: KeyModifiers::NONE,
            },
            area,
        );
        assert_eq!(
            app.wizard.as_ref().and_then(|wizard| wizard.kind),
            Some(super::WizardKind::AddPart)
        );
    }

    #[test]
    fn mouse_click_switches_tabs() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::English);
        let area = Rect::new(0, 0, 100, 30);
        for (column, expected) in [
            (2, Screen::Parts),
            (12, Screen::Stock),
            (23, Screen::Boards),
            (34, Screen::Builds),
        ] {
            app.handle_mouse(
                MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                },
                area,
            );
            assert_eq!(app.screen, expected);
        }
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
    fn extracts_selected_rows_for_contextual_actions() {
        assert_eq!(
            super::selected_first_column("R1\t10k\nR2\t1k", 1, ""),
            Some("R2".to_owned())
        );
        assert_eq!(
            super::selected_board("controller\tA\npower\tB", 0, ""),
            Some(("controller".to_owned(), "A".to_owned()))
        );
        assert_eq!(
            super::selected_purchase_list_id(
                "list=42\tboard=controller\tstatus=open\nlist=7\tboard=power",
                1,
                "",
            ),
            Some("7".to_owned())
        );
    }

    #[test]
    fn renders_shortcuts_inside_action_words() {
        let line = super::action_line(&[("d", "detalhes"), ("E", "Editar")]);
        let rendered = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert_eq!(rendered, "detalhes | Editar");
        assert!(
            line.spans
                .iter()
                .any(|span| span.style.add_modifier.contains(Modifier::UNDERLINED))
        );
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
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::PrepareBuild,
                &["controller".to_owned(), "A".to_owned(), "2".to_owned()],
            ),
            vec![
                "build",
                "prepare",
                "--board",
                "controller",
                "--revision",
                "A",
                "--quantity",
                "2",
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::UpdatePurchaseLine,
                &["7".to_owned(), "12".to_owned(), "4".to_owned()],
            ),
            vec![
                "bom",
                "purchase-line-update",
                "--list",
                "7",
                "--line",
                "12",
                "--quantity",
                "4",
            ]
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
        app.handle_key(key(KeyCode::Char('s')));
        app.handle_key(key(KeyCode::Char('A')));
        for value in ["LM7805", "2", "Drawer", ""] {
            for character in value.chars() {
                app.handle_key(key(KeyCode::Char(character)));
            }
            app.handle_key(key(KeyCode::Enter));
        }
        assert!(app.status.contains("Added 2.000 units"));
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn direct_add_part_action_starts_guided_registration() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-add-part-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::PortugueseBrazil);
        app.execute_command("init");
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(key(KeyCode::Char('A')));
        for value in [
            "PART-1",
            "CMP-1",
            "TI",
            "LM7805",
            "Regulator",
            "",
            "7805",
            "legacy",
            "power",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
        ] {
            app.handle_key(key(KeyCode::Enter));
            for character in value.chars() {
                app.handle_key(key(KeyCode::Char(character)));
            }
            app.handle_key(key(KeyCode::Enter));
        }
        assert!(app.parts.contains("PART-1"), "{}", app.status);
        app.execute_command("part-show --part PART-1");
        assert!(app.status.contains("7805"));
        assert!(app.status.contains("power"));
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn edit_part_selects_a_field_before_entering_value() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-edit-part-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::PortugueseBrazil);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command("alias add --part PART-1 --value 7805 --kind legacy");
        app.execute_command("tag add --part PART-1 --tag power");
        app.execute_command("parameter add --part PART-1 --name voltage --value 5 --unit V");
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(key(KeyCode::Char('E')));
        {
            let wizard = app.wizard.as_ref().expect("edit wizard should start");
            assert_eq!(wizard.edit_actions.len(), 15);
        }
        for _ in 0..3 {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
        for character in "Novo regulador".chars() {
            app.handle_key(key(KeyCode::Char(character)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(app.parts.contains("Novo regulador"), "{}", app.status);
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }
}
