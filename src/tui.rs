use std::{
    env,
    fmt::Write as _,
    io::{self, Stdout},
    panic::{self, AssertUnwindSafe},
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
use rusqlite::{OptionalExtension, params};

use crate::{
    AppError, Language, Result, bom, build, catalog, database_path, digikey, farnell, inventory,
    mouser, open_database,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Parts,
    Stock,
    Boards,
    Builds,
    Movement,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardKind {
    ReceiveStock,
    ImportStock,
    ImportPartsCsv,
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
    ExportComponentsCsv,
    ExportStockCsv,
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
    EditBoard,
    BoardAddMenu,
    UpdateBuildStatus,
    DeleteBoard,
}

#[derive(Debug, Clone)]
enum EditAction {
    Part(usize),
    AliasValue {
        id: String,
        part: String,
        value: String,
        kind: String,
    },
    AliasKind {
        id: String,
        part: String,
        value: String,
        kind: String,
    },
    TagValue {
        part: String,
        tag: String,
    },
    ParameterName {
        id: String,
        part: String,
        name: String,
        value: String,
        unit: String,
        tolerance: String,
    },
    ParameterValue {
        id: String,
        part: String,
        name: String,
        value: String,
        unit: String,
        tolerance: String,
    },
    ParameterUnit {
        id: String,
        part: String,
        name: String,
        value: String,
        unit: String,
        tolerance: String,
    },
    ParameterTolerance {
        id: String,
        part: String,
        name: String,
        value: String,
        unit: String,
        tolerance: String,
    },
    ReferenceType {
        id: String,
        part: String,
        kind: String,
        title: String,
        url: String,
        local_path: String,
        description: String,
    },
    ReferenceTitle {
        id: String,
        part: String,
        kind: String,
        title: String,
        url: String,
        local_path: String,
        description: String,
    },
    ReferenceUrl {
        id: String,
        part: String,
        kind: String,
        title: String,
        url: String,
        local_path: String,
        description: String,
    },
    ReferenceLocalPath {
        id: String,
        part: String,
        kind: String,
        title: String,
        url: String,
        local_path: String,
        description: String,
    },
    ReferenceDescription {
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
    option_values: Vec<String>,
    values: Vec<String>,
    input: String,
    edit_actions: Vec<EditAction>,
    part_edit_form: bool,
    part_currency: String,
    part_value: Option<String>,
    part_unit: Option<String>,
    part_identifier: Option<String>,
    imported_parameters: Vec<(String, String)>,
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
            option_values: Vec::new(),
            values: Vec::new(),
            input: String::new(),
            edit_actions: Vec::new(),
            part_edit_form: false,
            part_currency: "BRL".to_owned(),
            part_value: None,
            part_unit: None,
            part_identifier: None,
            imported_parameters: Vec::new(),
        }
    }

    fn start(&mut self, kind: WizardKind) {
        self.kind = Some(kind);
        self.step = 0;
        self.edit_field = 0;
        self.add_field = 0;
        self.selected_option = 0;
        self.options.clear();
        self.option_values.clear();
        self.values.clear();
        self.input.clear();
        self.edit_actions.clear();
        self.imported_parameters.clear();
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
            Some(WizardKind::ImportStock) => {
                if pt {
                    ["Arquivo CSV ou XML"][self.step]
                } else {
                    ["CSV or XML file"][self.step]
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
                        "ID da lista (opcional)",
                        "Componente",
                        "Quantidade",
                        "Local",
                        "Lote (opcional)",
                        "Custo unitário (opcional)",
                    ][self.step]
                } else {
                    [
                        "List ID (optional)",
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
                    ["Revisão", "Arquivo CSV"][self.step]
                } else {
                    ["Revision", "CSV file"][self.step]
                }
            }
            Some(WizardKind::ImportBomXml) => {
                if pt {
                    ["Revisão", "Arquivo XML"][self.step]
                } else {
                    ["Revision", "XML file"][self.step]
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
            Some(WizardKind::EditBoard) => [
                if pt { "Nome da placa" } else { "Board name" },
                if pt { "Revisão" } else { "Revision" },
                if pt { "Descrição" } else { "Description" },
                if pt { "Arquivo fonte" } else { "Source file" },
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
            Some(WizardKind::ExportComponentsCsv | WizardKind::ImportPartsCsv) => {
                if pt {
                    ["Arquivo CSV de componentes"][self.step]
                } else {
                    ["Component CSV file"][self.step]
                }
            }
            Some(WizardKind::ExportStockCsv) => {
                if pt {
                    ["Arquivo CSV de estoque"][self.step]
                } else {
                    ["Stock CSV file"][self.step]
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
                WizardKind::ReconcileStock
                | WizardKind::StockReport
                | WizardKind::BuildReport
                | WizardKind::BoardAddMenu
                | WizardKind::DeleteBoard
                | WizardKind::UpdateBuildStatus,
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
                | WizardKind::UpdateAlias
                | WizardKind::EditBoard,
            ) => 4,
            Some(
                WizardKind::CheckBom
                | WizardKind::BomReport
                | WizardKind::PlanBuild
                | WizardKind::ConsumeBuild
                | WizardKind::PurchaseList
                | WizardKind::BomContents
                | WizardKind::CreateBoard
                | WizardKind::ImportBom
                | WizardKind::ImportBomXml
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
                | WizardKind::ExportComponentsCsv
                | WizardKind::ImportPartsCsv
                | WizardKind::ExportStockCsv
                | WizardKind::Backup
                | WizardKind::Restore
                | WizardKind::CancelBuild
                | WizardKind::ImportStock,
            ) => 1,
            Some(
                WizardKind::ReconcileStock
                | WizardKind::StockReport
                | WizardKind::BuildReport
                | WizardKind::BoardAddMenu
                | WizardKind::DeleteBoard
                | WizardKind::UpdateBuildStatus,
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
    selected_row: usize,
    sort_column: Option<usize>,
    sort_descending: bool,
    column_offset: usize,
    filter: String,
    search_line: Option<String>,
    detail: Option<String>,
    detail_scroll: u16,
    detail_selected_row: usize,
    bom_return_context: Option<(String, String, usize)>,
    purchase_return_context: Option<(String, usize)>,
    status: String,
    command_line: Option<String>,
    wizard: Option<Wizard>,
    distributor_lookup: bool,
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
            selected_row: 0,
            sort_column: None,
            sort_descending: false,
            column_offset: 0,
            filter: String::new(),
            search_line: None,
            detail: None,
            detail_scroll: 0,
            detail_selected_row: 0,
            bom_return_context: None,
            purchase_return_context: None,
            status: if matches!(language, Language::PortugueseBrazil) {
                "Pressione p para componentes, s para estoque, b para placas, r para atualizar, q para sair."
            } else {
                "Press p for parts, s for stock, b for boards, r to refresh, q to quit."
            }
            .to_owned(),
            command_line: None,
            wizard: None,
            distributor_lookup: true,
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
        self.purchase_lists = inventory::movement_feed(&connection)?;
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
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::UpdateBuildStatus)))
        {
            if matches!(self.screen, Screen::Movement) {
                return self.handle_purchase_status_key(key);
            }
            return self.handle_update_build_status_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::UpdatePurchaseLine)))
        {
            return self.handle_purchase_line_edit_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::BoardAddMenu)))
        {
            if let KeyCode::Char(choice) = key.code {
                let kind = match choice {
                    'C' => Some(WizardKind::CreateBoard),
                    'I' => Some(WizardKind::ImportBom),
                    'X' => Some(WizardKind::ImportBomXml),
                    _ => None,
                };
                if let Some(kind) = kind {
                    self.wizard = None;
                    let mut wizard = Wizard::menu();
                    wizard.start(kind);
                    if matches!(
                        kind,
                        WizardKind::CreateBoard | WizardKind::ImportBom | WizardKind::ImportBomXml
                    ) {
                        wizard.values = vec![String::new(); 2];
                    } else {
                        wizard.values = vec![String::new(); 3];
                    }
                    self.wizard = Some(wizard);
                }
            }
            if matches!(self.screen, Screen::Movement) {
                let Some(wizard) = &mut self.wizard else {
                    return false;
                };
                match key.code {
                    KeyCode::Esc => self.wizard = None,
                    KeyCode::Up => {
                        wizard.selected_option = wizard.selected_option.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.selected_option = (wizard.selected_option + 1)
                            .min(wizard.options.len().saturating_sub(1));
                    }
                    KeyCode::Enter => {
                        let kind = match wizard
                            .option_values
                            .get(wizard.selected_option)
                            .map(String::as_str)
                        {
                            Some("purchase") => Some(WizardKind::ManualPurchase),
                            Some("receipt") => Some(WizardKind::PurchaseReceive),
                            Some("stock-in") => Some(WizardKind::ReceiveStock),
                            Some("stock-out") => Some(WizardKind::IssueStock),
                            Some("transfer") => Some(WizardKind::MoveStock),
                            Some("loss") => Some(WizardKind::RegisterLoss),
                            _ => None,
                        };
                        if let Some(kind) = kind {
                            self.wizard = None;
                            self.start_wizard(kind);
                        }
                    }
                    _ => {}
                }
            }
            return false;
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
        if key.code == KeyCode::Char('q') {
            return true;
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
            KeyCode::Char('C') if matches!(self.screen, Screen::Builds) => {
                self.consume_selected_build();
                false
            }
            KeyCode::Char('L') if matches!(self.screen, Screen::Builds) => {
                self.record_selected_build_loss();
                false
            }
            KeyCode::Char('X') if matches!(self.screen, Screen::Builds) => {
                self.cancel_selected_build();
                false
            }
            KeyCode::Char('P') if matches!(self.screen, Screen::Builds) => {
                self.prepare_selected_build();
                false
            }
            KeyCode::Char(':') => {
                self.command_line = Some(String::new());
                false
            }
            KeyCode::Char('/') => {
                self.search_line = Some(if matches!(self.screen, Screen::Parts) {
                    self.filter.clone()
                } else {
                    String::new()
                });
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
            KeyCode::Char('5') => {
                self.select_screen(Screen::Movement);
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
                    "BOMs selecionadas.".clone_into(&mut self.status);
                } else {
                    "BOMs selected.".clone_into(&mut self.status);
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
        self.detail_selected_row = 0;
        self.bom_return_context = None;
        match (self.language, screen) {
            (Language::PortugueseBrazil, Screen::Parts) => "Componentes selecionados.",
            (Language::PortugueseBrazil, Screen::Stock) => "Estoque selecionado.",
            (Language::PortugueseBrazil, Screen::Boards) => "BOMs selecionadas.",
            (Language::PortugueseBrazil, Screen::Builds) => "Montagens selecionadas.",
            (Language::PortugueseBrazil, Screen::Movement) => "Movimentação selecionada.",
            (Language::English, Screen::Parts) => "Parts selected.",
            (Language::English, Screen::Stock) => "Stock selected.",
            (Language::English, Screen::Boards) => "BOMs selected.",
            (Language::English, Screen::Builds) => "Builds selected.",
            (Language::English, Screen::Movement) => "Movements selected.",
        }
        .clone_into(&mut self.status);
    }

    fn handle_detail_key(&mut self, key: KeyEvent) -> Option<bool> {
        let detail = self.detail.as_ref()?;
        let purchase_list_detail = is_purchase_list_detail(detail);
        let bom_detail = is_bom_detail(detail);
        match key.code {
            KeyCode::Esc => {
                if !purchase_list_detail && !bom_detail && self.purchase_return_context.is_some() {
                    self.return_to_purchase_list();
                    return Some(false);
                }
                self.detail = None;
                self.detail_scroll = 0;
                self.detail_selected_row = 0;
            }
            KeyCode::Up => {
                if purchase_list_detail || bom_detail {
                    self.detail_selected_row = self.detail_selected_row.saturating_sub(1);
                } else {
                    self.detail_scroll = self.detail_scroll.saturating_sub(1);
                }
            }
            KeyCode::Down => {
                if purchase_list_detail || bom_detail {
                    self.detail_selected_row = (self.detail_selected_row + 1).min(
                        if purchase_list_detail {
                            purchase_list_detail_rows(detail).len()
                        } else {
                            bom_detail_rows(detail).len()
                        }
                        .saturating_sub(1),
                    );
                } else {
                    self.detail_scroll = self.detail_scroll.saturating_add(1);
                }
            }
            KeyCode::Char('V' | 'v') if purchase_list_detail => {
                self.view_selected_purchase_component();
            }
            KeyCode::Enter | KeyCode::Char('E' | 'e') if purchase_list_detail => {
                self.edit_selected_purchase_detail_line();
            }
            KeyCode::Enter | KeyCode::Char('S' | 's') if bom_detail => {
                self.add_substitute_selected_bom_line();
            }
            _ => {}
        }
        Some(false)
    }

    fn view_selected_purchase_component(&mut self) {
        let Some(detail) = self.detail.as_deref() else {
            return;
        };
        let rows = purchase_list_detail_rows(detail);
        let Some(row) = rows.get(self.detail_selected_row) else {
            return;
        };
        let Some(list_id) = detail.lines().find_map(|line| line.strip_prefix("list=")) else {
            return;
        };
        self.purchase_return_context = Some((list_id.to_owned(), self.detail_selected_row));
        self.execute_tokens(vec![
            "part-show".to_owned(),
            "--part".to_owned(),
            row.component.clone(),
        ]);
    }

    fn return_to_purchase_list(&mut self) {
        let Some((list_id, selected_row)) = self.purchase_return_context.take() else {
            return;
        };
        self.execute_tokens(vec![
            "bom".to_owned(),
            "purchase-show".to_owned(),
            "--list".to_owned(),
            list_id,
        ]);
        self.detail_selected_row = selected_row;
    }

    fn handle_context_action_key(&mut self, key: KeyEvent) -> bool {
        let KeyCode::Char(choice) = key.code else {
            return false;
        };
        match (self.screen, choice) {
            (Screen::Parts | Screen::Stock, '/') => {
                self.search_line = Some(if matches!(self.screen, Screen::Parts) {
                    self.filter.clone()
                } else {
                    String::new()
                });
            }
            (Screen::Parts, 'A') => self.start_wizard(WizardKind::AddPart),
            (Screen::Parts, 'E') => self.edit_selected_part(),
            (Screen::Parts, 'l') => self.add_alias_to_selected_part(),
            (Screen::Parts, 'g') => self.add_tag_to_selected_part(),
            (Screen::Parts, 'x') => self.start_wizard(WizardKind::ExportComponentsCsv),
            (Screen::Parts, 'X') => self.start_wizard(WizardKind::ImportPartsCsv),
            (Screen::Stock, 'x') => self.start_wizard(WizardKind::ExportStockCsv),
            (Screen::Parts, 'D') => {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Exclusão de componentes ainda não implementada.".to_owned()
                } else {
                    "Part deletion is not implemented yet.".to_owned()
                };
            }
            (Screen::Parts | Screen::Boards, 'V' | 'v') => self.open_selected_item(),
            (Screen::Stock, 'A') => self.receive_selected_stock(),
            (Screen::Stock, 'X') => self.start_wizard(WizardKind::ImportStock),
            (Screen::Stock, 'E') => self.move_selected_stock(),
            (Screen::Stock, 'D') => {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Exclusão de estoque ainda não implementada.".to_owned()
                } else {
                    "Stock deletion is not implemented yet.".to_owned()
                };
            }
            (Screen::Stock, 'V' | 'v') => self.show_selected_stock_history(),
            (Screen::Boards, 'A') => self.start_board_add_menu(),
            (Screen::Boards, 'E') => self.edit_selected_board(),
            (Screen::Boards, 'D') => self.delete_selected_board(),
            (Screen::Builds, 'A') => self.start_new_build(),
            (Screen::Builds, 'E') => {
                self.edit_selected_build_status();
            }
            (Screen::Builds, 'D') => self.delete_selected_build(),
            (Screen::Builds, 'V') => {
                self.open_selected_build_bom();
            }
            (Screen::Movement, 'A') => self.start_movement_add_menu(),
            (Screen::Movement, 'E') => self.edit_selected_movement_status(),
            (Screen::Movement, 'V') => self.show_selected_purchase_list(),
            (Screen::Movement, 'D') => {
                self.delete_selected_movement();
            }
            _ => return false,
        }
        true
    }

    fn add_alias_to_selected_part(&mut self) {
        if let Some(part) = selected_first_column(&self.parts, self.selected_row, &self.filter) {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::AddAlias);
            wizard.values = vec![part];
            self.wizard = Some(wizard);
        }
    }

    fn add_tag_to_selected_part(&mut self) {
        if let Some(part) = selected_first_column(&self.parts, self.selected_row, &self.filter) {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::AddTag);
            wizard.values = vec![part];
            self.wizard = Some(wizard);
        }
    }

    fn start_wizard(&mut self, kind: WizardKind) {
        let mut wizard = Wizard::menu();
        wizard.start(kind);
        if matches!(kind, WizardKind::AddPart) {
            wizard.values = vec![String::new(); 21];
        }
        if matches!(kind, WizardKind::CreateBoard) {
            wizard.values = vec![String::new(); 2];
        }
        if matches!(kind, WizardKind::ManualPurchase) {
            wizard.values = vec![String::new(); 3];
        }
        if matches!(kind, WizardKind::AddSubstitute) {
            wizard.values = vec![String::new(); 3];
        }
        if matches!(
            kind,
            WizardKind::ReceiveStock | WizardKind::IssueStock | WizardKind::MoveStock
        ) {
            wizard.values = vec![String::new(); stock_field_count(kind)];
        }
        if matches!(
            kind,
            WizardKind::PlanBuild
                | WizardKind::PrepareBuild
                | WizardKind::ReserveBuild
                | WizardKind::ConsumeBuild
                | WizardKind::RegisterLoss
                | WizardKind::PurchaseReceive
                | WizardKind::UpdatePurchaseLine
        ) {
            wizard.values = vec![String::new(); build_field_count(kind)];
        }
        self.wizard = Some(wizard);
    }

    fn start_board_add_menu(&mut self) {
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::BoardAddMenu);
        self.wizard = Some(wizard);
    }

    fn start_movement_add_menu(&mut self) {
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::BoardAddMenu);
        wizard.options = if matches!(self.language, Language::PortugueseBrazil) {
            vec![
                "Compra manual".to_owned(),
                "Chegada de compra".to_owned(),
                "Entrada manual".to_owned(),
                "Saída".to_owned(),
                "Transferência".to_owned(),
                "Perda de montagem".to_owned(),
            ]
        } else {
            vec![
                "Manual purchase".to_owned(),
                "Purchase receipt".to_owned(),
                "Manual stock entry".to_owned(),
                "Stock issue".to_owned(),
                "Transfer".to_owned(),
                "Build loss".to_owned(),
            ]
        };
        wizard.option_values = vec![
            "purchase".to_owned(),
            "receipt".to_owned(),
            "stock-in".to_owned(),
            "stock-out".to_owned(),
            "transfer".to_owned(),
            "loss".to_owned(),
        ];
        self.wizard = Some(wizard);
    }

    fn start_new_build(&mut self) {
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::PrepareBuild);
        wizard.values = vec![String::new(), String::new(), String::new()];
        wizard.options.clear();
        wizard.option_values.clear();
        for line in self.boards.lines().filter(|line| !line.trim().is_empty()) {
            let mut columns = line.split('\t');
            let board = columns.next().unwrap_or_default();
            let revision = columns.next().unwrap_or_default();
            if board.is_empty() {
                continue;
            }
            wizard.options.push(format!("{board} | Revisão {revision}"));
            wizard.option_values.push(format!("{board}\t{revision}"));
        }
        wizard.step = 2;
        wizard.selected_option = 0;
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
        match self.screen {
            Screen::Parts => sort_raw_lines(&mut self.parts, column, descending),
            Screen::Stock => sort_raw_lines(&mut self.stock, column, descending),
            Screen::Boards => sort_raw_lines(&mut self.boards, column, descending),
            Screen::Builds => sort_raw_lines(&mut self.build_orders, column, descending),
            Screen::Movement => sort_raw_lines(&mut self.purchase_lists, column, descending),
        }
        self.selected_row = 0;
    }

    #[allow(clippy::too_many_lines)]
    fn handle_mouse(&mut self, mouse: MouseEvent, area: Rect) {
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            if self.wizard.is_some()
                || self.detail.is_some()
                || self.search_line.is_some()
                || self.command_line.is_some()
            {
                return;
            }
            let count = self.current_row_count();
            if count == 0 {
                return;
            }
            self.selected_row = match mouse.kind {
                MouseEventKind::ScrollUp => self.selected_row.saturating_sub(1),
                MouseEventKind::ScrollDown => (self.selected_row + 1).min(count - 1),
                _ => self.selected_row,
            };
            return;
        }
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
                [
                    "1 Componentes",
                    "2 Estoque",
                    "3 BOM",
                    "4 Montagens",
                    "5 Movimentação",
                ]
            } else {
                ["1 Parts", "2 Stock", "3 BOM", "4 Builds", "5 Movements"]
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
                        3 => Screen::Builds,
                        _ => Screen::Movement,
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
                        (sections[0], 10)
                    } else {
                        (sections[1], 8)
                    }
                }
                Screen::Parts => (content_area, 10),
                Screen::Stock => (content_area, 7),
                Screen::Boards => (content_area, 4),
                Screen::Movement => (content_area, 8),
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
                let search = self.search_line.take().unwrap_or_default();
                if matches!(self.screen, Screen::Parts) {
                    let connection = match open_database(&database_path(&self.data_dir)) {
                        Ok(connection) => connection,
                        Err(error) => {
                            self.status = error.to_string();
                            return false;
                        }
                    };
                    match catalog::search_parts(
                        &connection,
                        &catalog::SearchQuery {
                            field: catalog::SearchField::Text,
                            value: search,
                        },
                    ) {
                        Ok(parts) => {
                            self.parts = parts;
                            self.filter.clear();
                            self.selected_row = 0;
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                } else {
                    self.filter = search;
                    self.selected_row = 0;
                }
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
            Screen::Builds => visible_row_count(&self.build_orders, &self.filter, true),
            Screen::Movement => {
                if self.purchase_lists == "No purchase lists found" {
                    0
                } else {
                    visible_row_count(&self.purchase_lists, &self.filter, false)
                }
            }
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
                    self.show_selected_board_details(&board, &revision);
                }
            }
            Screen::Builds => {
                if let Some((board, revision)) = selected_build_board_revision(
                    &self.build_orders,
                    self.selected_row,
                    &self.filter,
                ) {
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
            Screen::Stock => {}
            Screen::Movement => self.show_selected_purchase_list(),
        }
    }

    fn show_selected_board_details(&mut self, board: &str, revision: &str) {
        let connection = match open_database(&database_path(&self.data_dir)) {
            Ok(connection) => connection,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        let result = connection.query_row(
            "SELECT COALESCE(b.description, ''),
                    COALESCE(br.source_file, '')
             FROM boards b
             LEFT JOIN board_revisions br ON br.board_id = b.id
             WHERE b.name = ?1 AND (?2 = '-' OR br.name = ?2)
             LIMIT 1",
            params![board, revision],
            |row| {
                Ok(format!(
                    "board={board}\nrevision={revision}\ndescription={}\nsource_file={}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?
                ))
            },
        );
        match result {
            Ok(mut detail) => {
                if revision != "-" {
                    match bom::contents_detail(&connection, board, revision) {
                        Ok(contents) => {
                            detail.push_str("\n\nbom_lines\n");
                            detail.push_str(&contents);
                        }
                        Err(error) => {
                            self.status = error.to_string();
                        }
                    }
                }
                self.detail = Some(detail);
                self.detail_scroll = 0;
                self.detail_selected_row = 0;
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn edit_selected_board(&mut self) {
        if let Some((board, revision)) =
            selected_board(&self.boards, self.selected_row, &self.filter)
        {
            let connection = match open_database(&database_path(&self.data_dir)) {
                Ok(connection) => connection,
                Err(error) => {
                    self.status = error.to_string();
                    return;
                }
            };
            let result = connection.query_row(
                "SELECT COALESCE(b.description, ''),
                        COALESCE(br.source_file, '')
                 FROM boards b
                 LEFT JOIN board_revisions br ON br.board_id = b.id
                 WHERE b.name = ?1 AND (?2 = '-' OR br.name = ?2)
                 LIMIT 1",
                params![board, revision],
                |row| {
                    Ok(vec![
                        board.clone(),
                        revision.clone(),
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                    ])
                },
            );
            match result {
                Ok(mut values) => {
                    let mut wizard = Wizard::menu();
                    wizard.start(WizardKind::EditBoard);
                    wizard.values = std::mem::take(&mut values);
                    wizard.edit_field = 0;
                    self.wizard = Some(wizard);
                }
                Err(error) => self.status = error.to_string(),
            }
        }
    }

    fn delete_selected_board(&mut self) {
        let Some((board, revision)) = selected_board(&self.boards, self.selected_row, &self.filter)
        else {
            return;
        };
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::DeleteBoard);
        wizard.values = vec![board, revision];
        wizard.options = if matches!(self.language, Language::PortugueseBrazil) {
            vec!["Não".to_owned(), "Sim".to_owned()]
        } else {
            vec!["No".to_owned(), "Yes".to_owned()]
        };
        wizard.option_values = vec!["no".to_owned(), "yes".to_owned()];
        wizard.selected_option = 0;
        self.wizard = Some(wizard);
    }

    fn edit_selected_part(&mut self) {
        if let Some(identifier) =
            selected_first_column(&self.parts, self.selected_row, &self.filter)
        {
            match self.selected_part_edit_data(&identifier) {
                Ok(Some((values, edit_actions))) => {
                    let mut wizard = Wizard::menu();
                    wizard.start(WizardKind::AddPart);
                    wizard.values = vec![
                        values[0].clone(),
                        values[1].clone(),
                        values[2].clone(),
                        values[3].clone(),
                        values[4].clone(),
                        values[5].clone(),
                        values[6].clone(),
                        values[7].clone(),
                        values[9].clone(),
                    ];
                    wizard.values.resize(21, String::new());
                    if let Some((kind, title, url, local_path, description)) = edit_actions
                        .iter()
                        .filter_map(|action| {
                            if let EditAction::ReferenceType {
                                kind,
                                title,
                                url,
                                local_path,
                                description,
                                ..
                            } = action
                            {
                                Some((kind, title, url, local_path, description))
                            } else {
                                None
                            }
                        })
                        .find(|(kind, ..)| kind.eq_ignore_ascii_case("datasheet"))
                        .or_else(|| {
                            edit_actions.iter().find_map(|action| {
                                if let EditAction::ReferenceType {
                                    kind,
                                    title,
                                    url,
                                    local_path,
                                    description,
                                    ..
                                } = action
                                {
                                    Some((kind, title, url, local_path, description))
                                } else {
                                    None
                                }
                            })
                        })
                    {
                        kind.clone_into(&mut wizard.values[16]);
                        title.clone_into(&mut wizard.values[17]);
                        url.clone_into(&mut wizard.values[18]);
                        local_path.clone_into(&mut wizard.values[19]);
                        description.clone_into(&mut wizard.values[20]);
                    }
                    wizard.part_edit_form = true;
                    wizard.part_currency.clone_from(&values[8]);
                    wizard.part_value = Some(values[6].clone());
                    wizard.part_unit = Some(values[7].clone());
                    wizard.part_identifier = Some(values[0].clone());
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
                    COALESCE(p.unit, ''), COALESCE(p.currency, 'BRL'),
                    COALESCE(p.footprint, '')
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
                    row.get::<_, String>(9)?,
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
                    let id = row.get::<_, i64>(0)?.to_string();
                    let value = row.get::<_, String>(1)?;
                    let kind = row.get::<_, String>(2)?;
                    Ok(vec![
                        EditAction::AliasValue {
                            id: id.clone(),
                            part: part.clone(),
                            value: value.clone(),
                            kind: kind.clone(),
                        },
                        EditAction::AliasKind {
                            id,
                            part: part.clone(),
                            value,
                            kind,
                        },
                    ])
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<Vec<_>>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(aliases.into_iter().flatten());
        }
        {
            let mut statement = connection
                .prepare("SELECT tag FROM part_tags WHERE part_id = ?1 ORDER BY tag")
                .map_err(|error| AppError::Operation(error.to_string()))?;
            let tags = statement
                .query_map([part_id], |row| {
                    Ok(EditAction::TagValue {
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
                    let id = row.get::<_, i64>(0)?.to_string();
                    let name = row.get::<_, String>(1)?;
                    let value = row.get::<_, String>(2)?;
                    let unit = row.get::<_, String>(3)?;
                    let tolerance = row.get::<_, String>(4)?;
                    Ok(vec![
                        EditAction::ParameterName {
                            id: id.clone(),
                            part: part.clone(),
                            name: name.clone(),
                            value: value.clone(),
                            unit: unit.clone(),
                            tolerance: tolerance.clone(),
                        },
                        EditAction::ParameterValue {
                            id: id.clone(),
                            part: part.clone(),
                            name: name.clone(),
                            value: value.clone(),
                            unit: unit.clone(),
                            tolerance: tolerance.clone(),
                        },
                        EditAction::ParameterUnit {
                            id: id.clone(),
                            part: part.clone(),
                            name: name.clone(),
                            value: value.clone(),
                            unit: unit.clone(),
                            tolerance: tolerance.clone(),
                        },
                        EditAction::ParameterTolerance {
                            id,
                            part: part.clone(),
                            name,
                            value,
                            unit,
                            tolerance,
                        },
                    ])
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<Vec<_>>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(parameters.into_iter().flatten());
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
                    let id = row.get::<_, i64>(0)?.to_string();
                    let kind = row.get::<_, String>(1)?;
                    let title = row.get::<_, String>(2)?;
                    let url = row.get::<_, String>(3)?;
                    let local_path = row.get::<_, String>(4)?;
                    let description = row.get::<_, String>(5)?;
                    Ok(vec![
                        EditAction::ReferenceType {
                            id: id.clone(),
                            part: part.clone(),
                            kind: kind.clone(),
                            title: title.clone(),
                            url: url.clone(),
                            local_path: local_path.clone(),
                            description: description.clone(),
                        },
                        EditAction::ReferenceTitle {
                            id: id.clone(),
                            part: part.clone(),
                            kind: kind.clone(),
                            title: title.clone(),
                            url: url.clone(),
                            local_path: local_path.clone(),
                            description: description.clone(),
                        },
                        EditAction::ReferenceUrl {
                            id: id.clone(),
                            part: part.clone(),
                            kind: kind.clone(),
                            title: title.clone(),
                            url: url.clone(),
                            local_path: local_path.clone(),
                            description: description.clone(),
                        },
                        EditAction::ReferenceLocalPath {
                            id: id.clone(),
                            part: part.clone(),
                            kind: kind.clone(),
                            title: title.clone(),
                            url: url.clone(),
                            local_path: local_path.clone(),
                            description: description.clone(),
                        },
                        EditAction::ReferenceDescription {
                            id,
                            part: part.clone(),
                            kind,
                            title,
                            url,
                            local_path,
                            description,
                        },
                    ])
                })
                .map_err(|error| AppError::Operation(error.to_string()))?
                .collect::<std::result::Result<Vec<Vec<_>>, _>>()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            edit_actions.extend(references.into_iter().flatten());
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
        let filter = self.filter.to_lowercase();
        let mut columns = self
            .stock
            .lines()
            .filter(|line| filter.is_empty() || line.to_lowercase().contains(&filter))
            .nth(self.selected_row)?
            .split('\t');
        Some((columns.next()?.to_owned(), columns.next()?.to_owned()))
    }

    fn receive_selected_stock(&mut self) {
        if let Some((part, location)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::ReceiveStock);
            wizard.values = vec![part, String::new(), location, String::new()];
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::ReceiveStock);
        }
    }

    fn issue_selected_stock(&mut self) {
        if let Some((part, location)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::IssueStock);
            wizard.values = vec![part, String::new(), location, String::new()];
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::IssueStock);
        }
    }

    fn move_selected_stock(&mut self) {
        if let Some((part, location)) = self.selected_stock() {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::MoveStock);
            wizard.values = vec![part, String::new(), location, String::new()];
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
            if action == "contents" {
                self.show_selected_board_details(&board, &revision);
                return;
            }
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

    fn open_selected_build_bom(&mut self) {
        if let Some((board, revision)) =
            selected_build_board_revision(&self.build_orders, self.selected_row, &self.filter)
        {
            self.show_selected_board_details(&board, &revision);
        }
    }

    fn show_selected_purchase_list(&mut self) {
        if let Some(list_id) =
            selected_purchase_list_id(&self.purchase_lists, self.selected_row, &self.filter)
        {
            self.purchase_return_context = None;
            if list_id.trim().is_empty() {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Selecione uma lista de compras.".to_owned()
                } else {
                    "Select a purchase list.".to_owned()
                };
                return;
            }

            self.execute_tokens(vec![
                "bom".to_owned(),
                "purchase-show".to_owned(),
                "--list".to_owned(),
                list_id,
            ]);
        }
    }

    fn edit_selected_purchase_detail_line(&mut self) {
        let Some(detail) = self.detail.as_deref() else {
            return;
        };
        if detail.lines().find_map(|line| line.strip_prefix("state=")) == Some("executed") {
            self.status = if matches!(self.language, Language::PortugueseBrazil) {
                "A ordem executada não pode ser editada.".to_owned()
            } else {
                "An executed purchase order cannot be edited.".to_owned()
            };
            return;
        }
        let Some(list_id) = detail.lines().find_map(|line| line.strip_prefix("list=")) else {
            return;
        };
        let rows = purchase_list_detail_rows(detail);
        let Some(row) = rows.get(self.detail_selected_row) else {
            return;
        };
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::UpdatePurchaseLine);
        wizard.values = vec![
            list_id.to_owned(),
            row.line_id.clone(),
            row.component.clone(),
            row.required.clone(),
        ];
        self.detail = None;
        self.detail_scroll = 0;
        self.detail_selected_row = 0;
        self.wizard = Some(wizard);
    }

    fn add_substitute_selected_bom_line(&mut self) {
        let Some(detail) = self.detail.as_deref() else {
            return;
        };
        let rows = bom_detail_rows(detail);
        let Some(row) = rows.get(self.detail_selected_row) else {
            return;
        };
        let Some(board) = detail
            .lines()
            .find_map(|line| line.strip_prefix("board="))
            .map(str::to_owned)
        else {
            return;
        };
        let Some(revision) = detail
            .lines()
            .find_map(|line| line.strip_prefix("revision="))
            .map(str::to_owned)
        else {
            return;
        };
        self.bom_return_context = Some((board, revision, self.detail_selected_row));
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::AddSubstitute);
        wizard.values = vec![row.line_id.clone(), String::new(), String::new()];
        wizard.step = 1;
        self.detail = None;
        self.detail_scroll = 0;
        self.detail_selected_row = 0;
        self.wizard = Some(wizard);
    }

    fn edit_selected_movement_status(&mut self) {
        let Some((event_id, event_type, status, _)) =
            selected_movement(&self.purchase_lists, self.selected_row, &self.filter)
        else {
            return;
        };
        if event_type != "purchase" {
            self.status = if matches!(self.language, Language::PortugueseBrazil) {
                "Somente compras possuem status editável.".to_owned()
            } else {
                "Only purchase entries have an editable status.".to_owned()
            };
            return;
        }
        let Some(list_id) = event_id.strip_prefix("purchase:") else {
            return;
        };
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::UpdateBuildStatus);
        wizard.values = vec![list_id.to_owned(), status];
        wizard.options = vec!["waiting".to_owned(), "executed".to_owned()];
        wizard.selected_option = wizard
            .options
            .iter()
            .position(|value| value == &wizard.values[1])
            .unwrap_or(0);
        self.wizard = Some(wizard);
    }

    fn delete_selected_movement(&mut self) {
        let Some((event_id, event_type, _, _)) =
            selected_movement(&self.purchase_lists, self.selected_row, &self.filter)
        else {
            return;
        };
        if event_type != "purchase" {
            self.status = if matches!(self.language, Language::PortugueseBrazil) {
                "Movimentações executadas não podem ser deletadas.".to_owned()
            } else {
                "Executed movements cannot be deleted.".to_owned()
            };
            return;
        }
        let Some(list_id) = event_id
            .strip_prefix("purchase:")
            .and_then(|value| value.parse::<i64>().ok())
        else {
            return;
        };
        let connection = match open_database(&database_path(&self.data_dir)) {
            Ok(connection) => connection,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        match bom::delete_purchase_list(&connection, list_id) {
            Ok(message) => {
                if let Err(error) = self.refresh() {
                    self.status = error.to_string();
                } else {
                    self.status = message;
                }
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn receive_selected_purchase_list(&mut self) {
        if let Some(list_id) =
            selected_purchase_list_id(&self.purchase_lists, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::PurchaseReceive);
            wizard.values = vec![
                list_id,
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::PurchaseReceive);
        }
    }

    fn edit_selected_build_status(&mut self) {
        if let Some((order_id, status)) =
            selected_build_order_status(&self.build_orders, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::UpdateBuildStatus);
            wizard.values = vec![
                order_id,
                status,
                String::new(),
                String::new(),
                String::new(),
            ];
            wizard.options = vec![
                "planned".to_owned(),
                "reserved".to_owned(),
                "in_progress".to_owned(),
                "completed".to_owned(),
                "cancelled".to_owned(),
                "perda".to_owned(),
            ];
            wizard.step = 0;
            self.wizard = Some(wizard);
        }
    }

    fn consume_selected_build(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            let mut wizard = Wizard::menu();
            wizard.start(WizardKind::ConsumeBuild);
            wizard.values = vec![order_id, String::new()];
            self.wizard = Some(wizard);
        } else {
            self.start_wizard(WizardKind::ConsumeBuild);
        }
    }

    fn record_selected_build_loss(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            self.start_build_loss(order_id);
        }
    }

    fn start_build_loss(&mut self, order_id: String) {
        let connection = match open_database(&database_path(&self.data_dir)) {
            Ok(connection) => connection,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        let components = connection
            .prepare(
                "SELECT DISTINCT bl.identifier
                 FROM bom_lines bl
                 JOIN board_revisions br ON br.id = bl.revision_id
                 JOIN build_orders bo ON bo.revision_id = br.id
                 WHERE bo.id = ?1 AND bl.dnp = 0 AND bl.identifier <> ''
                 ORDER BY bl.identifier",
            )
            .and_then(|mut statement| {
                let rows = statement
                    .query_map(params![order_id.parse::<i64>().unwrap_or(0)], |row| {
                        row.get::<_, String>(0)
                    })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            });
        let mut wizard = Wizard::menu();
        wizard.start(WizardKind::RegisterLoss);
        wizard.values = vec![order_id, String::new(), String::new(), String::new()];
        match components {
            Ok(components) => {
                wizard.options = components;
                wizard.option_values.clone_from(&wizard.options);
                wizard.selected_option = 0;
                wizard.step = 2;
                self.wizard = Some(wizard);
            }
            Err(error) => self.status = error.to_string(),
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

    fn delete_selected_build(&mut self) {
        if let Some(order_id) =
            selected_build_order_id(&self.build_orders, self.selected_row, &self.filter)
        {
            self.execute_tokens(vec![
                "build".to_owned(),
                "delete".to_owned(),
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
            wizard.values = vec![board, revision, String::new()];
            self.wizard = Some(wizard);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle_wizard_key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            if let Some(wizard) = &self.wizard
                && matches!(wizard.kind, Some(WizardKind::EditBoard))
                && wizard.step == 1
            {
                if let Some(wizard) = &mut self.wizard {
                    wizard.step = 0;
                    wizard.input.clear();
                }
                return false;
            }
            if let Some(wizard) = &self.wizard
                && matches!(
                    wizard.kind,
                    Some(
                        WizardKind::ReceiveStock
                            | WizardKind::IssueStock
                            | WizardKind::MoveStock
                            | WizardKind::RegisterLoss
                    )
                )
                && wizard.step == 2
            {
                if let Some(wizard) = &mut self.wizard {
                    wizard.step = 0;
                }
                return false;
            }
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
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::EditBoard)))
        {
            return self.handle_edit_board_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::CreateBoard)))
        {
            return self.handle_create_board_key(key);
        }
        if self.wizard.as_ref().is_some_and(|wizard| {
            matches!(
                wizard.kind,
                Some(WizardKind::ImportBom | WizardKind::ImportBomXml)
            )
        }) {
            return self.handle_import_bom_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::AddPart)))
        {
            return self.handle_add_part_key(key);
        }
        if self.wizard.as_ref().is_some_and(|wizard| {
            matches!(
                wizard.kind,
                Some(WizardKind::ReceiveStock | WizardKind::IssueStock | WizardKind::MoveStock)
            )
        }) {
            return self.handle_stock_form_key(key);
        }
        if self.wizard.as_ref().is_some_and(|wizard| {
            matches!(
                wizard.kind,
                Some(
                    WizardKind::PlanBuild
                        | WizardKind::PrepareBuild
                        | WizardKind::ReserveBuild
                        | WizardKind::ConsumeBuild
                        | WizardKind::RegisterLoss
                        | WizardKind::PurchaseReceive
                        | WizardKind::UpdatePurchaseLine
                )
            )
        }) {
            return self.handle_build_form_key(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::AddSubstitute)))
        {
            return self.handle_add_substitute_key(key);
        }
        if self.wizard.as_ref().is_some_and(|wizard| {
            matches!(wizard.kind, Some(WizardKind::UpdateTag)) && wizard.step == 0
        }) {
            return self.handle_update_tag_selection(key);
        }
        if self
            .wizard
            .as_ref()
            .is_some_and(|wizard| matches!(wizard.kind, Some(WizardKind::DeleteBoard)))
        {
            if let Some(wizard) = &mut self.wizard {
                match key.code {
                    KeyCode::Up => {
                        wizard.selected_option = wizard.selected_option.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.selected_option = (wizard.selected_option + 1)
                            .min(wizard.options.len().saturating_sub(1));
                    }
                    KeyCode::Enter => {
                        let execute = wizard.selected_option == 1;
                        let board = wizard.values.first().cloned().unwrap_or_default();
                        let revision = wizard.values.get(1).cloned().unwrap_or_default();
                        self.wizard = None;
                        if execute {
                            self.execute_tokens(vec![
                                "board".to_owned(),
                                "delete".to_owned(),
                                "--name".to_owned(),
                                board,
                                "--revision".to_owned(),
                                revision,
                            ]);
                        } else {
                            self.status = if matches!(self.language, Language::PortugueseBrazil) {
                                "Exclusão cancelada.".to_owned()
                            } else {
                                "Deletion cancelled.".to_owned()
                            };
                        }
                    }
                    _ => {}
                }
            }
            return false;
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

    fn handle_add_substitute_key(&mut self, key: KeyEvent) -> bool {
        let Some(wizard) = &mut self.wizard else {
            return false;
        };
        match key.code {
            KeyCode::Char(character) => wizard.input.push(character),
            KeyCode::Backspace => {
                wizard.input.pop();
            }
            KeyCode::Enter => {
                wizard.values[wizard.step] = std::mem::take(&mut wizard.input);
                wizard.step += 1;
                if wizard.step == wizard.prompts() {
                    let values = std::mem::take(&mut wizard.values);
                    self.wizard = None;
                    self.execute_tokens(wizard_tokens(WizardKind::AddSubstitute, &values));
                }
            }
            _ => {}
        }
        false
    }

    fn handle_import_bom_key(&mut self, key: KeyEvent) -> bool {
        let mut execute = None;
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1).min(2);
                    }
                    KeyCode::Enter => {
                        if wizard.edit_field == 2 {
                            let values = std::mem::take(&mut wizard.values);
                            let kind = wizard.kind.expect("BOM import kind");
                            execute = Some(wizard_tokens(kind, &values));
                        } else {
                            wizard.step = 1;
                            wizard.input = wizard.values[wizard.edit_field].clone();
                        }
                    }
                    _ => {}
                }
            } else {
                match key.code {
                    KeyCode::Esc => {
                        wizard.step = 0;
                        wizard.input.clear();
                    }
                    KeyCode::Char(character) => wizard.input.push(character),
                    KeyCode::Backspace => {
                        wizard.input.pop();
                    }
                    KeyCode::Enter => {
                        wizard.values[wizard.edit_field] = std::mem::take(&mut wizard.input);
                        wizard.step = 0;
                    }
                    _ => {}
                }
            }
        }
        if let Some(tokens) = execute {
            self.wizard = None;
            self.execute_tokens(tokens);
        }
        false
    }

    fn handle_create_board_key(&mut self, key: KeyEvent) -> bool {
        let mut execute = None;
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1).min(2);
                    }
                    KeyCode::Enter => {
                        if wizard.edit_field == 2 {
                            let values = std::mem::take(&mut wizard.values);
                            execute = Some(wizard_tokens(WizardKind::CreateBoard, &values));
                        } else {
                            wizard.step = 1;
                            wizard.input = wizard.values[wizard.edit_field].clone();
                        }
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
                        wizard.values[wizard.edit_field] = std::mem::take(&mut wizard.input);
                        wizard.step = 0;
                    }
                    _ => {}
                }
            }
        }
        if let Some(tokens) = execute {
            self.wizard = None;
            self.execute_tokens(tokens);
        }
        false
    }

    fn handle_edit_board_key(&mut self, key: KeyEvent) -> bool {
        let mut status = None;
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1).min(3);
                    }
                    KeyCode::Enter => {
                        wizard.step = 1;
                        wizard.input = wizard.values[wizard.edit_field].clone();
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
                        let value = std::mem::take(&mut wizard.input);
                        let old_name = wizard.values[0].clone();
                        let old_revision = wizard.values[1].clone();
                        let connection = match open_database(&database_path(&self.data_dir)) {
                            Ok(connection) => connection,
                            Err(error) => {
                                self.status = error.to_string();
                                return false;
                            }
                        };
                        let result = match wizard.edit_field {
                            0 => connection.execute(
                                "UPDATE boards SET name = ?1, updated_at = CURRENT_TIMESTAMP WHERE name = ?2",
                                params![value.clone(), old_name.clone()],
                            ),
                            1 => connection.execute(
                                "UPDATE board_revisions SET name = ?1
                                 WHERE board_id = (SELECT id FROM boards WHERE name = ?2)
                                   AND name = ?3",
                                params![value.clone(), old_name.clone(), old_revision.clone()],
                            ),
                            2 => connection.execute(
                                "UPDATE boards SET description = ?1, updated_at = CURRENT_TIMESTAMP WHERE name = ?2",
                                params![value.clone(), old_name.clone()],
                            ),
                            3 => connection.execute(
                                "UPDATE board_revisions SET source_file = ?1
                                 WHERE board_id = (SELECT id FROM boards WHERE name = ?2)
                                   AND name = ?3",
                                params![value.clone(), old_name.clone(), old_revision.clone()],
                            ),
                            _ => Ok(0),
                        };
                        match result {
                            Ok(_) => {
                                wizard.values[wizard.edit_field] = value;
                                wizard.step = 0;
                                let _ = self.refresh();
                            }
                            Err(error) => status = Some(error.to_string()),
                        }
                        let _ = old_revision;
                    }
                    _ => {}
                }
            }
        }
        if let Some(status) = status {
            self.status = status;
        }
        false
    }

    fn handle_update_build_status_key(&mut self, key: KeyEvent) -> bool {
        if let Some(wizard) = &mut self.wizard {
            match key.code {
                KeyCode::Up => {
                    wizard.selected_option = wizard.selected_option.saturating_sub(1);
                }
                KeyCode::Down => {
                    wizard.selected_option =
                        (wizard.selected_option + 1).min(wizard.options.len().saturating_sub(1));
                }
                KeyCode::Enter => {
                    let order_id = wizard.values[0].parse::<i64>().ok();
                    let status = wizard.options.get(wizard.selected_option).cloned();
                    if status.as_deref() == Some("perda") {
                        if let Some(order_id) = order_id {
                            let order_id = order_id.to_string();
                            self.wizard = None;
                            self.start_build_loss(order_id);
                        }
                        return false;
                    }
                    if let (Some(order_id), Some(status)) = (order_id, status) {
                        let connection = match open_database(&database_path(&self.data_dir)) {
                            Ok(connection) => connection,
                            Err(error) => {
                                self.status = error.to_string();
                                return false;
                            }
                        };
                        match build::update_status(&connection, order_id, &status) {
                            Ok(message) => {
                                self.wizard = None;
                                if let Err(error) = self.refresh() {
                                    self.status = error.to_string();
                                } else {
                                    self.status = message;
                                }
                            }
                            Err(error) => self.status = error.to_string(),
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn handle_purchase_status_key(&mut self, key: KeyEvent) -> bool {
        if let Some(wizard) = &mut self.wizard {
            match key.code {
                KeyCode::Esc => self.wizard = None,
                KeyCode::Up => {
                    wizard.selected_option = wizard.selected_option.saturating_sub(1);
                }
                KeyCode::Down => {
                    wizard.selected_option =
                        (wizard.selected_option + 1).min(wizard.options.len().saturating_sub(1));
                }
                KeyCode::Enter => {
                    let list_id = wizard.values[0].parse::<i64>().ok();
                    let status = wizard.options.get(wizard.selected_option).cloned();
                    if let (Some(list_id), Some(status)) = (list_id, status) {
                        let connection = match open_database(&database_path(&self.data_dir)) {
                            Ok(connection) => connection,
                            Err(error) => {
                                self.status = error.to_string();
                                return false;
                            }
                        };
                        match bom::update_purchase_status(&connection, list_id, &status) {
                            Ok(message) => {
                                self.wizard = None;
                                if let Err(error) = self.refresh() {
                                    self.status = error.to_string();
                                } else {
                                    self.status = message;
                                }
                            }
                            Err(error) => self.status = error.to_string(),
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn handle_purchase_line_edit_key(&mut self, key: KeyEvent) -> bool {
        let mut submit = None;
        if let Some(wizard) = &mut self.wizard {
            match key.code {
                KeyCode::Esc if wizard.step == 1 => {
                    wizard.step = 0;
                    wizard.input.clear();
                }
                KeyCode::Esc => self.wizard = None,
                KeyCode::Up if wizard.step == 0 => {
                    wizard.edit_field = wizard.edit_field.saturating_sub(1);
                }
                KeyCode::Down if wizard.step == 0 => {
                    wizard.edit_field = (wizard.edit_field + 1).min(2);
                }
                KeyCode::Enter if wizard.step == 0 && wizard.edit_field == 2 => {
                    submit = Some((
                        wizard.values[0].clone(),
                        wizard.values[1].clone(),
                        wizard.values[3].clone(),
                    ));
                }
                KeyCode::Enter if wizard.step == 0 => {
                    wizard.step = 1;
                    wizard.input = wizard.values[wizard.edit_field + 2].clone();
                }
                KeyCode::Char(character) if wizard.step == 1 => wizard.input.push(character),
                KeyCode::Backspace if wizard.step == 1 => {
                    wizard.input.pop();
                }
                KeyCode::Enter if wizard.step == 1 => {
                    wizard.values[wizard.edit_field + 2] = std::mem::take(&mut wizard.input);
                    wizard.step = 0;
                }
                _ => {}
            }
        }
        if let Some((list_id, line_id, required)) = submit {
            let list_id = list_id.parse::<i64>();
            let line_id = line_id.parse::<i64>();
            let required = required.parse::<f64>();
            if let (Ok(list_id), Ok(line_id), Ok(required)) = (list_id, line_id, required) {
                let connection = match open_database(&database_path(&self.data_dir)) {
                    Ok(connection) => connection,
                    Err(error) => {
                        self.status = error.to_string();
                        return false;
                    }
                };
                match bom::update_purchase_line(&connection, list_id, line_id, required) {
                    Ok(message) => {
                        self.wizard = None;
                        if let Err(error) = self.refresh() {
                            self.status = error.to_string();
                        } else {
                            self.status = message;
                        }
                    }
                    Err(error) => self.status = error.to_string(),
                }
            } else {
                self.status = if matches!(self.language, Language::PortugueseBrazil) {
                    "Quantidade necessária inválida.".to_owned()
                } else {
                    "Invalid required quantity.".to_owned()
                };
            }
        }
        false
    }

    #[allow(clippy::too_many_lines)]
    fn handle_build_form_key(&mut self, key: KeyEvent) -> bool {
        let mut execute = None;
        if let Some(wizard) = &mut self.wizard {
            let kind = wizard.kind.expect("build wizard kind");
            if matches!(kind, WizardKind::RegisterLoss | WizardKind::PurchaseReceive)
                && wizard.step == 2
            {
                match key.code {
                    KeyCode::Up => {
                        wizard.selected_option = wizard.selected_option.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.selected_option = (wizard.selected_option + 1)
                            .min(wizard.options.len().saturating_sub(1));
                    }
                    KeyCode::Enter => {
                        if let Some(component) =
                            wizard.option_values.get(wizard.selected_option).cloned()
                        {
                            if kind == WizardKind::RegisterLoss {
                                wizard.values[1] = component;
                                wizard.edit_field = 2;
                            } else {
                                wizard.values[0] = component;
                                wizard.edit_field = 1;
                            }
                            wizard.step = 0;
                            wizard.input.clear();
                            wizard.options.clear();
                            wizard.option_values.clear();
                        }
                    }
                    KeyCode::Esc => {
                        wizard.step = 0;
                        wizard.edit_field = 0;
                        wizard.options.clear();
                        wizard.option_values.clear();
                    }
                    _ => {}
                }
                return false;
            }
            if kind == WizardKind::PrepareBuild && wizard.step == 2 {
                match key.code {
                    KeyCode::Up => {
                        wizard.selected_option = wizard.selected_option.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.selected_option = (wizard.selected_option + 1)
                            .min(wizard.options.len().saturating_sub(1));
                    }
                    KeyCode::Enter => {
                        if let Some(option) = wizard.option_values.get(wizard.selected_option) {
                            let mut columns = option.split('\t');
                            columns
                                .next()
                                .unwrap_or_default()
                                .clone_into(&mut wizard.values[0]);
                            columns
                                .next()
                                .unwrap_or_default()
                                .clone_into(&mut wizard.values[1]);
                        }
                        wizard.step = 0;
                        wizard.edit_field = 2;
                        wizard.options.clear();
                        wizard.option_values.clear();
                    }
                    _ => {}
                }
                return false;
            }
            let field_count = build_field_count(kind);
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1).min(field_count);
                    }
                    KeyCode::Enter => {
                        if kind == WizardKind::RegisterLoss && wizard.edit_field == 1 {
                            wizard.step = 2;
                            wizard.selected_option = 0;
                        } else if kind == WizardKind::RegisterLoss && wizard.edit_field == 0 {
                            wizard.options.clear();
                            wizard.option_values.clear();
                            for line in self
                                .build_orders
                                .lines()
                                .filter(|line| !line.trim().is_empty())
                            {
                                let columns = line.split('\t').collect::<Vec<_>>();
                                if let Some(order_id) = columns.first().filter(|id| !id.is_empty())
                                {
                                    wizard.option_values.push((*order_id).to_owned());
                                    wizard.options.push(format!(
                                        "{} | {} | {}",
                                        order_id,
                                        columns.get(1).copied().unwrap_or("-"),
                                        columns.get(3).copied().unwrap_or("-")
                                    ));
                                }
                            }
                            wizard.step = 2;
                            wizard.selected_option = 0;
                        } else if kind == WizardKind::PurchaseReceive && wizard.edit_field == 0 {
                            wizard.options.clear();
                            wizard.option_values.clear();
                            wizard.options.push(
                                if matches!(self.language, Language::PortugueseBrazil) {
                                    "Sem ordem de compra".to_owned()
                                } else {
                                    "Without purchase order".to_owned()
                                },
                            );
                            wizard.option_values.push(String::new());
                            for line in self
                                .purchase_lists
                                .lines()
                                .filter(|line| !line.trim().is_empty())
                            {
                                let columns = line.split('\t').collect::<Vec<_>>();
                                if columns.get(1) == Some(&"purchase")
                                    && let Some(list_id) =
                                        columns.first().and_then(|id| id.strip_prefix("purchase:"))
                                {
                                    wizard.option_values.push(list_id.to_owned());
                                    wizard.options.push(format!(
                                        "{} | {} | {}",
                                        list_id,
                                        columns.get(2).copied().unwrap_or("-"),
                                        columns.get(6).copied().unwrap_or("-")
                                    ));
                                }
                            }
                            wizard.step = 2;
                            wizard.selected_option = 0;
                        } else if wizard.edit_field == field_count {
                            let values = std::mem::take(&mut wizard.values);
                            if kind == WizardKind::PrepareBuild
                                && (values[0].trim().is_empty()
                                    || values[1].trim().is_empty()
                                    || !values[2].parse::<u64>().is_ok_and(|quantity| quantity > 0))
                            {
                                self.status = if matches!(self.language, Language::PortugueseBrazil)
                                {
                                    "Selecione placa/revisão e informe uma quantidade inteira maior que zero.".to_owned()
                                } else {
                                    "Select a board/revision and enter a positive whole quantity."
                                        .to_owned()
                                };
                            } else {
                                execute = Some(wizard_tokens(kind, &values));
                            }
                        } else {
                            wizard.step = 1;
                            wizard.input = wizard.values[wizard.edit_field].clone();
                        }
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
                        wizard.values[wizard.edit_field] = std::mem::take(&mut wizard.input);
                        wizard.step = 0;
                    }
                    _ => {}
                }
            }
        }
        if let Some(tokens) = execute {
            self.wizard = None;
            self.execute_tokens(tokens);
        }
        false
    }

    fn handle_stock_form_key(&mut self, key: KeyEvent) -> bool {
        let mut execute = None;
        if let Some(wizard) = &mut self.wizard {
            let field_count = stock_field_count(wizard.kind.expect("stock wizard kind"));
            if wizard.step == 2 {
                match key.code {
                    KeyCode::Up => {
                        wizard.selected_option = wizard.selected_option.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.selected_option = (wizard.selected_option + 1)
                            .min(wizard.options.len().saturating_sub(1));
                    }
                    KeyCode::Enter => {
                        if let Some(value) =
                            wizard.option_values.get(wizard.selected_option).cloned()
                        {
                            wizard.values[0] = value;
                        }
                        wizard.step = 0;
                        wizard.options.clear();
                        wizard.option_values.clear();
                    }
                    _ => {}
                }
                return false;
            }
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.edit_field = wizard.edit_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.edit_field = (wizard.edit_field + 1).min(field_count);
                    }
                    KeyCode::Enter => {
                        if wizard.edit_field == field_count {
                            let values = std::mem::take(&mut wizard.values);
                            let kind = wizard.kind.expect("stock wizard kind");
                            execute = Some(wizard_tokens(kind, &values));
                        } else if wizard.edit_field == 0 {
                            wizard.options.clear();
                            wizard.option_values.clear();
                            for line in self.parts.lines().filter(|line| !line.trim().is_empty()) {
                                let mut columns = line.split('\t');
                                let part = columns.next().unwrap_or_default();
                                if part.is_empty() {
                                    continue;
                                }
                                let company = columns.next().unwrap_or_default();
                                let manufacturer = columns.next().unwrap_or_default();
                                let mpn = columns.next().unwrap_or_default();
                                wizard.option_values.push(part.to_owned());
                                wizard
                                    .options
                                    .push(format!("{part} | {company} | {manufacturer} | {mpn}"));
                            }
                            wizard.selected_option = 0;
                            wizard.step = 2;
                        } else {
                            wizard.step = 1;
                            wizard.input = wizard.values[wizard.edit_field].clone();
                        }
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
                        wizard.values[wizard.edit_field] = std::mem::take(&mut wizard.input);
                        wizard.step = 0;
                    }
                    _ => {}
                }
            }
        }
        if let Some(tokens) = execute {
            self.wizard = None;
            self.execute_tokens(tokens);
        }
        false
    }

    fn handle_add_part_key(&mut self, key: KeyEvent) -> bool {
        let mut search_mpn = None;
        if let Some(wizard) = &mut self.wizard {
            if wizard.step == 0 {
                match key.code {
                    KeyCode::Up => {
                        wizard.add_field = wizard.add_field.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        wizard.add_field = (wizard.add_field + 1).min(21);
                    }
                    KeyCode::Enter => {
                        if wizard.add_field == 21 {
                            let values = std::mem::take(&mut wizard.values);
                            let editing = wizard.part_edit_form;
                            let currency = wizard.part_currency.clone();
                            let part_value = wizard.part_value.clone();
                            let part_unit = wizard.part_unit.clone();
                            let part_identifier = wizard
                                .part_identifier
                                .clone()
                                .unwrap_or_else(|| values[0].clone());
                            let imported_parameters =
                                std::mem::take(&mut wizard.imported_parameters);
                            self.wizard = None;
                            if editing {
                                self.execute_edit_part_form(
                                    &values,
                                    &currency,
                                    part_identifier,
                                    part_value,
                                    part_unit,
                                    &imported_parameters,
                                );
                            } else {
                                self.execute_add_part(&values, &imported_parameters);
                            }
                            return false;
                        }
                        wizard.step = 1;
                        wizard.input = if wizard.part_edit_form {
                            String::new()
                        } else {
                            wizard.values[wizard.add_field].clone()
                        };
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
                        if wizard.add_field == 3 {
                            search_mpn = Some(wizard.values[3].clone());
                        }
                        wizard.add_field += 1;
                        wizard.step = 0;
                    }
                    _ => {}
                }
            }
        }
        if let Some(mpn) = search_mpn
            && self.distributor_lookup
        {
            self.fill_part_from_digikey(&mpn);
        }
        false
    }

    fn fill_part_from_digikey(&mut self, mpn: &str) {
        if mpn.trim().is_empty() {
            return;
        }
        match digikey::search(mpn, &self.data_dir) {
            Ok(products) => {
                let Some(product) = products.iter().find(|product| product.matches_mpn(mpn)) else {
                    if env::var_os("FARNELL_API_KEY").is_some() {
                        self.fill_part_from_farnell(mpn);
                        return;
                    }
                    let returned = products
                        .first()
                        .and_then(|product| product.manufacturer_product_number.as_deref())
                        .unwrap_or("unknown");
                    self.status = format!(
                        "Digi-Key: no exact match for {mpn}; API returned {returned}; nothing applied"
                    );
                    return;
                };
                let Some(wizard) = self.wizard.as_mut() else {
                    return;
                };
                if let Some(manufacturer) = product
                    .manufacturer
                    .as_ref()
                    .and_then(|manufacturer| manufacturer.name.as_deref())
                {
                    manufacturer.clone_into(&mut wizard.values[2]);
                }
                if let Some(description) = product
                    .description
                    .as_ref()
                    .and_then(digikey::ProductDescription::text)
                {
                    description.clone_into(&mut wizard.values[4]);
                }
                if let Some(category) = product
                    .category
                    .as_ref()
                    .and_then(|category| category.name.as_deref())
                {
                    category.clone_into(&mut wizard.values[5]);
                }
                if let Some(parameter) = product.parameters.as_ref().and_then(|parameters| {
                    parameters.iter().find(|parameter| {
                        parameter
                            .parameter_text
                            .as_deref()
                            .is_some_and(|name| name.eq_ignore_ascii_case("Package / Case"))
                    })
                }) && let Some(footprint) = parameter.value_text.as_deref()
                {
                    footprint.clone_into(&mut wizard.values[8]);
                }
                wizard.imported_parameters = product
                    .parameters
                    .as_ref()
                    .into_iter()
                    .flatten()
                    .filter_map(|parameter| {
                        Some((
                            parameter.parameter_text.as_deref()?.to_owned(),
                            parameter.value_text.as_deref()?.to_owned(),
                        ))
                    })
                    .collect();
                if let Some(datasheet_url) = product.datasheet_url.as_deref() {
                    "datasheet".clone_into(&mut wizard.values[16]);
                    format!("{mpn} datasheet").clone_into(&mut wizard.values[17]);
                    datasheet_url.clone_into(&mut wizard.values[18]);
                }
                if let Some(description) = product.detailed_description.as_deref() {
                    description.clone_into(&mut wizard.values[20]);
                } else if let Some(product_url) = product.url.as_deref() {
                    "product".clone_into(&mut wizard.values[16]);
                    format!("{mpn} product page").clone_into(&mut wizard.values[17]);
                    product_url.clone_into(&mut wizard.values[18]);
                }
                self.status = format!("Digi-Key: fields filled for {mpn}; review before saving");
            }
            Err(error) => {
                if env::var_os("FARNELL_API_KEY").is_some() {
                    self.fill_part_from_farnell(mpn);
                } else {
                    self.status = error.to_string();
                }
            }
        }
    }

    fn fill_part_from_farnell(&mut self, mpn: &str) {
        match farnell::search(mpn) {
            Ok(products) => {
                let Some(product) = products.iter().find(|product| product.matches_mpn(mpn)) else {
                    let returned = products
                        .first()
                        .map_or("unknown", |product| product.mpn().unwrap_or("unknown"));
                    if env::var_os("MOUSER_API_KEY").is_some() {
                        self.fill_part_from_mouser(mpn);
                        return;
                    }
                    self.status = format!(
                        "Farnell: no exact match for {mpn}; API returned {returned}; nothing applied"
                    );
                    return;
                };
                let Some(wizard) = self.wizard.as_mut() else {
                    return;
                };
                if let Some(manufacturer) = product.brand_name.as_deref() {
                    manufacturer.clone_into(&mut wizard.values[2]);
                }
                if let Some(description) = product.display_name.as_deref() {
                    description.clone_into(&mut wizard.values[4]);
                }
                if let Some(footprint) = product.footprint() {
                    footprint.clone_into(&mut wizard.values[8]);
                }
                if let Some(datasheet) = product.datasheets.as_ref().and_then(|items| items.first())
                {
                    "datasheet".clone_into(&mut wizard.values[16]);
                    datasheet
                        .description
                        .as_deref()
                        .unwrap_or("Farnell datasheet")
                        .clone_into(&mut wizard.values[17]);
                    datasheet.url.clone_into(&mut wizard.values[18]);
                }
                wizard.imported_parameters = product
                    .attributes
                    .as_ref()
                    .into_iter()
                    .flatten()
                    .map(|attribute| {
                        (
                            attribute.attribute_label.clone(),
                            attribute.attribute_value.clone(),
                        )
                    })
                    .collect();
                let imported_footprint = wizard.values[8].clone();
                let footprint_status = if imported_footprint.is_empty() {
                    "not provided".to_owned()
                } else {
                    imported_footprint
                };
                self.status = format!(
                    "Farnell: fields filled for {mpn} (footprint: {footprint_status}); review before saving"
                );
            }
            Err(error) => {
                if env::var_os("MOUSER_API_KEY").is_some() {
                    self.fill_part_from_mouser(mpn);
                } else {
                    self.status = error.to_string();
                }
            }
        }
    }

    fn fill_part_from_mouser(&mut self, mpn: &str) {
        match mouser::search(mpn) {
            Ok(products) => {
                let Some(product) = products.iter().find(|product| product.matches_mpn(mpn)) else {
                    self.status = format!("Mouser: no exact match for {mpn}; nothing applied");
                    return;
                };
                let Some(wizard) = self.wizard.as_mut() else {
                    return;
                };
                if let Some(manufacturer) = product.manufacturer.as_deref() {
                    manufacturer.clone_into(&mut wizard.values[2]);
                }
                if let Some(description) = product.description.as_deref() {
                    description.clone_into(&mut wizard.values[4]);
                }
                if let Some(category) = product.category.as_deref() {
                    category.clone_into(&mut wizard.values[5]);
                }
                if let Some(footprint) = product.footprint() {
                    footprint.clone_into(&mut wizard.values[8]);
                }
                wizard.imported_parameters = product
                    .attributes
                    .as_ref()
                    .into_iter()
                    .flatten()
                    .filter_map(|attribute| {
                        Some((
                            attribute.attribute_name.as_deref()?.to_owned(),
                            attribute.attribute_value.as_deref()?.to_owned(),
                        ))
                    })
                    .collect();
                if let Some(url) = product
                    .data_sheet_url
                    .as_deref()
                    .filter(|url| !url.trim().is_empty())
                {
                    "datasheet".clone_into(&mut wizard.values[16]);
                    format!("{mpn} datasheet").clone_into(&mut wizard.values[17]);
                    url.clone_into(&mut wizard.values[18]);
                } else if let Some(url) = product
                    .detail_url
                    .as_deref()
                    .filter(|url| !url.trim().is_empty())
                {
                    "product".clone_into(&mut wizard.values[16]);
                    format!("{mpn} product page").clone_into(&mut wizard.values[17]);
                    url.clone_into(&mut wizard.values[18]);
                }
                let imported_footprint = wizard.values[8].clone();
                let footprint_status = if imported_footprint.is_empty() {
                    "not provided".to_owned()
                } else {
                    imported_footprint
                };
                self.status = format!(
                    "Mouser: fields filled for {mpn} (footprint: {footprint_status}); review before saving"
                );
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn execute_add_part(&mut self, values: &[String], imported_parameters: &[(String, String)]) {
        self.execute_tokens(wizard_tokens(WizardKind::AddPart, values));
        if !values[9].is_empty() && !values[10].is_empty() {
            self.execute_tokens(vec![
                "alias".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--value".to_owned(),
                values[9].clone(),
                "--kind".to_owned(),
                values[10].clone(),
            ]);
        }
        if !values[11].is_empty() {
            self.execute_tokens(vec![
                "tag".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--tag".to_owned(),
                values[11].clone(),
            ]);
        }
        if !values[12].is_empty() && !values[13].is_empty() {
            self.execute_tokens(vec![
                "parameter".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--name".to_owned(),
                values[12].clone(),
                "--value".to_owned(),
                values[13].clone(),
                "--unit".to_owned(),
                values[14].clone(),
                "--tolerance".to_owned(),
                values[15].clone(),
            ]);
        }
        for (name, value) in imported_parameters {
            self.execute_tokens(vec![
                "parameter".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--name".to_owned(),
                name.clone(),
                "--value".to_owned(),
                value.clone(),
            ]);
        }
        if !values[16].is_empty()
            && !values[17].is_empty()
            && (!values[18].is_empty() || !values[19].is_empty())
        {
            let mut tokens = vec![
                "reference".to_owned(),
                "add".to_owned(),
                "--part".to_owned(),
                values[0].clone(),
                "--type".to_owned(),
                values[16].clone(),
                "--title".to_owned(),
                values[17].clone(),
            ];
            if !values[18].is_empty() {
                tokens.extend(["--url".to_owned(), values[18].clone()]);
            }
            if !values[19].is_empty() {
                tokens.extend(["--local-path".to_owned(), values[19].clone()]);
            }
            if !values[20].is_empty() {
                tokens.extend(["--description".to_owned(), values[20].clone()]);
            }
            self.execute_tokens(tokens);
        }
    }

    fn execute_edit_part_form(
        &mut self,
        values: &[String],
        currency: &str,
        identifier: String,
        _part_value: Option<String>,
        _part_unit: Option<String>,
        imported_parameters: &[(String, String)],
    ) {
        let mut update_values = vec![
            values[0].clone(),
            values[1].clone(),
            values[2].clone(),
            values[3].clone(),
            values[4].clone(),
            values[5].clone(),
            values[6].clone(),
            values[7].clone(),
            currency.to_owned(),
        ];
        update_values.resize(18, String::new());
        update_values.push(values[8].clone());
        update_values.push(identifier);
        self.execute_tokens(wizard_tokens(WizardKind::EditPart, &update_values));
        if let Err(error) = self.sync_part_reference(&values[0], values) {
            self.status = error.to_string();
            return;
        }
        if let Err(error) = self.sync_imported_parameters(&values[0], imported_parameters) {
            self.status = error.to_string();
            return;
        }
        if let Err(error) = self.refresh() {
            self.status = error.to_string();
        }
    }

    fn sync_part_reference(&mut self, identifier: &str, values: &[String]) -> Result<()> {
        let reference_type = values.get(16).map_or_default(String::as_str);
        let title = values.get(17).map_or_default(String::as_str);
        let url = values
            .get(18)
            .map(String::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned);
        let local_path = values
            .get(19)
            .map(String::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned);
        if reference_type.trim().is_empty()
            || title.trim().is_empty()
            || url.is_none() && local_path.is_none()
        {
            return Ok(());
        }
        let description = values
            .get(20)
            .map(String::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned);
        let connection = open_database(&database_path(&self.data_dir))?;
        let reference_id = connection
            .query_row(
                "SELECT cr.id
                 FROM catalog_references cr
                 JOIN part_references pr ON pr.reference_id = cr.id
                 JOIN parts p ON p.id = pr.part_id
                 WHERE (p.part_number = ?1 OR p.company_part_number = ?1
                        OR p.manufacturer_part_number = ?1)
                   AND (NULLIF(TRIM(cr.url), '') IS NOT NULL
                        OR NULLIF(TRIM(cr.local_path), '') IS NOT NULL)
                 ORDER BY CASE LOWER(TRIM(cr.reference_type))
                            WHEN 'datasheet' THEN 0
                            ELSE 1
                          END, cr.id
                 LIMIT 1",
                [identifier],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|error| AppError::Operation(error.to_string()))?;
        drop(connection);
        if let Some(id) = reference_id {
            catalog::update_reference(
                &open_database(&database_path(&self.data_dir))?,
                &catalog::ReferenceUpdateInput {
                    id,
                    part_identifier: identifier.to_owned(),
                    reference_type: reference_type.to_owned(),
                    title: title.to_owned(),
                    url,
                    local_path,
                    description,
                },
            )?;
        } else {
            catalog::add_reference(
                &open_database(&database_path(&self.data_dir))?,
                &catalog::ReferenceInput {
                    part_identifier: identifier.to_owned(),
                    reference_type: reference_type.to_owned(),
                    title: title.to_owned(),
                    url,
                    local_path,
                    description,
                },
            )?;
        }
        Ok(())
    }

    fn sync_imported_parameters(
        &mut self,
        identifier: &str,
        imported_parameters: &[(String, String)],
    ) -> Result<()> {
        if imported_parameters.is_empty() {
            return Ok(());
        }
        let connection = open_database(&database_path(&self.data_dir))?;
        let part_id = catalog::find_part_id(&connection, identifier)?;
        for (name, value) in imported_parameters {
            let existing = connection
                .query_row(
                    "SELECT id, COALESCE(unit, ''), COALESCE(tolerance, '')
                     FROM part_parameters
                     WHERE part_id = ?1 AND LOWER(name) = LOWER(?2)
                     ORDER BY id
                     LIMIT 1",
                    params![part_id, name],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(|error| AppError::Operation(error.to_string()))?;
            if let Some((id, unit, tolerance)) = existing {
                catalog::update_parameter(
                    &connection,
                    &catalog::ParameterUpdateInput {
                        id,
                        part_identifier: identifier.to_owned(),
                        name: name.clone(),
                        value: value.clone(),
                        unit: (!unit.is_empty()).then_some(unit),
                        tolerance: (!tolerance.is_empty()).then_some(tolerance),
                    },
                )?;
            } else {
                catalog::add_parameter(
                    &connection,
                    &catalog::ParameterInput {
                        part_identifier: identifier.to_owned(),
                        name: name.clone(),
                        value: value.clone(),
                        unit: None,
                        tolerance: None,
                    },
                )?;
            }
        }
        Ok(())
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
                        Some(action) => {
                            if let Some(value) = edit_action_value(&action) {
                                wizard.step = 1;
                                wizard.input = value;
                            }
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
                        if let Some(action) = wizard.edit_actions.get(wizard.edit_field).cloned() {
                            match action {
                                EditAction::Part(value_index) => {
                                    wizard.values[value_index + 1] = value;
                                    tokens =
                                        Some(wizard_tokens(WizardKind::EditPart, &wizard.values));
                                }
                                action => {
                                    if let Some(updated) = edit_action_update_tokens(action, &value)
                                    {
                                        tokens = Some(updated);
                                    }
                                }
                            }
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
        let show_stock_history = tokens
            .first()
            .is_some_and(|command| command == "stock-history");
        let is_prepare_build = tokens.first().is_some_and(|command| command == "build")
            && tokens.get(1).is_some_and(|command| command == "prepare");
        let is_add_substitute = tokens.first().is_some_and(|command| command == "bom")
            && tokens
                .get(1)
                .is_some_and(|command| command == "substitute-add");
        if is_prepare_build {
            let board = token_option(&tokens, "--board");
            let revision = token_option(&tokens, "--revision");
            let quantity = token_option(&tokens, "--quantity");
            if let (Some(board), Some(revision), Some(quantity)) = (board, revision, quantity)
                && let Ok(quantity) = quantity.parse::<f64>()
            {
                let connection = match open_database(&database_path(&self.data_dir)) {
                    Ok(connection) => connection,
                    Err(error) => {
                        self.status = error.to_string();
                        return;
                    }
                };
                match build::prepare(&connection, &board, &revision, quantity) {
                    Ok(output) => {
                        if let Err(error) = self.refresh() {
                            self.status = error.to_string();
                        } else {
                            self.selected_row = 0;
                            self.detail = None;
                            self.detail_scroll = 0;
                            output.clone_into(&mut self.status);
                        }
                    }
                    Err(error) => self.status = error.to_string(),
                }
                return;
            }
        }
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
                    if is_prepare_build {
                        self.selected_row = 0;
                        self.detail = None;
                        self.detail_scroll = 0;
                        output.clone_into(&mut self.status);
                    }
                    let mut restored_detail_selection = false;
                    if show_stock_history {
                        self.detail = Some(output.clone());
                    } else if is_add_substitute {
                        if let Some((board, revision, selected_row)) =
                            self.bom_return_context.take()
                        {
                            self.show_selected_board_details(&board, &revision);
                            self.detail_selected_row = selected_row;
                            restored_detail_selection = true;
                        } else {
                            self.detail = output.contains('\n').then_some(output.clone());
                        }
                    } else {
                        self.detail = output.contains('\n').then_some(output.clone());
                    }
                    self.detail_scroll = 0;
                    if !restored_detail_selection {
                        self.detail_selected_row = 0;
                    }
                    self.status = output.replace('\n', " | ");
                }
            }
            Err(error) => self.status = error.to_string(),
        }
    }
}

pub(crate) fn run(data_dir: PathBuf, language: Language) -> Result<String> {
    let mut terminal = setup_terminal()?;
    let previous_hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        run_loop(&mut terminal, data_dir, language)
    }));
    panic::set_hook(previous_hook);
    let restore_result = restore_terminal(&mut terminal);
    match (result, restore_result) {
        (Ok(result), Ok(())) => result,
        (Ok(_), Err(error)) => Err(error),
        (Err(payload), Ok(())) => Err(AppError::Operation(format!(
            "TUI panicked: {}",
            panic_message(&payload)
        ))),
        (Err(payload), Err(error)) => Err(AppError::Operation(format!(
            "TUI panicked: {}; terminal restoration also failed: {error}",
            panic_message(&payload)
        ))),
    }
}

fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_owned()
    }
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
    let mut mouse_capture = true;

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
        let should_capture_mouse = app.detail.is_none();
        if should_capture_mouse != mouse_capture {
            if should_capture_mouse {
                execute!(terminal.backend_mut(), EnableMouseCapture).map_err(io_error)?;
            } else {
                execute!(terminal.backend_mut(), DisableMouseCapture).map_err(io_error)?;
            }
            mouse_capture = should_capture_mouse;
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
        Screen::Movement => 4,
    };
    let pt = matches!(app.language, Language::PortugueseBrazil);
    let tabs = Tabs::new(if pt {
        [
            "1 Componentes",
            "2 Estoque",
            "3 BOM",
            "4 Montagens",
            "5 Movimentação",
        ]
    } else {
        ["1 Parts", "2 Stock", "3 BOM", "4 Builds", "5 Movements"]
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
    if app
        .detail
        .as_deref()
        .is_some_and(|detail| is_purchase_list_detail(detail) || is_bom_detail(detail))
    {
        action_lines.push(Line::from(if pt {
            "↑↓ selecionar linha  Enter/S adicionar substituto  Esc voltar"
        } else {
            "↑↓ select row  Enter/S add substitute  Esc back"
        }));
    }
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
        if is_purchase_list_detail(detail) {
            render_purchase_list_detail_table(
                frame,
                layout[2],
                detail,
                app.detail_selected_row,
                pt,
            );
        } else if is_bom_detail(detail) {
            render_bom_detail_table(frame, layout[2], detail, app.detail_selected_row, pt);
        } else {
            let body = Paragraph::new(detail_text(detail))
                .block(Block::default().borders(Borders::ALL).title(if pt {
                    "Detalhes"
                } else {
                    "Details"
                }))
                .scroll((app.detail_scroll, 0))
                .wrap(Wrap { trim: false });
            frame.render_widget(body, layout[2]);
        }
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
                    "Footprint",
                    "Datasheet",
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
                    if pt { "Valor" } else { "Value" },
                    if pt { "Unidade" } else { "Unit" },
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
                    "BOMs e revisões"
                } else {
                    "BOMs and revisions"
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
                render_table(
                    frame,
                    layout[2],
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
                        if pt { "Lista" } else { "Purchase list" },
                        if pt { "Custo" } else { "Cost" },
                    ],
                    &app.filter,
                    app.column_offset,
                    app.selected_row,
                    true,
                );
            }
            Screen::Movement => render_table(
                frame,
                layout[2],
                if pt { "Movimentações" } else { "Movements" },
                &app.purchase_lists,
                &[
                    "ID",
                    if pt { "Tipo" } else { "Type" },
                    if pt { "Componente" } else { "Component" },
                    if pt { "Quantidade" } else { "Quantity" },
                    if pt { "Origem" } else { "Source" },
                    if pt { "Destino" } else { "Destination" },
                    if pt { "Estado" } else { "Status" },
                    if pt { "Data" } else { "Date" },
                ],
                &app.filter,
                app.column_offset,
                app.selected_row,
                false,
            ),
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
#[allow(clippy::too_many_lines)]
fn fixed_bom_text(value: &str, width: usize) -> String {
    let mut chars = value.chars();
    let truncated = chars.by_ref().take(width).collect::<String>();
    if chars.next().is_some() {
        let ellipsis_width = width.saturating_sub(3);
        let mut truncated = value.chars().take(ellipsis_width).collect::<String>();
        truncated.push_str("...");
        truncated
    } else {
        truncated
    }
}

#[allow(clippy::too_many_lines)]
fn detail_text(detail: &str) -> Text<'static> {
    if detail.lines().any(|line| line.starts_with("list="))
        && detail.lines().any(|line| line.starts_with("component="))
    {
        return purchase_list_detail_text(detail);
    }
    if detail
        .lines()
        .any(|line| line.trim() == "bom_lines" || line.trim() == "bom lines")
    {
        let mut lines = Vec::new();
        let mut in_bom = false;
        for line in detail.lines() {
            if line.trim() == "bom_lines" || line.trim() == "bom lines" {
                in_bom = true;
                let pt = detail.contains("board=");
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{:<14}", if pt { "Referência" } else { "Reference" }),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" | {:<18}", if pt { "Componente" } else { "Component" }),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" | {:<32}", if pt { "Descrição" } else { "Description" }),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" | {:>10}", if pt { "Quantidade" } else { "Quantity" }),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" | {:>5}", "DNP"),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!(" | {:>8}", if pt { "Perda" } else { "Loss" }),
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                continue;
            }
            if in_bom && line.contains('\t') {
                let cells = line.split('\t').collect::<Vec<_>>();
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{:<14}", cells.first().copied().unwrap_or("-")),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(format!(
                        " | {:<18}",
                        fixed_bom_text(cells.get(1).copied().unwrap_or("-"), 18)
                    )),
                    Span::raw(format!(
                        " | {:<32}",
                        fixed_bom_text(cells.get(2).copied().unwrap_or("-"), 32)
                    )),
                    Span::raw(format!(" | {:>10}", cells.get(3).copied().unwrap_or("-"))),
                    Span::raw(format!(" | {:>5}", cells.get(4).copied().unwrap_or("-"))),
                    Span::raw(format!(" | {:>8}", cells.get(5).copied().unwrap_or("-"))),
                ]));
            } else if let Some((key, value)) = line.split_once('=') {
                lines.push(Line::from(vec![
                    Span::styled(format!("{key:<18}  =  "), Style::default().fg(Color::Gray)),
                    Span::raw(value.to_owned()),
                ]));
            } else if !line.is_empty() {
                lines.push(Line::raw(line.to_owned()));
            }
        }
        return Text::from(lines);
    }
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
                    format!("\n{line}"),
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct PurchaseDetailRow {
    line_id: String,
    component: String,
    company_part: String,
    substitute: String,
    required: String,
    available: String,
    missing: String,
    received: String,
    reason: String,
}

fn is_purchase_list_detail(detail: &str) -> bool {
    detail.lines().any(|line| line.starts_with("list="))
        && detail.lines().any(|line| line.starts_with("component="))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BomDetailRow {
    line_id: String,
    reference: String,
    component: String,
    company_part: String,
    substitute: String,
    description: String,
    quantity: String,
    dnp: String,
    loss: String,
}

fn is_bom_detail(detail: &str) -> bool {
    detail.lines().any(|line| line.starts_with("bom_line="))
}

fn bom_detail_rows(detail: &str) -> Vec<BomDetailRow> {
    detail
        .lines()
        .filter_map(|line| {
            let cells = line.split('\t').collect::<Vec<_>>();
            if cells.len() < 9 || !cells.first()?.starts_with("bom_line=") {
                return None;
            }
            Some(BomDetailRow {
                line_id: cells[0].strip_prefix("bom_line=")?.to_owned(),
                reference: cells[1].to_owned(),
                component: cells[2].to_owned(),
                company_part: if cells[3].is_empty() {
                    "-".to_owned()
                } else {
                    cells[3].to_owned()
                },
                substitute: if cells[4].is_empty() {
                    "-".to_owned()
                } else {
                    cells[4].to_owned()
                },
                description: cells[5].to_owned(),
                quantity: cells[6].to_owned(),
                dnp: cells[7].to_owned(),
                loss: cells[8].to_owned(),
            })
        })
        .collect()
}

fn purchase_list_detail_rows(detail: &str) -> Vec<PurchaseDetailRow> {
    let mut blocks = Vec::<Vec<&str>>::new();
    let mut current = Vec::new();
    for line in detail.lines() {
        if line.starts_with("line=") && !current.is_empty() {
            blocks.push(std::mem::take(&mut current));
        }
        if line.starts_with("line=")
            || line.starts_with("component=")
            || line.starts_with("company_part=")
            || line.starts_with("substitute=")
            || line.starts_with("required=")
            || line.starts_with("available=")
            || line.starts_with("missing=")
            || line.starts_with("received=")
            || line.starts_with("reason=")
        {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    blocks
        .into_iter()
        .map(|block| PurchaseDetailRow {
            line_id: purchase_detail_value(&block, "line="),
            component: purchase_detail_value(&block, "component="),
            company_part: purchase_detail_value(&block, "company_part="),
            substitute: purchase_detail_value(&block, "substitute="),
            required: purchase_detail_value(&block, "required="),
            available: purchase_detail_value(&block, "available="),
            missing: purchase_detail_value(&block, "missing="),
            received: purchase_detail_value(&block, "received="),
            reason: purchase_detail_value(&block, "reason="),
        })
        .collect()
}

fn purchase_detail_value(lines: &[&str], prefix: &str) -> String {
    lines
        .iter()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap_or("-")
        .to_owned()
}

fn purchase_list_detail_text(detail: &str) -> Text<'static> {
    let mut lines = Vec::new();
    for line in detail.lines().take_while(|line| !line.starts_with("line=")) {
        if !line.is_empty() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            lines.push(Line::from(vec![
                Span::styled(format!("{key:<12}  =  "), Style::default().fg(Color::Gray)),
                Span::raw(value.to_owned()),
            ]));
        }
    }
    let rows = purchase_list_detail_rows(detail);
    if !rows.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<18}", "Component"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" | {:<18}", "Company part"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" | {:>8}", "Required"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" | {:>9}", "Available"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" | {:>7}", "Missing"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" | {:>8}", "Received"),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " | Reason",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    for row in rows {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<18}", fixed_bom_text(&row.component, 18)),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(" | {:<18}", fixed_bom_text(&row.company_part, 18))),
            Span::raw(format!(" | {:<18}", fixed_bom_text(&row.substitute, 18))),
            Span::raw(format!(" | {:>8}", row.required)),
            Span::raw(format!(" | {:>9}", row.available)),
            Span::raw(format!(" | {:>7}", row.missing)),
            Span::raw(format!(" | {:>8}", row.received)),
            Span::raw(format!(" | {}", row.reason)),
        ]));
    }

    Text::from(lines)
}

fn render_purchase_list_detail_table(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    detail: &str,
    selected_row: usize,
    pt: bool,
) {
    let rows = purchase_list_detail_rows(detail);
    let list_id = detail
        .lines()
        .find_map(|line| line.strip_prefix("list="))
        .unwrap_or("-");
    let state = detail
        .lines()
        .find_map(|line| line.strip_prefix("state="))
        .unwrap_or("-");
    let table_rows = rows.iter().map(|row| {
        Row::new([
            Cell::from(fixed_bom_text(&row.component, 24)),
            Cell::from(fixed_bom_text(&row.company_part, 18)),
            Cell::from(fixed_bom_text(&row.substitute, 18)),
            Cell::from(row.required.clone()),
            Cell::from(row.available.clone()),
            Cell::from(row.missing.clone()),
            Cell::from(row.received.clone()),
            Cell::from(fixed_bom_text(&row.reason, 24)),
        ])
    });
    let headers = if pt {
        [
            "Componente",
            "Company Part Number",
            "Substituto",
            "Necessário",
            "Disponível",
            "Faltante",
            "Recebido",
            "Motivo",
        ]
    } else {
        [
            "Component",
            "Company Part Number",
            "Substitute",
            "Required",
            "Available",
            "Missing",
            "Received",
            "Reason",
        ]
    };
    let widths = [
        Constraint::Percentage(18),
        Constraint::Percentage(15),
        Constraint::Percentage(15),
        Constraint::Percentage(10),
        Constraint::Percentage(10),
        Constraint::Percentage(10),
        Constraint::Percentage(10),
        Constraint::Percentage(12),
    ];
    let table = Table::new(table_rows, widths)
        .header(Row::new(headers).style(Style::default().add_modifier(Modifier::BOLD)))
        .column_spacing(1)
        .row_highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .block(Block::default().borders(Borders::ALL).title(format!(
            "{} {} ({})",
            if pt {
                "Lista de compras"
            } else {
                "Purchase list"
            },
            list_id,
            state
        )));
    let mut table_state = TableState::default();
    if !rows.is_empty() {
        table_state.select(Some(selected_row.min(rows.len() - 1)));
    }
    frame.render_stateful_widget(table, area, &mut table_state);
}

fn render_bom_detail_table(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    detail: &str,
    selected_row: usize,
    pt: bool,
) {
    let rows = bom_detail_rows(detail);
    let board = detail
        .lines()
        .find_map(|line| line.strip_prefix("board="))
        .unwrap_or("-");
    let revision = detail
        .lines()
        .find_map(|line| line.strip_prefix("revision="))
        .unwrap_or("-");
    let table_rows = rows.iter().map(|row| {
        Row::new([
            Cell::from(row.line_id.clone()),
            Cell::from(fixed_bom_text(&row.reference, 12)),
            Cell::from(fixed_bom_text(&row.component, 22)),
            Cell::from(fixed_bom_text(&row.company_part, 18)),
            Cell::from(fixed_bom_text(&row.substitute, 22)),
            Cell::from(fixed_bom_text(&row.description, 24)),
            Cell::from(row.quantity.clone()),
            Cell::from(row.dnp.clone()),
            Cell::from(row.loss.clone()),
        ])
    });
    let headers = if pt {
        [
            "Linha",
            "Referência",
            "Componente",
            "Código interno",
            "Substituto",
            "Descrição",
            "Qtd.",
            "DNP",
            "Perda",
        ]
    } else {
        [
            "Line",
            "Reference",
            "Component",
            "Company part",
            "Substitute",
            "Description",
            "Qty.",
            "DNP",
            "Loss",
        ]
    };
    let widths = [
        Constraint::Percentage(7),
        Constraint::Percentage(11),
        Constraint::Percentage(17),
        Constraint::Percentage(15),
        Constraint::Percentage(18),
        Constraint::Percentage(20),
        Constraint::Percentage(8),
        Constraint::Percentage(7),
        Constraint::Percentage(10),
    ];
    let table = Table::new(table_rows, widths)
        .header(Row::new(headers).style(Style::default().add_modifier(Modifier::BOLD)))
        .column_spacing(1)
        .row_highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .block(Block::default().borders(Borders::ALL).title(format!(
            "{} {}/{}",
            if pt {
                "Conteúdo da BOM"
            } else {
                "BOM contents"
            },
            board,
            revision
        )));
    let mut table_state = TableState::default();
    if !rows.is_empty() {
        table_state.select(Some(selected_row.min(rows.len() - 1)));
    }
    frame.render_stateful_widget(table, area, &mut table_state);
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
        .filter(|(_, line)| !line.trim().is_empty())
        .filter(|(index, line)| {
            !(skip_header
                && *index == 0
                && (line.starts_with("part\t")
                    || line.starts_with("order\t")
                    || line.starts_with("list\t")))
        })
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
            let mut row = Row::new(cells);
            if line.contains("purchase_list=") && !line.contains("purchase_list=0") {
                row = row.style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD));
            }
            row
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
            let linked = raw
                .lines()
                .filter(|line| !line.trim().is_empty())
                .nth(index)
                .is_some_and(|line| {
                    line.contains("purchase_list=") && !line.contains("purchase_list=0")
                });
            row.style(if linked {
                Style::default()
                    .fg(Color::Red)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            })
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
    let mut lines = raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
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
    let value = [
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
    .map_or_else(|| value.to_owned(), str::to_owned);
    if let Some((whole, fraction)) = value.split_once('.')
        && fraction.chars().all(|character| character == '0')
        && whole.parse::<i128>().is_ok()
    {
        return whole.to_owned();
    }
    value
}

fn selected_line<'a>(raw: &'a str, row_index: usize, filter: &str) -> Option<&'a str> {
    let filter = filter.to_lowercase();
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .filter(|line| {
            !line.starts_with("order\t")
                && !line.starts_with("part\t")
                && !line.starts_with("list\t")
        })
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
    let line = selected_line(raw, row_index, filter)?;
    let columns = line.split('\t').collect::<Vec<_>>();
    columns
        .iter()
        .find_map(|column| column.strip_prefix("list="))
        .map(str::to_owned)
        .or_else(|| {
            columns
                .first()
                .and_then(|column| column.strip_prefix("purchase:"))
                .map(str::to_owned)
        })
        .or_else(|| {
            (columns.get(1) == Some(&"receipt"))
                .then(|| columns.last().copied())
                .flatten()
                .filter(|value| *value != "-")
                .map(str::to_owned)
        })
}

fn selected_movement(
    raw: &str,
    row_index: usize,
    filter: &str,
) -> Option<(String, String, String, String)> {
    let columns = selected_line(raw, row_index, filter)?
        .split('\t')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Some((
        columns.first()?.clone(),
        columns.get(1)?.clone(),
        columns.get(6)?.clone(),
        columns.get(8).cloned().unwrap_or_else(|| "-".to_owned()),
    ))
}

fn selected_build_order_id(raw: &str, row_index: usize, filter: &str) -> Option<String> {
    selected_first_column(raw, row_index, filter)
}

fn selected_build_order_status(
    raw: &str,
    row_index: usize,
    filter: &str,
) -> Option<(String, String)> {
    let columns = selected_line(raw, row_index, filter)?
        .split('\t')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Some((columns.first()?.clone(), columns.get(3)?.clone()))
}

fn selected_build_board_revision(
    raw: &str,
    row_index: usize,
    filter: &str,
) -> Option<(String, String)> {
    let columns = selected_line(raw, row_index, filter)?
        .split('\t')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    Some((columns.get(1)?.clone(), columns.get(2)?.clone()))
}

fn visible_row_count(raw: &str, filter: &str, skip_header: bool) -> usize {
    let filter = filter.to_lowercase();
    raw.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .filter(|(index, line)| {
            !(skip_header
                && *index == 0
                && (line.starts_with("part\t")
                    || line.starts_with("order\t")
                    || line.starts_with("list\t")))
        })
        .filter(|(_, line)| !line.starts_with("No "))
        .filter(|(_, line)| filter.is_empty() || line.to_lowercase().contains(&filter))
        .count()
}

fn action_menu_text(language: Language, screen: Screen) -> String {
    let pt = matches!(language, Language::PortugueseBrazil);
    let text = match (screen, pt) {
        (Screen::Parts, true) => {
            "/ buscar, X importar CSV, a adicionar, d detalhes, E editar, l alias, g tag, x exportar CSV."
        }
        (Screen::Parts, false) => {
            "/ search, X import CSV, a add, d details, E edit, l alias, g tag, x export CSV."
        }
        (Screen::Stock, true) => {
            "/ buscar, rEceber, x exportar CSV, importar X, reTirar, Mover, Conferir saldos, Relatório de estoque."
        }
        (Screen::Stock, false) => {
            "/ search, rEceive, x export CSV, import X, isSue, Move, Check balances, Report stock."
        }
        (Screen::Boards, true) => {
            "Novo cadastro, Importar BOM CSV, importar BOM XML, Verificar, Relatório, Conteúdo, Lista de compras, mAnual, substituto."
        }
        (Screen::Boards, false) => {
            "New entry, Import BOM CSV, import BOM XML, Verify, Report, Contents, List purchases, mAnual, substitute."
        }
        (Screen::Builds, true) => {
            "pLanejar, pReparar, reserVar, consumir, Dano/perda, cAncelar, relaTório. Tab alterna compras; rEceber, moStrar e atUalizar compras."
        }
        (Screen::Builds, false) => {
            "pLan, pRepare, reserVe, consume, Damage/loss, cAncel, reporT. Tab switches purchases; rEceive, Show and UpDate purchases."
        }
        (Screen::Movement, true) => {
            "Adicionar chegada, Editar entrada, Deletar entrada, Visualizar lista."
        }
        (Screen::Movement, false) => {
            "Add receipt, Edit receipt, Delete receipt, View purchase list."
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
                Span::raw(" importar BOM CSV, "),
                shortcut("x"),
                Span::raw(" importar BOM XML, "),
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
                Span::raw(" import BOM CSV, "),
                shortcut("x"),
                Span::raw(" import BOM XML, "),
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
                shortcut("D"),
                Span::raw(" deletar, "),
                shortcut("X"),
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
                shortcut("D"),
                Span::raw(" delete, "),
                shortcut("X"),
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
        (Screen::Movement, true) => vec![Line::from(vec![
            shortcut("A"),
            Span::raw(" adicionar, "),
            shortcut("E"),
            Span::raw(" editar status, "),
            shortcut("V"),
            Span::raw(" visualizar componentes"),
        ])],
        (Screen::Movement, false) => vec![Line::from(vec![
            shortcut("A"),
            Span::raw(" add, "),
            shortcut("E"),
            Span::raw(" edit status, "),
            shortcut("V"),
            Span::raw(" view components"),
        ])],
    }
}

#[allow(clippy::too_many_lines)]
fn action_menu_lines(language: Language, screen: Screen) -> Vec<Line<'static>> {
    let pt = matches!(language, Language::PortugueseBrazil);
    match (screen, pt) {
        (Screen::Parts, true) => vec![action_line(&[
            ("/", "Buscar"),
            ("A", "Adicionar"),
            ("E", "Editar"),
            ("D", "Deletar"),
            ("V", "Visualizar"),
            ("X", "Importar CSV"),
            ("l", "Alias"),
            ("g", "Tag"),
            ("x", "Exportar CSV"),
        ])],
        (Screen::Parts, false) => vec![action_line(&[
            ("/", "Search"),
            ("A", "Add"),
            ("E", "Edit"),
            ("D", "Delete"),
            ("V", "View"),
            ("X", "Import CSV"),
            ("l", "Alias"),
            ("g", "Tag"),
            ("x", "Export CSV"),
        ])],
        (Screen::Stock, true) => vec![action_line(&[
            ("/", "Buscar"),
            ("A", "Adicionar"),
            ("E", "Editar"),
            ("D", "Deletar"),
            ("V", "Visualizar"),
            ("x", "Exportar CSV"),
            ("X", "Importar CSV/XML"),
        ])],
        (Screen::Stock, false) => vec![action_line(&[
            ("/", "Search"),
            ("A", "Add"),
            ("E", "Edit"),
            ("D", "Delete"),
            ("V", "View"),
            ("x", "Export CSV"),
            ("X", "Import CSV/XML"),
        ])],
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
    if matches!(wizard.kind, Some(WizardKind::BoardAddMenu)) {
        if matches!(screen, Screen::Movement) {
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
                if pt {
                    "Adicionar movimentação"
                } else {
                    "Add movement"
                },
                rows,
                if pt {
                    "↑↓ selecionar  Enter confirmar  Esc cancelar"
                } else {
                    "↑↓ select  Enter confirm  Esc cancel"
                }
            );
        }
        return if matches!(language, Language::PortugueseBrazil) {
            "Adicionar placa\n\nC Criar placa\nI Incluir BOM CSV\nX Incluir BOM XML\n\nC/I/X selecionar  Esc cancelar".to_owned()
        } else {
            "Add board\n\nC Create board\nI Include CSV BOM\nX Include XML BOM\n\nC/I/X select  Esc cancel".to_owned()
        };
    }
    if matches!(wizard.kind, Some(WizardKind::DeleteBoard)) {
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
            "{}\n\n{}: {}\n\n{}\n\n{}",
            if pt { "Excluir placa" } else { "Delete board" },
            if pt { "Placa" } else { "Board" },
            wizard.values.first().map_or("-", String::as_str),
            rows,
            if pt {
                "↑↓ selecionar  Enter confirmar  Esc cancelar"
            } else {
                "↑↓ select  Enter confirm  Esc cancel"
            }
        );
    }
    if matches!(wizard.kind, Some(WizardKind::UpdateBuildStatus)) {
        let current = wizard.values.get(1).map_or("-", String::as_str);
        let rows = wizard
            .options
            .iter()
            .enumerate()
            .map(|(index, status)| {
                let marker = if index == wizard.selected_option {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {status}")
            })
            .collect::<Vec<_>>()
            .join("\n");
        return format!(
            "{}\n\n{}: {}\n{}: {}\n\n{}\n\n{}",
            if matches!(screen, Screen::Movement) {
                if pt {
                    "Editar status da compra"
                } else {
                    "Edit purchase status"
                }
            } else if pt {
                "Editar status da montagem"
            } else {
                "Edit build status"
            },
            if matches!(screen, Screen::Movement) {
                if pt { "Lista" } else { "List" }
            } else if pt {
                "Ordem"
            } else {
                "Order"
            },
            wizard.values.first().map_or("-", String::as_str),
            if pt { "Status atual" } else { "Current status" },
            current,
            rows,
            if pt {
                "↑↓ selecionar status  Enter aplicar  Esc cancelar"
            } else {
                "↑↓ select status  Enter apply  Esc cancel"
            }
        );
    }
    if matches!(wizard.kind, Some(WizardKind::UpdatePurchaseLine)) {
        let fields = if pt {
            ["Componente", "Quantidade necessária", "Confirmar"]
        } else {
            ["Component", "Required quantity", "Confirm"]
        };
        if wizard.step == 0 {
            let rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    if index == 2 {
                        format!("{marker} {field}")
                    } else {
                        format!(
                            "{marker} {field}: {}",
                            wizard.values.get(index + 2).map_or("", String::as_str)
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                if pt {
                    "Editar componente da compra"
                } else {
                    "Edit purchase component"
                },
                rows,
                if pt {
                    "↑↓ selecionar  Enter editar/aplicar  Esc cancelar"
                } else {
                    "↑↓ select  Enter edit/apply  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n\n{}: {}",
            if pt {
                "Editar componente da compra"
            } else {
                "Edit purchase component"
            },
            fields[wizard.edit_field],
            wizard
                .values
                .get(wizard.edit_field + 2)
                .map_or("", String::as_str),
            if pt { "Novo valor" } else { "New value" },
            wizard.input
        );
    }
    if matches!(
        wizard.kind,
        Some(WizardKind::ImportBom | WizardKind::ImportBomXml)
    ) {
        let kind = wizard.kind.expect("BOM import kind");
        let fields: Vec<&str> = if matches!(kind, WizardKind::ImportBom) {
            if pt {
                vec!["Revisão", "Arquivo CSV", "Confirmar"]
            } else {
                vec!["Revision", "CSV file", "Confirm"]
            }
        } else if pt {
            vec!["Revisão", "Arquivo XML", "Confirmar"]
        } else {
            vec!["Revision", "XML file", "Confirm"]
        };
        if wizard.step == 0 {
            let rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    if index == 2 {
                        format!("{marker} {field}")
                    } else {
                        format!(
                            "{marker} {field}: {}",
                            wizard.values.get(index).map_or("", String::as_str)
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                wizard_title(kind, language),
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
            wizard_title(kind, language),
            if pt { "Campo" } else { "Field" },
            fields[wizard.edit_field],
            if pt { "Valor" } else { "Value" },
            wizard.input
        );
    }
    if matches!(
        wizard.kind,
        Some(WizardKind::ReceiveStock | WizardKind::IssueStock | WizardKind::MoveStock)
    ) {
        let kind = wizard.kind.expect("stock wizard kind");
        let fields = stock_field_labels(kind, language);
        if wizard.step == 2 {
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
                if pt {
                    "Selecionar componente"
                } else {
                    "Select component"
                },
                if rows.is_empty() {
                    if pt {
                        "Nenhum componente cadastrado."
                    } else {
                        "No components registered."
                    }
                    .to_owned()
                } else {
                    rows
                },
                if pt {
                    "↑↓ selecionar  Enter confirmar  Esc voltar"
                } else {
                    "↑↓ select  Enter confirm  Esc back"
                }
            );
        }
        if wizard.step == 0 {
            let mut rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    format!(
                        "{marker} {field}: {}",
                        wizard.values.get(index).map_or("", String::as_str)
                    )
                })
                .collect::<Vec<_>>();
            rows.push(format!(
                "{} {}",
                if wizard.edit_field == fields.len() {
                    ">"
                } else {
                    " "
                },
                if pt { "Confirmar" } else { "Confirm" }
            ));
            return format!(
                "{}\n\n{}\n\n{}",
                wizard_title(kind, language),
                rows.join("\n"),
                if pt {
                    "↑↓ selecionar campo  Enter editar  Esc cancelar"
                } else {
                    "↑↓ select field  Enter edit  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n{}\n\n{}",
            wizard_title(kind, language),
            if pt { "Campo" } else { "Field" },
            fields[wizard.edit_field],
            if pt { "Valor" } else { "Value" },
            wizard.input
        );
    }
    if matches!(
        wizard.kind,
        Some(WizardKind::CreateBoard | WizardKind::EditBoard)
    ) {
        let fields: Vec<&str> = if matches!(wizard.kind, Some(WizardKind::CreateBoard)) {
            if pt {
                vec!["Nome da placa", "Descrição (opcional)", "Confirmar"]
            } else {
                vec!["Board name", "Description (optional)", "Confirm"]
            }
        } else if pt {
            vec![
                "Nome da placa",
                "Revisão",
                "Descrição",
                "Arquivo fonte",
                "Confirmar",
            ]
        } else {
            vec![
                "Board name",
                "Revision",
                "Description",
                "Source file",
                "Confirm",
            ]
        };
        if wizard.step == 0 {
            let field_count = fields.len().saturating_sub(1);
            let rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    if index == field_count {
                        format!("{marker} {field}")
                    } else {
                        format!(
                            "{marker} {field}: {}",
                            wizard.values.get(index).map_or("", String::as_str)
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                wizard_title(wizard.kind.expect("board wizard kind"), language),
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
            wizard_title(wizard.kind.expect("board wizard kind"), language),
            if pt { "Campo" } else { "Field" },
            fields[wizard.edit_field],
            if pt { "Valor" } else { "Value" },
            wizard.input
        );
    }
    if matches!(
        wizard.kind,
        Some(
            WizardKind::PlanBuild
                | WizardKind::PrepareBuild
                | WizardKind::ReserveBuild
                | WizardKind::ConsumeBuild
                | WizardKind::RegisterLoss
                | WizardKind::PurchaseReceive
                | WizardKind::UpdatePurchaseLine
        )
    ) {
        let kind = wizard.kind.expect("build wizard kind");
        if matches!(kind, WizardKind::RegisterLoss | WizardKind::PurchaseReceive)
            && wizard.step == 2
        {
            let rows = wizard
                .options
                .iter()
                .enumerate()
                .map(|(index, component)| {
                    let marker = if index == wizard.selected_option {
                        ">"
                    } else {
                        " "
                    };
                    format!("{marker} {component}")
                })
                .collect::<Vec<_>>()
                .join("\n");
            return format!(
                "{}\n\n{}\n\n{}",
                if kind == WizardKind::RegisterLoss {
                    if pt {
                        "Selecionar componente da BOM"
                    } else {
                        "Select BOM component"
                    }
                } else if pt {
                    "Selecionar ordem de compra"
                } else {
                    "Select purchase order"
                },
                if rows.is_empty() {
                    if pt {
                        if kind == WizardKind::RegisterLoss {
                            "Nenhum componente disponível na BOM."
                        } else {
                            "Nenhuma ordem de compra disponível."
                        }
                    } else {
                        if kind == WizardKind::RegisterLoss {
                            "No components available in the BOM."
                        } else {
                            "No purchase orders available."
                        }
                    }
                    .to_owned()
                } else {
                    rows
                },
                if pt {
                    "↑↓ selecionar  Enter confirmar  Esc voltar"
                } else {
                    "↑↓ select  Enter confirm  Esc back"
                }
            );
        }
        if kind == WizardKind::PrepareBuild && wizard.step == 2 {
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
                if pt {
                    "Selecionar placa e revisão"
                } else {
                    "Select board and revision"
                },
                if rows.is_empty() {
                    if pt {
                        "Nenhuma placa cadastrada."
                    } else {
                        "No boards registered."
                    }
                    .to_owned()
                } else {
                    rows
                },
                if pt {
                    "↑↓ selecionar  Enter confirmar  Esc cancelar"
                } else {
                    "↑↓ select  Enter confirm  Esc cancel"
                }
            );
        }
        let fields = build_field_labels(kind, language);
        if wizard.step == 0 {
            let mut rows = fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let marker = if index == wizard.edit_field { ">" } else { " " };
                    format!(
                        "{marker} {field}: {}",
                        wizard.values.get(index).map_or("", String::as_str)
                    )
                })
                .collect::<Vec<_>>();
            rows.push(format!(
                "{} {}",
                if wizard.edit_field == fields.len() {
                    ">"
                } else {
                    " "
                },
                if pt { "Confirmar" } else { "Confirm" }
            ));
            return format!(
                "{}\n\n{}\n\n{}",
                wizard_title(kind, language),
                rows.join("\n"),
                if pt {
                    "↑↓ selecionar campo  Enter editar  Esc cancelar"
                } else {
                    "↑↓ select field  Enter edit  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n{}\n\n{}",
            wizard_title(kind, language),
            if pt { "Campo" } else { "Field" },
            fields[wizard.edit_field],
            if pt { "Valor" } else { "Value" },
            wizard.input
        );
    }
    if matches!(wizard.kind, Some(WizardKind::AddPart)) {
        let fields = add_part_field_labels(language);
        if wizard.step == 0 {
            let mut rows = fields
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
            let _ = write!(
                rows,
                "\n{} {}",
                if wizard.add_field == fields.len() {
                    ">"
                } else {
                    " "
                },
                if pt {
                    "Confirmar cadastro"
                } else {
                    "Confirm registration"
                }
            );
            return format!(
                "{}\n\n{}\n\n{}",
                if wizard.part_edit_form && pt {
                    "Editar componente"
                } else if wizard.part_edit_form {
                    "Edit component"
                } else if pt {
                    "Adicionar componente"
                } else {
                    "Add part"
                },
                rows,
                if pt {
                    "↑↓ selecionar campo  Enter editar/confirmar  Esc cancelar"
                } else {
                    "↑↓ select field  Enter edit/confirm  Esc cancel"
                }
            );
        }
        return format!(
            "{}\n\n{}: {}\n{}\n\n{}",
            if wizard.part_edit_form && pt {
                "Editar componente"
            } else if wizard.part_edit_form {
                "Edit component"
            } else if pt {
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
    if matches!(wizard.kind, Some(WizardKind::AddSubstitute)) {
        let contextual = wizard.values.first().is_some_and(|value| !value.is_empty());
        let (field, progress) = if contextual {
            (
                if wizard.step == 1 {
                    if pt {
                        "Componente substituto"
                    } else {
                        "Substitute part"
                    }
                } else if pt {
                    "Observação (opcional)"
                } else {
                    "Note (optional)"
                },
                format!("{}/2", wizard.step),
            )
        } else {
            (
                wizard.prompt(language),
                format!("{}/{}", wizard.step + 1, wizard.prompts()),
            )
        };
        return format!(
            "{}\n\n{} {progress}: {}\n{}: {}",
            if pt {
                "Adicionar substituto aprovado"
            } else {
                "Add approved substitute"
            },
            if pt { "Campo" } else { "Field" },
            field,
            if pt { "Valor" } else { "Value" },
            wizard.input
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

const fn stock_field_count(kind: WizardKind) -> usize {
    match kind {
        WizardKind::ReceiveStock | WizardKind::IssueStock | WizardKind::MoveStock => 4,
        _ => 0,
    }
}

const fn build_field_count(kind: WizardKind) -> usize {
    match kind {
        WizardKind::PrepareBuild
        | WizardKind::ReserveBuild
        | WizardKind::UpdatePurchaseLine
        | WizardKind::PlanBuild => 3,
        WizardKind::BomContents | WizardKind::ConsumeBuild => 2,
        WizardKind::RegisterLoss => 4,
        WizardKind::PurchaseReceive => 6,
        _ => 0,
    }
}

fn build_field_labels(kind: WizardKind, language: Language) -> Vec<&'static str> {
    let pt = matches!(language, Language::PortugueseBrazil);
    match kind {
        WizardKind::UpdateBuildStatus => {
            vec!["Status"]
        }
        WizardKind::PlanBuild | WizardKind::PrepareBuild | WizardKind::ReserveBuild => {
            if pt {
                vec!["Placa", "Revisão", "Quantidade"]
            } else {
                vec!["Board", "Revision", "Quantity"]
            }
        }
        WizardKind::ConsumeBuild => {
            if pt {
                vec!["ID da ordem", "Quantidade"]
            } else {
                vec!["Order ID", "Quantity"]
            }
        }
        WizardKind::RegisterLoss => {
            if pt {
                vec!["ID da ordem", "Componente", "Quantidade", "Motivo"]
            } else {
                vec!["Order ID", "Part", "Quantity", "Reason"]
            }
        }
        WizardKind::PurchaseReceive => {
            if pt {
                vec![
                    "ID da lista",
                    "Componente",
                    "Quantidade",
                    "Local",
                    "Lote (opcional)",
                    "Custo unitário (opcional)",
                ]
            } else {
                vec![
                    "List ID",
                    "Part",
                    "Quantity",
                    "Location",
                    "Lot (optional)",
                    "Unit cost (optional)",
                ]
            }
        }
        WizardKind::UpdatePurchaseLine => {
            if pt {
                vec!["ID da lista", "ID da linha", "Quantidade necessária"]
            } else {
                vec!["List ID", "Line ID", "Required quantity"]
            }
        }
        _ => Vec::new(),
    }
}

fn stock_field_labels(kind: WizardKind, language: Language) -> [&'static str; 4] {
    let pt = matches!(language, Language::PortugueseBrazil);
    match kind {
        WizardKind::ReceiveStock => {
            if pt {
                ["Componente", "Quantidade", "Local", "Lote (opcional)"]
            } else {
                ["Part", "Quantity", "Location", "Lot (optional)"]
            }
        }
        WizardKind::IssueStock => {
            if pt {
                ["Componente", "Quantidade", "Local", "Motivo"]
            } else {
                ["Part", "Quantity", "Location", "Reason"]
            }
        }
        WizardKind::MoveStock => {
            if pt {
                ["Componente", "Quantidade", "Origem", "Destino"]
            } else {
                ["Part", "Quantity", "From", "To"]
            }
        }
        _ => ["", "", "", ""],
    }
}

fn add_part_field_labels(language: Language) -> [&'static str; 21] {
    if matches!(language, Language::PortugueseBrazil) {
        [
            "Número da peça",
            "Código interno",
            "Fabricante",
            "MPN",
            "Descrição",
            "Categoria (opcional)",
            "Valor (opcional)",
            "Unidade (opcional)",
            "Footprint (opcional)",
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
            "Value (optional)",
            "Unit (optional)",
            "Footprint (optional)",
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
        EditAction::AliasValue { value, .. } => format!("Alias: {value}"),
        EditAction::AliasKind { kind, .. } => format!("Tipo do alias: {kind}"),
        EditAction::TagValue { tag, .. } => format!("Tag: {tag}"),
        EditAction::ParameterName { name, .. } => format!("Nome do parâmetro: {name}"),
        EditAction::ParameterValue { value, .. } => format!("Valor do parâmetro: {value}"),
        EditAction::ParameterUnit { unit, .. } => format!("Unidade do parâmetro: {unit}"),
        EditAction::ParameterTolerance { tolerance, .. } => {
            format!("Tolerância do parâmetro: {tolerance}")
        }
        EditAction::ReferenceType { kind, .. } => format!("Tipo da referência: {kind}"),
        EditAction::ReferenceTitle { title, .. } => format!("Título da referência: {title}"),
        EditAction::ReferenceUrl { url, .. } => format!("URL da referência: {url}"),
        EditAction::ReferenceLocalPath { local_path, .. } => {
            format!("Arquivo local da referência: {local_path}")
        }
        EditAction::ReferenceDescription { description, .. } => {
            format!("Descrição da referência: {description}")
        }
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

fn edit_action_value(action: &EditAction) -> Option<String> {
    match action {
        EditAction::AliasValue { value, .. }
        | EditAction::AliasKind { kind: value, .. }
        | EditAction::TagValue { tag: value, .. }
        | EditAction::ParameterValue { value, .. } => Some(value.clone()),
        EditAction::ParameterName { name, .. } => Some(name.clone()),
        EditAction::ParameterUnit { unit, .. } => Some(unit.clone()),
        EditAction::ParameterTolerance { tolerance, .. } => Some(tolerance.clone()),
        EditAction::ReferenceType { kind, .. } => Some(kind.clone()),
        EditAction::ReferenceTitle { title, .. } => Some(title.clone()),
        EditAction::ReferenceUrl { url, .. } => Some(url.clone()),
        EditAction::ReferenceLocalPath { local_path, .. } => Some(local_path.clone()),
        EditAction::ReferenceDescription { description, .. } => Some(description.clone()),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
fn edit_action_update_tokens(action: EditAction, value: &str) -> Option<Vec<String>> {
    match action {
        EditAction::AliasValue { id, part, kind, .. } => Some(wizard_tokens(
            WizardKind::UpdateAlias,
            &[id, part, value.to_owned(), kind],
        )),
        EditAction::AliasKind {
            id,
            part,
            value: alias,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateAlias,
            &[id, part, alias, value.to_owned()],
        )),
        EditAction::TagValue { part, tag } => Some(wizard_tokens(
            WizardKind::UpdateTag,
            &[part, tag, value.to_owned()],
        )),
        EditAction::ParameterName {
            id,
            part,
            value: old_value,
            unit,
            tolerance,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateParameter,
            &[id, part, value.to_owned(), old_value, unit, tolerance],
        )),
        EditAction::ParameterValue {
            id,
            part,
            name,
            unit,
            tolerance,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateParameter,
            &[id, part, name, value.to_owned(), unit, tolerance],
        )),
        EditAction::ParameterUnit {
            id,
            part,
            name,
            value: old_value,
            tolerance,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateParameter,
            &[id, part, name, old_value, value.to_owned(), tolerance],
        )),
        EditAction::ParameterTolerance {
            id,
            part,
            name,
            value: old_value,
            unit,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateParameter,
            &[id, part, name, old_value, unit, value.to_owned()],
        )),
        EditAction::ReferenceType {
            id,
            part,
            title,
            url,
            local_path,
            description,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateReference,
            &[
                id,
                part,
                value.to_owned(),
                title,
                url,
                local_path,
                description,
            ],
        )),
        EditAction::ReferenceTitle {
            id,
            part,
            kind,
            url,
            local_path,
            description,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateReference,
            &[
                id,
                part,
                kind,
                value.to_owned(),
                url,
                local_path,
                description,
            ],
        )),
        EditAction::ReferenceUrl {
            id,
            part,
            kind,
            title,
            local_path,
            description,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateReference,
            &[
                id,
                part,
                kind,
                title,
                value.to_owned(),
                local_path,
                description,
            ],
        )),
        EditAction::ReferenceLocalPath {
            id,
            part,
            kind,
            title,
            url,
            description,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateReference,
            &[id, part, kind, title, url, value.to_owned(), description],
        )),
        EditAction::ReferenceDescription {
            id,
            part,
            kind,
            title,
            url,
            local_path,
            ..
        } => Some(wizard_tokens(
            WizardKind::UpdateReference,
            &[id, part, kind, title, url, local_path, value.to_owned()],
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
fn wizard_title(kind: WizardKind, language: Language) -> &'static str {
    let pt = matches!(language, Language::PortugueseBrazil);
    match kind {
        WizardKind::UpdateBuildStatus => {
            if pt {
                "Alterar status da montagem"
            } else {
                "Update build status"
            }
        }
        WizardKind::BoardAddMenu => {
            if pt {
                "Adicionar placa"
            } else {
                "Add board"
            }
        }
        WizardKind::DeleteBoard => {
            if pt {
                "Excluir placa"
            } else {
                "Delete board"
            }
        }
        WizardKind::ReceiveStock => {
            if pt {
                "Receber estoque"
            } else {
                "Receive stock"
            }
        }
        WizardKind::ImportStock => {
            if pt {
                "Importar estoque"
            } else {
                "Import stock"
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
        WizardKind::EditBoard => {
            if pt {
                "Editar placa"
            } else {
                "Edit board"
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
        WizardKind::ExportComponentsCsv => {
            if pt {
                "Exportar componentes em CSV"
            } else {
                "Export components as CSV"
            }
        }
        WizardKind::ImportPartsCsv => {
            if pt {
                "Importar componentes em CSV"
            } else {
                "Import components from CSV"
            }
        }
        WizardKind::ExportStockCsv => {
            if pt {
                "Exportar estoque em CSV"
            } else {
                "Export stock as CSV"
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
        WizardKind::ImportStock => vec![
            "stock-import".to_owned(),
            "--file".to_owned(),
            values[0].clone(),
        ],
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
            "--quantity".to_owned(),
            values[2].clone(),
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
            if values.len() > 6 && !values[6].is_empty() {
                tokens.extend(["--value".to_owned(), values[6].clone()]);
            }
            if values.len() > 7 && !values[7].is_empty() {
                tokens.extend(["--unit".to_owned(), values[7].clone()]);
            }
            if values.len() > 8 && !values[8].is_empty() {
                tokens.extend(["--footprint".to_owned(), values[8].clone()]);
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
        WizardKind::UpdateBuildStatus | WizardKind::EditBoard | WizardKind::BoardAddMenu => {
            Vec::new()
        }
        WizardKind::ImportBom => vec![
            "bom".to_owned(),
            "import".to_owned(),
            "--revision".to_owned(),
            values[0].clone(),
            "--file".to_owned(),
            values[1].clone(),
        ],
        WizardKind::ImportBomXml => vec![
            "bom".to_owned(),
            "import-xml".to_owned(),
            "--revision".to_owned(),
            values[0].clone(),
            "--file".to_owned(),
            values[1].clone(),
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
            if values[0].trim().is_empty() {
                let mut tokens = vec![
                    "stock-in".to_owned(),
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
                return tokens;
            }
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
            let identifier = values.get(19).cloned().unwrap_or_else(|| values[0].clone());
            let mut tokens = vec![
                "part-update".to_owned(),
                "--part".to_owned(),
                identifier,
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
            if values.len() > 18 && !values[18].is_empty() {
                tokens.extend(["--footprint".to_owned(), values[18].clone()]);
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
        WizardKind::ExportComponentsCsv => vec![
            "export".to_owned(),
            "--format".to_owned(),
            "csv".to_owned(),
            "--output".to_owned(),
            values[0].clone(),
        ],
        WizardKind::ImportPartsCsv => vec![
            "part-import".to_owned(),
            "--file".to_owned(),
            values[0].clone(),
        ],
        WizardKind::ExportStockCsv => vec![
            "export".to_owned(),
            "--format".to_owned(),
            "stock-csv".to_owned(),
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
        WizardKind::DeleteBoard => Vec::new(),
    }
}

fn token_option(tokens: &[String], option: &str) -> Option<String> {
    tokens
        .iter()
        .position(|token| token == option)
        .and_then(|index| tokens.get(index + 1))
        .cloned()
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
    use std::path::PathBuf;

    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Modifier};

    use super::{App, Language, Screen, WizardKind};

    #[test]
    fn selected_build_opens_its_board_bom() {
        let raw = "1\tcontroller\tA\tplanned\t10\t0\t0\t0\tpurchase_list=1\t0";
        assert_eq!(
            super::selected_build_board_revision(raw, 0, ""),
            Some(("controller".to_owned(), "A".to_owned()))
        );
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::BomContents,
                &["controller".to_owned(), "A".to_owned()],
            ),
            vec![
                "bom",
                "contents",
                "--board",
                "controller",
                "--revision",
                "A"
            ]
        );
    }

    #[test]
    fn detail_text_tabbed_lines_start_below_panel_title() {
        let text = super::detail_text(
            "movement=receipt\nquantity=2\nsource=-\ndestination=Drawer\nreason=manual\ncreated_at=2026",
        );
        assert!(text.lines.len() >= 6);
    }

    #[test]
    fn purchase_list_details_render_as_component_rows() {
        let text = super::detail_text(
            "list=7\nstate=waiting\n\ncomponent=LM7805\ncompany_part=CMP-7805\nsubstitute=CMP-7805-ALT\nrequired=2\navailable=0\nmissing=2\nreceived=0\nreason=build",
        );
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains("Required"))
        );
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains("LM7805"))
        );
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains("CMP-7805-ALT"))
        );
    }

    #[test]
    fn purchase_list_table_renders_substitute_column() {
        let mut app = App::new(PathBuf::from("."), Language::PortugueseBrazil);
        app.screen = Screen::Movement;
        app.detail = Some(
            "list=1\nstate=waiting\n\nline=10\ncomponent=LTST-C191KSKT\ncompany_part=-\nsubstitute=T-LED-006\nrequired=4\navailable=0\nmissing=4\nreceived=0\nreason=shortage"
                .to_owned(),
        );
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("test terminal should initialize");
        terminal
            .draw(|frame| super::draw(frame, &app))
            .expect("purchase table should render");
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("Substituto"), "{rendered}");
        assert!(rendered.contains("T-LED-006"), "{rendered}");
    }

    #[test]
    fn editing_purchase_detail_replaces_detail_with_wizard() {
        let mut app = App::new(PathBuf::from("."), Language::English);
        app.screen = Screen::Movement;
        app.detail = Some(
            "list=7\nstate=waiting\n\nline=11\ncomponent=LM7805\nrequired=2\navailable=0\nmissing=2\nreceived=0\nreason=build"
                .to_owned(),
        );

        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert!(app.detail.is_none());
        assert_eq!(
            app.wizard.as_ref().and_then(|wizard| wizard.kind),
            Some(WizardKind::UpdatePurchaseLine)
        );
    }

    #[test]
    fn bom_detail_selects_line_for_substitute_wizard() {
        let mut app = App::new(PathBuf::from("."), Language::English);
        app.screen = Screen::Boards;
        app.detail = Some(
            "board=controller\nrevision=A\n\nbom lines\n\
bom_line=42\tR1\tLM7805\tCMP-0001\t-\tRegulator\t1\tfalse\t0"
                .to_owned(),
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));

        assert!(app.detail.is_none());
        let wizard = app.wizard.as_ref().expect("substitute wizard should open");
        assert_eq!(wizard.kind, Some(WizardKind::AddSubstitute));
        assert_eq!(wizard.values.first(), Some(&"42".to_owned()));
        assert_eq!(wizard.step, 1);
        assert!(
            super::wizard_display(wizard, Language::English, Screen::Boards)
                .contains("Substitute part")
        );
        assert!(
            !super::wizard_display(wizard, Language::English, Screen::Boards)
                .contains("BOM line ID")
        );
    }

    #[test]
    fn adding_substitute_restores_selected_bom_row() {
        let data_dir = std::env::temp_dir().join(format!(
            "partnest-tui-substitute-row-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.distributor_lookup = false;
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command(
            "add-part --part-number PART-ALT --company-part-number CMP-ALT \
             --manufacturer TI --manufacturer-part-number LM7805-ALT --description Alternate",
        );
        app.execute_command("board create --name controller");
        let path = data_dir.join("controller.csv");
        std::fs::write(
            &path,
            "Reference,Quantity,MPN,Description\nU1,1,LM7805,Regulator\nU2,1,LM7805,Regulator\n",
        )
        .expect("fixture should be written");
        app.execute_command(&format!(
            "bom import --board controller --revision A --file {}",
            path.display()
        ));
        app.screen = Screen::Boards;
        app.execute_tokens(vec![
            "bom".to_owned(),
            "contents".to_owned(),
            "--board".to_owned(),
            "controller".to_owned(),
            "--revision".to_owned(),
            "A".to_owned(),
        ]);
        app.detail_selected_row = 1;
        app.bom_return_context = Some(("controller".to_owned(), "A".to_owned(), 1));

        app.execute_tokens(vec![
            "bom".to_owned(),
            "substitute-add".to_owned(),
            "--line".to_owned(),
            "2".to_owned(),
            "--part".to_owned(),
            "LM7805-ALT".to_owned(),
            "--note".to_owned(),
            "alternate".to_owned(),
        ]);

        assert_eq!(app.detail_selected_row, 1);
        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("CMP-ALT")),
            "{:?}",
            app.detail
        );
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn bom_detail_rows_include_company_part_number() {
        let rows = super::bom_detail_rows(
            "board=controller\nrevision=A\n\nbom lines\n\
bom_line=42\tR1\tLM7805\tCMP-0001\t-\tRegulator\t1\tfalse\t0",
        );

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].line_id, "42");
        assert_eq!(rows[0].company_part, "CMP-0001");
    }

    #[test]
    fn display_cell_keeps_currency_decimal_and_normalizes_counts() {
        assert_eq!(super::display_cell("1.000"), "1");
        assert_eq!(super::display_cell("0.50"), "0.50");
    }

    #[test]
    fn bom_component_and_description_have_fixed_width() {
        assert_eq!(super::fixed_bom_text("LM7805", 18), "LM7805");
        assert_eq!(
            super::fixed_bom_text("Descricao extremamente longa do componente", 32)
                .chars()
                .count(),
            32
        );
    }

    #[test]
    fn bom_details_render_with_aligned_columns() {
        let text = super::detail_text(
            "board=controller\nrevision=A\n\nbom lines\nR1\tLM7805\tRegulator\t1.000\tfalse\t0.000",
        );
        let header = text.lines.iter().find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("Referência"))
        });
        assert!(header.is_some());
        let header_width = header
            .and_then(|line| line.spans.first())
            .map_or(0, |span| span.content.chars().count());
        assert_eq!(header_width, 14);
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains("Referência"))
        );
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains("LM7805"))
        );
        assert!(
            text.lines
                .iter()
                .flat_map(|line| line.spans.iter())
                .any(|span| span.content.contains(" | "))
        );
    }

    #[test]
    fn sorts_table_rows_by_clicked_column() {
        let mut raw = "B\t20\tblue\nA\t10\tred\nC\t30\tgreen".to_owned();
        super::sort_raw_lines(&mut raw, 1, false);
        assert_eq!(raw, "A\t10\tred\nB\t20\tblue\nC\t30\tgreen");
        super::sort_raw_lines(&mut raw, 1, true);
        assert_eq!(raw, "C\t30\tgreen\nB\t20\tblue\nA\t10\tred");
    }

    #[test]
    fn build_header_is_not_a_selectable_row() {
        let raw = "order\tboard\trevision\tstatus\tplanned\tconsumed\tinstalled\tlost\testimated_cost\n1\tcontroller\tA\tplanned\t10\t0\t0\t0\t0";
        assert_eq!(super::visible_row_count(raw, "", true), 1);
        assert_eq!(
            super::selected_line(raw, 0, "").map(str::to_owned),
            Some("1\tcontroller\tA\tplanned\t10\t0\t0\t0\t0".to_owned())
        );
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
    fn allows_q_in_stock_import_file_path() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::English);
        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)));
        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE)));
        assert_eq!(
            app.wizard.as_ref().and_then(|wizard| wizard.kind),
            Some(super::WizardKind::ImportStock)
        );
        assert!(
            app.wizard
                .as_ref()
                .is_some_and(|wizard| wizard.values.is_empty())
        );

        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)));
        assert_eq!(
            app.wizard.as_ref().map(|wizard| wizard.input.as_str()),
            Some("q")
        );
    }

    #[test]
    fn stock_import_uses_the_entered_file_path() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-stock-import-{}", std::process::id()));
        let file = data_dir.join("stock.csv");
        let _ = std::fs::remove_dir_all(&data_dir);
        std::fs::create_dir_all(&data_dir).expect("temporary directory should be created");
        std::fs::write(&file, "part_number,quantity,location\n").expect("CSV should be written");

        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));
        for character in file.to_string_lossy().chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert!(
            app.status.contains("stock import contains no rows"),
            "{}",
            app.status
        );
        std::fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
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
                column: 14,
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
    fn mouse_clicks_component_search_action() {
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
        assert_eq!(app.search_line, Some(String::new()));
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
    fn shows_part_alias_and_tag_actions() {
        let line =
            super::action_menu_lines(super::Language::PortugueseBrazil, super::Screen::Parts)
                .into_iter()
                .next()
                .expect("parts action line should exist");
        let rendered = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert!(rendered.contains("Alias"));
        assert!(rendered.contains("Tag"));
        assert!(rendered.contains("Importar CSV"));
        assert!(rendered.contains("Exportar CSV"));
    }

    #[test]
    fn shows_stock_import_action_at_the_top() {
        let line =
            super::action_menu_lines(super::Language::PortugueseBrazil, super::Screen::Stock)
                .into_iter()
                .next()
                .expect("stock action line should exist");
        let rendered = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert!(rendered.contains("Buscar"));
        assert!(rendered.contains("Exportar CSV"));
        assert!(rendered.contains("Importar CSV/XML"));
    }

    #[test]
    fn searches_stock_from_the_current_tab() {
        let mut app = App::new("/tmp/partnest-test".into(), Language::PortugueseBrazil);
        app.screen = super::Screen::Stock;
        app.stock = "Componente\tLocal\tDisponível\nR1\tGaveta A\t2\nC1\tGaveta B\t4".to_owned();

        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE)));
        for character in "gaveta b".chars() {
            assert!(!app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE,)));
        }
        assert!(!app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));

        assert_eq!(app.filter, "gaveta b");
        assert_eq!(app.current_row_count(), 1);
        assert_eq!(app.selected_row, 0);

        assert!(!app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE)));
        assert_eq!(app.search_line.as_deref(), Some(""));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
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
            super::wizard_tokens(
                super::WizardKind::PurchaseReceive,
                &[
                    String::new(),
                    "PART-1".to_owned(),
                    "2".to_owned(),
                    "Drawer".to_owned(),
                    "LOT-1".to_owned(),
                    "0.25".to_owned(),
                ],
            ),
            vec![
                "stock-in",
                "--part",
                "PART-1",
                "--quantity",
                "2",
                "--location",
                "Drawer",
                "--lot",
                "LOT-1",
                "--unit-cost",
                "0.25",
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
                super::WizardKind::ExportComponentsCsv,
                &["components.csv".to_owned()]
            ),
            vec!["export", "--format", "csv", "--output", "components.csv"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(
                super::WizardKind::ImportPartsCsv,
                &["components.csv".to_owned()]
            ),
            vec!["part-import", "--file", "components.csv"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(super::WizardKind::ExportStockCsv, &["stock.csv".to_owned()]),
            vec!["export", "--format", "stock-csv", "--output", "stock.csv"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            super::wizard_tokens(super::WizardKind::ImportStock, &["stock.csv".to_owned()]),
            vec!["stock-import", "--file", "stock.csv"]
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
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Down));
        for value in ["2", "Drawer", ""] {
            app.handle_key(key(KeyCode::Enter));
            for character in value.chars() {
                app.handle_key(key(KeyCode::Char(character)));
            }
            app.handle_key(key(KeyCode::Enter));
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(app.status.contains("Added 2.000 units"));
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn stock_component_field_opens_component_table() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-stock-picker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("stock form should open");
        assert_eq!(wizard.step, 2);
        assert_eq!(wizard.option_values, vec!["PART-1".to_owned()]);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("stock form should remain open");
        assert_eq!(wizard.step, 0);
        assert_eq!(wizard.values[0], "PART-1");
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn build_commands_use_navigable_fields() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-build-actions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("build add form should open");
        assert_eq!(wizard.kind, Some(super::WizardKind::PrepareBuild));
        assert_eq!(wizard.values.len(), 3);
        assert_eq!(wizard.step, 2);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        app.handle_key(KeyEvent::new(KeyCode::Char('E'), KeyModifiers::NONE));
        let wizard = app.wizard.as_ref();
        if let Some(wizard) = wizard {
            assert_eq!(wizard.kind, Some(super::WizardKind::UpdateBuildStatus));
        }
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn edit_build_status_directly() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-build-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command("board create --name controller --description Main");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        let bom_path =
            std::env::temp_dir().join(format!("partnest-status-bom-{}.csv", std::process::id()));
        std::fs::write(&bom_path, "Reference,Quantity,MPN\nU1,1,LM7805\n")
            .expect("BOM fixture should be written");
        app.execute_command(&format!(
            "bom import --board controller --revision A --file {}",
            bom_path.display()
        ));
        app.execute_command("build prepare --board controller --revision A --quantity 2");
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('E'), KeyModifiers::NONE));
        {
            let wizard = app.wizard.as_ref().expect("build status form should open");
            assert_eq!(wizard.kind, Some(super::WizardKind::UpdateBuildStatus));
            assert_eq!(wizard.values[0], "1");
            assert!(wizard.options.contains(&"perda".to_owned()));
        }
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.status.contains("in_progress") || app.status.contains("updated"));
        assert!(app.build_orders.contains("in_progress"));
        let _ = std::fs::remove_file(bom_path);
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn shortage_create_build_and_purchase_list() {
        let data_dir = std::env::temp_dir().join(format!(
            "partnest-tui-build-shortage-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command("stock-in --part LM7805 --quantity 1 --location Drawer");
        app.execute_command("board create --name controller --description Main");
        let bom_path =
            std::env::temp_dir().join(format!("partnest-build-bom-{}.csv", std::process::id()));
        std::fs::write(&bom_path, "Reference,Quantity,MPN\nU1,1,LM7805\n")
            .expect("BOM fixture should be written");
        app.execute_command(&format!(
            "bom import --board controller --revision A --file {}",
            bom_path.display()
        ));

        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        for character in "10".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert!(app.status.to_lowercase().contains("planned"));
        assert!(app.build_orders.contains("planned"));
        assert!(!app.purchase_lists.starts_with("No purchase"));

        let _ = std::fs::remove_file(bom_path);
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn board_commands_use_navigable_fields_and_details() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-board-actions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command("board create --name controller --description Main");
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));

        app.handle_key(KeyEvent::new(KeyCode::Char('E'), KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("board edit should open");
        assert_eq!(wizard.kind, Some(super::WizardKind::EditBoard));
        assert_eq!(wizard.values[0], "controller");
        assert_eq!(wizard.values[2], "Main");
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.wizard.as_ref().map(|wizard| wizard.step), Some(1));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.wizard.as_ref().map(|wizard| wizard.step), Some(0));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("board add menu should open");
        assert_eq!(wizard.kind, Some(super::WizardKind::BoardAddMenu));
        app.handle_key(KeyEvent::new(KeyCode::Char('I'), KeyModifiers::NONE));
        let wizard = app.wizard.as_ref().expect("CSV BOM form should open");
        assert_eq!(wizard.kind, Some(super::WizardKind::ImportBom));
        assert_eq!(wizard.values.len(), 2);
        assert_eq!(wizard.values[0], "");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('V'), KeyModifiers::NONE));
        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("board=controller"))
        );
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn view_opens_board_without_revision() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-board-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command("board create --name orphan --description Main");
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("board=orphan"))
        );
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn stock_view_opens_selected_history() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-stock-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command("stock-in --part LM7805 --quantity 2 --location Drawer");
        app.execute_command("stock");
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('V'), KeyModifiers::NONE));
        assert!(app.detail.is_some(), "stock history detail should open");
        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("receipt") || detail.contains("issue"))
        );
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn viewing_purchase_detail_component_opens_component_details() {
        let data_dir = std::env::temp_dir().join(format!(
            "partnest-tui-purchase-component-view-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::English);
        app.execute_command("init");
        app.execute_command(
            "add-part --part-number PART-1 --company-part-number CMP-1 \
             --manufacturer TI --manufacturer-part-number LM7805 --description Regulator",
        );
        app.execute_command("bom purchase-manual --part PART-1 --quantity 2");
        app.screen = Screen::Movement;
        app.detail = Some(
            "list=1\nstate=waiting\n\nline=1\ncomponent=PART-1\ncompany_part=CMP-1\nsubstitute=-\nrequired=2\navailable=0\nmissing=2\nreceived=0\nreason=manual"
                .to_owned(),
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('V'), KeyModifiers::NONE));

        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("part_number=PART-1"))
        );
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(
            app.detail
                .as_deref()
                .is_some_and(|detail| detail.contains("list=1"))
        );
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }

    #[test]
    fn direct_add_part_action_starts_guided_registration() {
        let data_dir =
            std::env::temp_dir().join(format!("partnest-tui-add-part-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let mut app = App::new(data_dir.clone(), Language::PortugueseBrazil);
        app.distributor_lookup = false;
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
            "",
            "",
        ] {
            app.handle_key(key(KeyCode::Enter));
            for character in value.chars() {
                app.handle_key(key(KeyCode::Char(character)));
            }
            app.handle_key(key(KeyCode::Enter));
        }
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Enter));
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
        app.execute_command(
            "reference add --part PART-1 --type datasheet --title datasheet \
             --url https://example.com/datasheet.pdf --description Official",
        );
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(key(KeyCode::Char('E')));
        {
            let wizard = app.wizard.as_ref().expect("edit wizard should start");
            assert_eq!(wizard.kind, Some(super::WizardKind::AddPart));
            assert!(wizard.part_edit_form);
            assert_eq!(wizard.values.len(), 21);
            assert_eq!(wizard.values[16], "datasheet");
            assert_eq!(wizard.values[18], "https://example.com/datasheet.pdf");
        }
        for _ in 0..4 {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
        for character in "Novo regulador".chars() {
            app.handle_key(key(KeyCode::Char(character)));
        }
        app.handle_key(key(KeyCode::Enter));
        for _ in 0..16 {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(app.parts.contains("Novo regulador"), "{}", app.status);
        std::fs::remove_dir_all(data_dir).expect("temporary data should be removed");
    }
}
