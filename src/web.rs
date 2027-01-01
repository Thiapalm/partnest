use std::{fmt::Write as _, net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    Form, Router,
    extract::{Multipart, Query, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Json, Response},
    routing::{get, post},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::Builder;
use url::form_urlencoded;

use crate::{
    AppError, Language, Result, apply_migrations, bom, build, catalog, database_path, distributors,
    inventory, open_database,
};

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html(format!(
                "<h1>PartNest error</h1><p>{}</p>",
                escape_html(&self.to_string())
            )),
        )
            .into_response()
    }
}

#[derive(Clone)]
struct AppState {
    data_dir: PathBuf,
    language: Language,
    distributors: distributors::DistributorSettings,
    web_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PartForm {
    part_number: String,
    company_part_number: String,
    manufacturer: String,
    manufacturer_part_number: String,
    description: String,
    category: Option<String>,
    value: Option<String>,
    unit: Option<String>,
    footprint: Option<String>,
    currency: Option<String>,
    alias_value: Option<String>,
    alias_kind: Option<String>,
    reference_type: Option<String>,
    reference_title: Option<String>,
    reference_url: Option<String>,
    reference_local_path: Option<String>,
    reference_description: Option<String>,
    parameter_name: Option<String>,
    parameter_value: Option<String>,
    parameter_unit: Option<String>,
    parameter_tolerance: Option<String>,
    tag: Option<String>,
    symbol: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StockInForm {
    part: String,
    quantity: f64,
    location: String,
    lot: Option<String>,
    unit_cost: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StockOutForm {
    part: String,
    quantity: f64,
    location: String,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StockMoveForm {
    part: String,
    quantity: f64,
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    search: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct MovementQuery {
    search: Option<String>,
    #[serde(rename = "type")]
    event_type: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct PartViewQuery {
    part: String,
}

#[derive(Debug, Deserialize)]
struct PartLookupForm {
    part: String,
    mpn: String,
}

#[derive(Debug, Deserialize)]
struct PartEnrichForm {
    part: String,
    mpn: Option<String>,
    distributor: Option<String>,
    manufacturer: Option<String>,
    description: Option<String>,
    category: Option<String>,
    footprint: Option<String>,
    datasheet_url: Option<String>,
    product_url: Option<String>,
    reference_description: Option<String>,
    parameters: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DistributorLookupQuery {
    mpn: String,
}

#[derive(Debug, Deserialize)]
struct ApiPartEnrichForm {
    part: String,
    mpn: Option<String>,
    distributor: Option<String>,
    manufacturer: Option<String>,
    description: Option<String>,
    category: Option<String>,
    footprint: Option<String>,
    datasheet_url: Option<String>,
    product_url: Option<String>,
    reference_description: Option<String>,
    parameters: Option<Vec<distributors::DistributorParameter>>,
}

#[derive(Debug, Deserialize)]
struct PartUpdateForm {
    part: String,
    company_part_number: String,
    manufacturer: String,
    manufacturer_part_number: String,
    description: String,
    category: Option<String>,
    value: Option<String>,
    unit: Option<String>,
    footprint: Option<String>,
    symbol: Option<String>,
    currency: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AliasUpdateForm {
    id: i64,
    part: String,
    value: String,
    kind: String,
}

#[derive(Debug, Deserialize)]
struct ParameterUpdateForm {
    id: i64,
    part: String,
    name: String,
    value: String,
    unit: Option<String>,
    tolerance: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TagUpdateForm {
    part: String,
    old_tag: String,
    tag: String,
}

#[derive(Debug, Deserialize)]
struct ReferenceUpdateForm {
    id: i64,
    part: String,
    reference_type: String,
    title: String,
    url: Option<String>,
    local_path: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PartDeleteForm {
    part: String,
}

#[derive(Debug, Deserialize)]
struct AliasDeleteForm {
    id: i64,
    part: String,
}

#[derive(Debug, Deserialize)]
struct ParameterDeleteForm {
    id: i64,
    part: String,
}

#[derive(Debug, Deserialize)]
struct TagDeleteForm {
    part: String,
    tag: String,
}

#[derive(Debug, Deserialize)]
struct ReferenceDeleteForm {
    id: i64,
    part: String,
}

#[derive(Debug, Deserialize)]
struct StockBalanceDeleteForm {
    part: String,
    location: String,
}

#[derive(Debug, Deserialize)]
struct StockLotDeleteForm {
    lot_id: i64,
}

#[derive(Debug, Deserialize)]
struct StockMovementDeleteForm {
    movement_id: i64,
}

#[derive(Debug, Deserialize)]
struct BomLineDeleteForm {
    line_id: i64,
}

#[derive(Debug, Deserialize)]
struct BomLineLinkForm {
    line_id: i64,
    part: String,
}

#[derive(Debug, Deserialize)]
struct BomLineUpdateForm {
    line_id: i64,
    identifier: Option<String>,
    description: Option<String>,
    quantity: Option<String>,
    dnp: Option<String>,
    expected_loss: Option<String>,
}

#[derive(Debug, Serialize)]
struct ApiPart {
    part_number: String,
    company_part_number: String,
    manufacturer: String,
    manufacturer_part_number: String,
    description: String,
    category: Option<String>,
    value: Option<String>,
    unit: Option<String>,
    footprint: Option<String>,
    symbol: Option<String>,
    currency: String,
}

#[derive(Debug, Serialize)]
struct ApiStockRow {
    part_number: String,
    location: String,
    quantity_on_hand: f64,
    quantity_reserved: f64,
    quantity_available: f64,
}

#[derive(Debug, Serialize)]
struct ApiMovement {
    event_id: String,
    event_type: String,
    component: String,
    quantity: f64,
    source: String,
    destination: String,
    status: String,
    created_at: String,
    purchase_list_id: Option<i64>,
    reversal_of: Option<i64>,
    reversed_by: Option<i64>,
}

const DEFAULT_PAGE_SIZE: usize = 25;
const MAX_PAGE_SIZE: usize = 100;

#[derive(Debug, Clone, Copy)]
struct Pagination {
    page: usize,
    page_size: usize,
}

impl Pagination {
    fn from_query(page: Option<u32>, page_size: Option<u32>) -> Self {
        let page = usize::try_from(page.unwrap_or(1)).unwrap_or(1).max(1);
        let page_size = page_size
            .map_or(DEFAULT_PAGE_SIZE, |value| {
                usize::try_from(value).unwrap_or(DEFAULT_PAGE_SIZE)
            })
            .clamp(1, MAX_PAGE_SIZE);
        Self { page, page_size }
    }
}

#[derive(Debug, Clone, Copy)]
struct PageInfo {
    page: usize,
    page_size: usize,
    total: usize,
    total_pages: usize,
}

impl PageInfo {
    fn new(requested: Pagination, total: usize) -> Self {
        let total_pages = total.div_ceil(requested.page_size).max(1);
        Self {
            page: requested.page.min(total_pages),
            page_size: requested.page_size,
            total,
            total_pages,
        }
    }

    fn offset(self) -> usize {
        (self.page - 1) * self.page_size
    }
}

#[derive(Debug, Serialize)]
struct Paginated<T> {
    items: Vec<T>,
    page: usize,
    page_size: usize,
    total: usize,
    total_pages: usize,
}

impl<T> Paginated<T> {
    fn new(items: Vec<T>, info: PageInfo) -> Self {
        Self {
            items,
            page: info.page,
            page_size: info.page_size,
            total: info.total,
            total_pages: info.total_pages,
        }
    }
}

#[derive(Debug)]
struct StockTableRow {
    part_number: String,
    location: String,
    quantity_on_hand: f64,
    quantity_reserved: f64,
    quantity_available: f64,
    company_part_number: String,
    manufacturer_part_number: String,
    value: String,
    unit: String,
}

#[derive(Debug, Serialize)]
struct ApiStockReport {
    rows: Vec<ApiStockReportRow>,
    total_on_hand: f64,
    total_reserved: f64,
    total_available: f64,
    total_value: f64,
}

#[derive(Debug, Serialize)]
struct ApiStockReportRow {
    part_number: String,
    quantity_on_hand: f64,
    quantity_reserved: f64,
    quantity_available: f64,
    estimated_value: f64,
}

#[derive(Debug, Deserialize)]
struct ApiStockInRequest {
    part: String,
    quantity: f64,
    location: String,
    lot: Option<String>,
    unit_cost: Option<f64>,
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiStockOutRequest {
    part: String,
    quantity: f64,
    location: String,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiStockMoveRequest {
    part: String,
    quantity: f64,
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
struct ApiBomRequest {
    board: String,
    revision: String,
}

#[derive(Debug, Deserialize)]
struct ApiBuildReserveRequest {
    board: String,
    revision: String,
    quantity: f64,
}

#[derive(Debug, Deserialize)]
struct ApiBuildConsumeRequest {
    order_id: i64,
    quantity: f64,
    output_part: Option<String>,
    output_location: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiBuildLossRequest {
    order_id: i64,
    part: String,
    quantity: f64,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct ApiBuildCancelRequest {
    order_id: i64,
}

#[derive(Debug, Deserialize)]
struct ReferenceForm {
    part: String,
    reference_type: String,
    title: String,
    url: Option<String>,
    local_path: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AliasForm {
    part: String,
    value: String,
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ParameterForm {
    part: String,
    name: String,
    value: String,
    unit: Option<String>,
    tolerance: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TagForm {
    part: String,
    tag: String,
}

#[derive(Debug, Deserialize)]
struct ExportForm {
    format: String,
    output: String,
}

#[derive(Debug, Deserialize)]
struct BackupForm {
    output: String,
}

#[derive(Debug, Deserialize)]
struct RestoreForm {
    input: String,
}

#[derive(Debug, Deserialize)]
struct BoardForm {
    name: String,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BoardUpdateForm {
    board: String,
    revision: Option<String>,
    name: String,
    description: Option<String>,
    revision_name: Option<String>,
    source_file: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BoardDeleteForm {
    board: String,
    revision: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ImportPathForm {
    file: String,
}

#[derive(Debug, Deserialize)]
struct BuildStatusForm {
    order_id: i64,
    status: String,
}

#[derive(Debug, Deserialize)]
struct BuildDeleteForm {
    order_id: i64,
}

#[derive(Debug, Deserialize)]
struct ApiBomLineUpdateRequest {
    line_id: i64,
    identifier: Option<String>,
    description: Option<String>,
    quantity: Option<f64>,
    dnp: Option<bool>,
    expected_loss: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct BomImportForm {
    board: String,
    revision: String,
    file: String,
}

#[derive(Debug, Deserialize)]
struct BomQuery {
    board: String,
    revision: String,
    quantity: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct PurchaseListQuery {
    list_id: i64,
}

#[derive(Debug, Deserialize)]
struct PurchaseStatusForm {
    list_id: i64,
    status: String,
    return_to: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PurchaseDeleteForm {
    list_id: i64,
}

#[derive(Debug, Deserialize)]
struct PurchaseLineUpdateForm {
    list_id: i64,
    line_id: i64,
    required_quantity: f64,
}

#[derive(Debug, Deserialize)]
struct PurchaseLineLinkForm {
    list_id: i64,
    line_id: i64,
    part: String,
}

#[derive(Debug, Deserialize)]
struct SubstituteForm {
    line_id: i64,
    part: String,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PurchaseReceiveForm {
    list_id: i64,
    part: String,
    quantity: f64,
    location: String,
    lot: Option<String>,
    unit_cost: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct BuildPlanQuery {
    board: String,
    revision: String,
}

#[derive(Debug, Deserialize)]
struct BuildsQuery {
    board: Option<String>,
    revision: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BuildReserveForm {
    board: String,
    revision: String,
    quantity: f64,
}

#[derive(Debug, Deserialize)]
struct BuildPrepareForm {
    board: String,
    revision: String,
    quantity: f64,
}

#[derive(Debug, Deserialize)]
struct ManualPurchaseForm {
    part: String,
    quantity: f64,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BuildConsumeForm {
    order_id: i64,
    quantity: f64,
    output_part: Option<String>,
    output_location: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BuildLossForm {
    order_id: i64,
    part: String,
    quantity: f64,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct BuildCancelForm {
    order_id: i64,
}

pub(crate) fn serve(
    data_dir: PathBuf,
    language: Language,
    bind: &str,
    port: u16,
) -> Result<String> {
    serve_with_distributors(
        data_dir,
        language,
        bind,
        port,
        distributors::DistributorSettings::from_environment(),
    )
}

fn serve_with_distributors(
    data_dir: PathBuf,
    language: Language,
    bind: &str,
    port: u16,
    distributor_settings: distributors::DistributorSettings,
) -> Result<String> {
    let web_token = std::env::var("PARTNEST_WEB_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty());
    serve_with_config(
        data_dir,
        language,
        bind,
        port,
        distributor_settings,
        web_token,
    )
}

fn serve_with_config(
    data_dir: PathBuf,
    language: Language,
    bind: &str,
    port: u16,
    distributor_settings: distributors::DistributorSettings,
    web_token: Option<String>,
) -> Result<String> {
    let address = format!("{bind}:{port}");
    let socket_address: SocketAddr = address
        .parse()
        .map_err(|error| AppError::Operation(format!("invalid bind address: {error}")))?;
    crate::transfer::ensure_daily_backup(&data_dir)?;
    let runtime = Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| AppError::Operation(format!("could not create runtime: {error}")))?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(socket_address)
            .await
            .map_err(|error| AppError::Operation(format!("could not bind web server: {error}")))?;
        let actual_address = listener.local_addr().map_err(|error| {
            AppError::Operation(format!("could not read server address: {error}"))
        })?;
        let state = Arc::new(AppState {
            data_dir,
            language,
            distributors: distributor_settings,
            web_token,
        });
        let router = router(state);
        println!("PartNest web server listening on http://{actual_address}");
        axum::serve(listener, router)
            .await
            .map_err(|error| AppError::Operation(format!("web server failed: {error}")))?;
        Ok(format!(
            "PartNest web server stopped at http://{actual_address}"
        ))
    })
}

#[allow(clippy::too_many_lines)]
fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(asset_css))
        .route("/assets/app.js", get(asset_js))
        .route("/health", get(health))
        .route("/api/v1/health", get(api_health))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/api/v1/parts", get(api_parts).post(api_add_part))
        .route("/api/v1/parts/update", post(api_update_part))
        .route("/api/v1/parts/enrich", post(api_enrich_part))
        .route("/api/v1/distributors/lookup", get(api_lookup_distributor))
        .route("/api/v1/parts/delete", post(api_delete_part))
        .route("/api/v1/parts/import", post(api_import_parts))
        .route("/api/v1/parts/aliases", post(api_add_alias))
        .route("/api/v1/parts/aliases/update", post(api_update_alias))
        .route("/api/v1/parts/aliases/delete", post(api_delete_alias))
        .route("/api/v1/parts/parameters", post(api_add_parameter))
        .route(
            "/api/v1/parts/parameters/update",
            post(api_update_parameter),
        )
        .route(
            "/api/v1/parts/parameters/delete",
            post(api_delete_parameter),
        )
        .route("/api/v1/parts/tags", post(api_add_tag))
        .route("/api/v1/parts/tags/update", post(api_update_tag))
        .route("/api/v1/parts/tags/delete", post(api_delete_tag))
        .route("/api/v1/parts/references", post(api_add_reference))
        .route(
            "/api/v1/parts/references/update",
            post(api_update_reference),
        )
        .route(
            "/api/v1/parts/references/delete",
            post(api_delete_reference),
        )
        .route("/api/v1/stock", get(api_stock))
        .route("/api/v1/stock/in", post(api_stock_in))
        .route("/api/v1/stock/out", post(api_stock_out))
        .route("/api/v1/stock/move", post(api_stock_move))
        .route("/api/v1/stock/import", post(api_import_stock))
        .route(
            "/api/v1/stock/balance-delete",
            post(api_delete_stock_balance),
        )
        .route("/api/v1/stock/lot-delete", post(api_delete_stock_lot))
        .route(
            "/api/v1/stock/movement-delete",
            post(api_delete_stock_movement),
        )
        .route("/api/v1/stock/reconcile", get(api_stock_reconcile))
        .route("/api/v1/stock/history", get(api_stock_history))
        .route("/api/v1/movements", get(api_movements))
        .route("/api/v1/reports/stock", get(api_stock_report))
        .route("/api/v1/boards", get(api_boards).post(api_add_board))
        .route("/api/v1/boards/update", post(api_update_board))
        .route("/api/v1/boards/delete", post(api_delete_board))
        .route("/api/v1/boms/import", post(api_import_bom))
        .route("/api/v1/boms/import-xml", post(api_import_bom_xml))
        .route("/api/v1/boms/contents", get(api_bom_contents))
        .route("/api/v1/boms/check", get(api_bom_check))
        .route("/api/v1/boms/report", get(api_bom_report))
        .route("/api/v1/boms/purchase-lists", post(api_purchase_list))
        .route("/api/v1/boms/lines/update", post(api_update_bom_line))
        .route("/api/v1/boms/lines/delete", post(api_delete_bom_line))
        .route("/api/v1/boms/lines/link", post(api_link_bom_line))
        .route("/api/v1/boms/substitutes", post(api_add_substitute))
        .route("/api/v1/purchases/show", get(api_show_purchase_list))
        .route("/api/v1/purchases/manual", post(api_manual_purchase))
        .route(
            "/api/v1/purchases/lines/update",
            post(api_update_purchase_line),
        )
        .route("/api/v1/purchases/status", post(api_update_purchase_status))
        .route("/api/v1/purchases/receive", post(api_receive_purchase))
        .route("/api/v1/purchases/delete", post(api_delete_purchase_list))
        .route("/api/v1/builds/plan", get(api_build_plan))
        .route("/api/v1/builds/prepare", post(api_build_prepare))
        .route("/api/v1/builds/report", get(api_build_report))
        .route("/api/v1/builds/reserve", post(api_build_reserve))
        .route("/api/v1/builds/consume", post(api_build_consume))
        .route("/api/v1/builds/loss", post(api_build_loss))
        .route("/api/v1/builds/cancel", post(api_build_cancel))
        .route("/api/v1/builds/status", post(api_build_status))
        .route("/api/v1/builds/delete", post(api_delete_build))
        .route("/api/v1/export", post(api_export))
        .route("/api/v1/backup", post(api_backup))
        .route("/api/v1/restore", post(api_restore))
        .route("/parts", get(parts))
        .route("/parts/view", get(part_view))
        .route("/parts/add", post(add_part))
        .route("/parts/lookup", post(lookup_distributor))
        .route("/parts/enrich", post(enrich_part))
        .route("/parts/import", post(import_parts_path))
        .route("/parts/import-upload", post(import_parts_upload))
        .route("/parts/update", post(update_part))
        .route("/parts/delete", post(delete_part))
        .route("/parts/alias/update", post(update_alias))
        .route("/parts/alias/delete", post(delete_alias))
        .route("/parts/parameter/update", post(update_parameter))
        .route("/parts/parameter/delete", post(delete_parameter))
        .route("/parts/tag/update", post(update_tag))
        .route("/parts/tag/delete", post(delete_tag))
        .route("/parts/reference/update", post(update_reference))
        .route("/parts/reference/delete", post(delete_reference))
        .route("/export", post(export_data))
        .route("/backup", post(backup_data))
        .route("/restore", post(restore_data))
        .route("/references/add", post(add_reference))
        .route("/aliases/add", post(add_alias))
        .route("/parameters/add", post(add_parameter))
        .route("/tags/add", post(add_tag))
        .route("/stock", get(stock))
        .route("/stock/history", get(stock_history))
        .route("/movements", get(movements))
        .route("/stock/in", post(stock_in))
        .route("/stock/out", post(stock_out))
        .route("/stock/move", post(stock_move))
        .route("/stock/import", post(import_stock_path))
        .route("/stock/import-upload", post(import_stock_upload))
        .route("/stock/balance-delete", post(delete_stock_balance))
        .route("/stock/lot-delete", post(delete_stock_lot))
        .route("/stock/movement-delete", post(delete_stock_movement))
        .route("/stock/reconcile", get(reconcile_stock))
        .route("/reports/stock", get(stock_report))
        .route("/reports/build", get(build_report))
        .route("/builds", get(builds))
        .route("/boards", get(boards))
        .route("/boards/add", post(add_board))
        .route("/boards/update", post(update_board))
        .route("/boards/delete", post(delete_board))
        .route("/bom/import", post(import_bom))
        .route("/bom/import-xml", post(import_bom_xml))
        .route("/bom/import-upload", post(import_bom_upload))
        .route("/bom/import-xml-upload", post(import_bom_xml_upload))
        .route("/bom/check", get(check_bom))
        .route("/reports/bom", get(bom_report))
        .route(
            "/bom/purchase-list",
            get(show_purchase_list).post(purchase_list),
        )
        .route("/bom/purchase-line/update", post(update_purchase_line))
        .route("/bom/purchase-status", post(update_purchase_status))
        .route("/bom/purchase-delete", post(delete_purchase_list))
        .route("/bom/substitute", post(add_substitute))
        .route("/bom/line-update", post(update_bom_line))
        .route("/bom/line-delete", post(delete_bom_line))
        .route("/bom/line-link", post(link_bom_line))
        .route("/bom/purchase-line-link", post(link_purchase_line))
        .route("/bom/receive", post(receive_purchase))
        .route("/build/plan", get(build_plan))
        .route("/build/prepare", post(build_prepare))
        .route("/build/reserve", post(build_reserve))
        .route("/build/consume", post(build_consume))
        .route("/build/loss", post(build_loss))
        .route("/build/cancel", post(build_cancel))
        .route("/build/status", post(update_build_status))
        .route("/build/delete", post(delete_build))
        .route("/purchase/manual", post(manual_purchase))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_middleware,
        ))
        .with_state(state)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut buffer = 0_u32;
    let mut bits = 0_u32;
    let mut output = Vec::new();
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(u8::try_from((buffer >> bits) & 0xFF).ok()?);
        }
    }
    Some(output)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

fn request_authorized(headers: &axum::http::HeaderMap, token: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    if let Some(candidate) = value.strip_prefix("Bearer ") {
        return constant_time_eq(candidate.as_bytes(), token.as_bytes());
    }
    if let Some(candidate) = value.strip_prefix("Basic ")
        && let Some(decoded) = decode_base64(candidate)
        && let Ok(credentials) = String::from_utf8(decoded)
        && let Some((_, password)) = credentials.split_once(':')
    {
        return constant_time_eq(password.as_bytes(), token.as_bytes());
    }
    false
}

fn origin_matches_host(origin: &str, host: &str) -> bool {
    let Some((_, authority)) = origin.split_once("://") else {
        return false;
    };
    let authority = authority.split('/').next().unwrap_or(authority);
    !authority.is_empty() && authority.eq_ignore_ascii_case(host)
}

fn add_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; style-src 'self'; script-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
        ),
    );
}

async fn security_middleware(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(token) = &state.web_token
        && !request_authorized(request.headers(), token)
    {
        let mut response = (StatusCode::UNAUTHORIZED, "Authentication required").into_response();
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"PartNest\""),
        );
        add_security_headers(&mut response);
        return response;
    }
    let method = request.method().clone();
    if !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        {
            let host = request
                .headers()
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("");
            if !origin_matches_host(origin, host) {
                let mut response =
                    (StatusCode::FORBIDDEN, "Cross-site request rejected").into_response();
                add_security_headers(&mut response);
                return response;
            }
        }
        if request
            .headers()
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            == Some("cross-site")
        {
            let mut response =
                (StatusCode::FORBIDDEN, "Cross-site request rejected").into_response();
            add_security_headers(&mut response);
            return response;
        }
    }
    let mut response = next.run(request).await;
    add_security_headers(&mut response);
    response
}

async fn health() -> &'static str {
    "ok"
}

async fn asset_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../web/app.css"),
    )
}

async fn asset_js() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_str!("../web/app.js"),
    )
}

async fn api_health() -> Json<Value> {
    Json(json!({ "status": "ok", "service": "partnest", "api_version": "v1" }))
}

fn openapi_schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn openapi_json_content(schema: &str) -> Value {
    json!({ "application/json": { "schema": openapi_schema_ref(schema) } })
}

fn openapi_get(
    summary: &str,
    description: &str,
    parameters: Vec<Value>,
    response_schema: &str,
    response_description: &str,
) -> Value {
    let mut operation = json!({
        "summary": summary,
        "description": description,
        "responses": {
            "200": {
                "description": response_description,
                "content": openapi_json_content(response_schema)
            },
            "400": {
                "description": "Invalid request parameters",
                "content": openapi_json_content("ErrorResponse")
            },
            "500": {
                "description": "Operation failed",
                "content": openapi_json_content("ErrorResponse")
            }
        }
    });
    if !parameters.is_empty() {
        operation["parameters"] = Value::Array(parameters);
    }
    operation
}

fn openapi_post(
    summary: &str,
    description: &str,
    request_schema: &str,
    response_schema: &str,
    response_description: &str,
) -> Value {
    json!({
        "summary": summary,
        "description": description,
        "requestBody": {
            "required": true,
            "content": openapi_json_content(request_schema)
        },
        "responses": {
            "200": {
                "description": response_description,
                "content": openapi_json_content(response_schema)
            },
            "400": {
                "description": "Invalid request body",
                "content": openapi_json_content("ErrorResponse")
            },
            "500": {
                "description": "Operation failed",
                "content": openapi_json_content("ErrorResponse")
            }
        }
    })
}

#[allow(clippy::needless_pass_by_value)]
fn openapi_query_param(name: &str, description: &str, schema: Value) -> Value {
    json!({
        "name": name,
        "in": "query",
        "required": false,
        "description": description,
        "schema": schema
    })
}

#[allow(clippy::needless_pass_by_value)]
fn openapi_required_query_param(name: &str, description: &str, schema: Value) -> Value {
    json!({
        "name": name,
        "in": "query",
        "required": true,
        "description": description,
        "schema": schema
    })
}

fn openapi_search_param(description: &str) -> Value {
    openapi_query_param("search", description, json!({ "type": "string" }))
}

fn openapi_page_params() -> Vec<Value> {
    vec![
        openapi_query_param(
            "page",
            "One-based page number; values below 1 or beyond the last page are clamped",
            json!({ "type": "integer", "minimum": 1, "default": 1 }),
        ),
        openapi_query_param(
            "page_size",
            "Items per page (clamped to 1..=100)",
            json!({
                "type": "integer",
                "minimum": 1,
                "maximum": 100,
                "default": 25
            }),
        ),
    ]
}

#[allow(clippy::too_many_lines)]
fn openapi_schemas() -> Value {
    let string = json!({ "type": "string" });
    let nullable_string = json!({ "type": "string", "nullable": true });
    let number = json!({ "type": "number" });
    let integer = json!({ "type": "integer" });
    let boolean = json!({ "type": "boolean" });
    let mut schemas = serde_json::Map::new();
    let mut insert = |name: &str, schema: Value| {
        schemas.insert(name.to_owned(), schema);
    };
    insert(
        "ErrorResponse",
        json!({
            "type": "object",
            "properties": {
                "error": string,
                "message": string
            },
            "additionalProperties": true
        }),
    );
    insert(
        "MessageResponse",
        json!({
            "type": "object",
            "required": ["message"],
            "properties": { "message": string }
        }),
    );
    insert(
        "HealthResponse",
        json!({
            "type": "object",
            "required": ["status", "service", "api_version"],
            "properties": {
                "status": string,
                "service": string,
                "api_version": string
            }
        }),
    );
    insert(
        "Part",
        json!({
            "type": "object",
            "required": [
                "part_number", "company_part_number", "manufacturer",
                "manufacturer_part_number", "description", "currency"
            ],
            "properties": {
                "part_number": string,
                "company_part_number": string,
                "manufacturer": string,
                "manufacturer_part_number": string,
                "description": string,
                "category": nullable_string,
                "value": nullable_string,
                "unit": nullable_string,
                "footprint": nullable_string,
                "symbol": nullable_string,
                "currency": string
            }
        }),
    );
    insert(
        "PartCreateRequest",
        json!({
            "type": "object",
            "required": [
                "part_number", "company_part_number", "manufacturer",
                "manufacturer_part_number", "description"
            ],
            "properties": {
                "part_number": string,
                "company_part_number": string,
                "manufacturer": string,
                "manufacturer_part_number": string,
                "description": string,
                "category": nullable_string,
                "value": nullable_string,
                "unit": nullable_string,
                "footprint": nullable_string,
                "symbol": nullable_string,
                "currency": nullable_string,
                "alias_value": nullable_string,
                "alias_kind": nullable_string,
                "reference_type": nullable_string,
                "reference_title": nullable_string,
                "reference_url": nullable_string,
                "reference_local_path": nullable_string,
                "reference_description": nullable_string,
                "parameter_name": nullable_string,
                "parameter_value": nullable_string,
                "parameter_unit": nullable_string,
                "parameter_tolerance": nullable_string,
                "tag": nullable_string
            }
        }),
    );
    insert(
        "PartUpdateRequest",
        json!({
            "type": "object",
            "required": [
                "part", "company_part_number", "manufacturer",
                "manufacturer_part_number", "description"
            ],
            "properties": {
                "part": string,
                "company_part_number": string,
                "manufacturer": string,
                "manufacturer_part_number": string,
                "description": string,
                "category": nullable_string,
                "value": nullable_string,
                "unit": nullable_string,
                "footprint": nullable_string,
                "symbol": nullable_string,
                "currency": nullable_string
            }
        }),
    );
    insert(
        "DistributorParameter",
        json!({
            "type": "object",
            "required": ["name", "value"],
            "properties": { "name": string, "value": string }
        }),
    );
    insert(
        "DistributorProposal",
        json!({
            "type": "object",
            "required": ["distributor", "mpn", "parameters"],
            "properties": {
                "distributor": string,
                "mpn": string,
                "manufacturer": nullable_string,
                "description": nullable_string,
                "category": nullable_string,
                "footprint": nullable_string,
                "datasheet_url": nullable_string,
                "product_url": nullable_string,
                "reference_description": nullable_string,
                "parameters": {
                    "type": "array",
                    "items": openapi_schema_ref("DistributorParameter")
                }
            }
        }),
    );
    insert(
        "PartEnrichRequest",
        json!({
            "type": "object",
            "required": ["part"],
            "properties": {
                "part": string,
                "mpn": nullable_string,
                "distributor": nullable_string,
                "manufacturer": nullable_string,
                "description": nullable_string,
                "category": nullable_string,
                "footprint": nullable_string,
                "datasheet_url": nullable_string,
                "product_url": nullable_string,
                "reference_description": nullable_string,
                "parameters": {
                    "type": "array",
                    "items": openapi_schema_ref("DistributorParameter")
                }
            }
        }),
    );
    insert(
        "DistributorAttempt",
        json!({
            "type": "object",
            "required": ["distributor", "status", "returned"],
            "properties": {
                "distributor": string,
                "status": {
                    "type": "string",
                    "enum": ["matched", "no_match", "error"]
                },
                "returned": { "type": "array", "items": string },
                "message": nullable_string
            }
        }),
    );
    insert(
        "DistributorLookup",
        json!({
            "type": "object",
            "required": ["mpn", "matched", "proposal", "attempts"],
            "properties": {
                "mpn": string,
                "matched": boolean,
                "proposal": {
                    "nullable": true,
                    "allOf": [openapi_schema_ref("DistributorProposal")]
                },
                "attempts": {
                    "type": "array",
                    "items": openapi_schema_ref("DistributorAttempt")
                }
            }
        }),
    );
    insert(
        "StockRow",
        json!({
            "type": "object",
            "required": [
                "part_number", "location", "quantity_on_hand",
                "quantity_reserved", "quantity_available"
            ],
            "properties": {
                "part_number": string,
                "location": string,
                "quantity_on_hand": number,
                "quantity_reserved": number,
                "quantity_available": number
            }
        }),
    );
    insert(
        "Movement",
        json!({
            "type": "object",
            "required": [
                "event_id", "event_type", "component", "quantity",
                "source", "destination", "status", "created_at"
            ],
            "properties": {
                "event_id": string,
                "event_type": string,
                "component": string,
                "quantity": number,
                "source": string,
                "destination": string,
                "status": string,
                "created_at": string,
                "purchase_list_id": { "type": "integer", "nullable": true },
                "reversal_of": { "type": "integer", "nullable": true },
                "reversed_by": { "type": "integer", "nullable": true }
            }
        }),
    );
    for (name, item_schema) in [
        ("PaginatedParts", "Part"),
        ("PaginatedStock", "StockRow"),
        ("PaginatedMovements", "Movement"),
    ] {
        insert(
            name,
            json!({
                "type": "object",
                "required": ["items", "page", "page_size", "total", "total_pages"],
                "properties": {
                    "items": {
                        "type": "array",
                        "items": openapi_schema_ref(item_schema)
                    },
                    "page": { "type": "integer", "minimum": 1 },
                    "page_size": {
                        "type": "integer", "minimum": 1, "maximum": 100
                    },
                    "total": { "type": "integer", "minimum": 0 },
                    "total_pages": { "type": "integer", "minimum": 1 }
                }
            }),
        );
    }
    insert(
        "StockInRequest",
        json!({
            "type": "object",
            "required": ["part", "quantity", "location"],
            "properties": {
                "part": string,
                "quantity": number,
                "location": string,
                "lot": nullable_string,
                "unit_cost": { "type": "number", "nullable": true },
                "source": nullable_string
            }
        }),
    );
    insert(
        "StockOutRequest",
        json!({
            "type": "object",
            "required": ["part", "quantity", "location"],
            "properties": {
                "part": string,
                "quantity": number,
                "location": string,
                "reason": nullable_string
            }
        }),
    );
    insert(
        "StockMoveRequest",
        json!({
            "type": "object",
            "required": ["part", "quantity", "from", "to"],
            "properties": {
                "part": string,
                "quantity": number,
                "from": string,
                "to": string
            }
        }),
    );
    insert(
        "StockHistoryResponse",
        json!({
            "type": "object",
            "required": ["history"],
            "properties": { "history": string }
        }),
    );
    insert(
        "StockReportRow",
        json!({
            "type": "object",
            "required": [
                "part_number", "quantity_on_hand", "quantity_reserved",
                "quantity_available", "estimated_value"
            ],
            "properties": {
                "part_number": string,
                "quantity_on_hand": number,
                "quantity_reserved": number,
                "quantity_available": number,
                "estimated_value": number
            }
        }),
    );
    insert(
        "StockReport",
        json!({
            "type": "object",
            "required": [
                "rows", "total_on_hand", "total_reserved",
                "total_available", "total_value"
            ],
            "properties": {
                "rows": {
                    "type": "array",
                    "items": openapi_schema_ref("StockReportRow")
                },
                "total_on_hand": number,
                "total_reserved": number,
                "total_available": number,
                "total_value": number
            }
        }),
    );
    insert(
        "PartIdentifierRequest",
        json!({
            "type": "object",
            "required": ["part"],
            "properties": { "part": string }
        }),
    );
    insert(
        "IdPartRequest",
        json!({
            "type": "object",
            "required": ["id", "part"],
            "properties": { "id": integer, "part": string }
        }),
    );
    insert(
        "AliasRequest",
        json!({
            "type": "object",
            "required": ["part", "value"],
            "properties": {
                "part": string,
                "value": string,
                "kind": nullable_string
            }
        }),
    );
    insert(
        "AliasUpdateRequest",
        json!({
            "type": "object",
            "required": ["id", "part", "value", "kind"],
            "properties": {
                "id": integer,
                "part": string,
                "value": string,
                "kind": string
            }
        }),
    );
    insert(
        "ParameterRequest",
        json!({
            "type": "object",
            "required": ["part", "name", "value"],
            "properties": {
                "part": string,
                "name": string,
                "value": string,
                "unit": nullable_string,
                "tolerance": nullable_string
            }
        }),
    );
    insert(
        "ParameterUpdateRequest",
        json!({
            "type": "object",
            "required": ["id", "part", "name", "value"],
            "properties": {
                "id": integer,
                "part": string,
                "name": string,
                "value": string,
                "unit": nullable_string,
                "tolerance": nullable_string
            }
        }),
    );
    insert(
        "TagRequest",
        json!({
            "type": "object",
            "required": ["part", "tag"],
            "properties": { "part": string, "tag": string }
        }),
    );
    insert(
        "TagUpdateRequest",
        json!({
            "type": "object",
            "required": ["part", "old_tag", "tag"],
            "properties": {
                "part": string,
                "old_tag": string,
                "tag": string
            }
        }),
    );
    insert(
        "ReferenceRequest",
        json!({
            "type": "object",
            "required": ["part", "reference_type", "title"],
            "properties": {
                "part": string,
                "reference_type": string,
                "title": string,
                "url": nullable_string,
                "local_path": nullable_string,
                "description": nullable_string
            }
        }),
    );
    insert(
        "ReferenceUpdateRequest",
        json!({
            "type": "object",
            "required": ["id", "part", "reference_type", "title"],
            "properties": {
                "id": integer,
                "part": string,
                "reference_type": string,
                "title": string,
                "url": nullable_string,
                "local_path": nullable_string,
                "description": nullable_string
            }
        }),
    );
    insert(
        "FileImportRequest",
        json!({
            "type": "object",
            "required": ["file"],
            "properties": { "file": string }
        }),
    );
    insert(
        "ExportRequest",
        json!({
            "type": "object",
            "required": ["format", "output"],
            "properties": {
                "format": { "type": "string", "enum": ["json", "csv", "stock-csv"] },
                "output": string
            }
        }),
    );
    insert(
        "BackupRequest",
        json!({
            "type": "object",
            "required": ["output"],
            "properties": { "output": string }
        }),
    );
    insert(
        "RestoreRequest",
        json!({
            "type": "object",
            "required": ["input"],
            "properties": { "input": string }
        }),
    );
    insert(
        "StockBalanceDeleteRequest",
        json!({
            "type": "object",
            "required": ["part", "location"],
            "properties": { "part": string, "location": string }
        }),
    );
    insert(
        "StockLotDeleteRequest",
        json!({
            "type": "object",
            "required": ["lot_id"],
            "properties": { "lot_id": integer }
        }),
    );
    insert(
        "StockMovementDeleteRequest",
        json!({
            "type": "object",
            "required": ["movement_id"],
            "properties": { "movement_id": integer }
        }),
    );
    insert(
        "BoardCreateRequest",
        json!({
            "type": "object",
            "required": ["name"],
            "properties": { "name": string, "description": nullable_string }
        }),
    );
    insert(
        "BoardUpdateRequest",
        json!({
            "type": "object",
            "required": ["board", "name"],
            "properties": {
                "board": string,
                "revision": nullable_string,
                "name": string,
                "description": nullable_string,
                "revision_name": nullable_string,
                "source_file": nullable_string
            }
        }),
    );
    insert(
        "BoardDeleteRequest",
        json!({
            "type": "object",
            "required": ["board"],
            "properties": { "board": string, "revision": nullable_string }
        }),
    );
    insert(
        "BomImportRequest",
        json!({
            "type": "object",
            "required": ["board", "revision", "file"],
            "properties": { "board": string, "revision": string, "file": string }
        }),
    );
    insert(
        "BomLineUpdateRequest",
        json!({
            "type": "object",
            "required": ["line_id"],
            "properties": {
                "line_id": integer,
                "identifier": nullable_string,
                "description": nullable_string,
                "quantity": { "type": "number", "nullable": true },
                "dnp": { "type": "boolean", "nullable": true },
                "expected_loss": { "type": "number", "nullable": true }
            }
        }),
    );
    insert(
        "BomLineDeleteRequest",
        json!({
            "type": "object",
            "required": ["line_id"],
            "properties": { "line_id": integer }
        }),
    );
    insert(
        "BomLineLinkRequest",
        json!({
            "type": "object",
            "required": ["line_id", "part"],
            "properties": { "line_id": integer, "part": string }
        }),
    );
    insert(
        "SubstituteRequest",
        json!({
            "type": "object",
            "required": ["line_id", "part"],
            "properties": { "line_id": integer, "part": string, "note": nullable_string }
        }),
    );
    insert(
        "PurchaseListRequest",
        json!({
            "type": "object",
            "required": ["board", "revision"],
            "properties": { "board": string, "revision": string }
        }),
    );
    insert(
        "ManualPurchaseRequest",
        json!({
            "type": "object",
            "required": ["part", "quantity"],
            "properties": {
                "part": string,
                "quantity": number,
                "reason": nullable_string
            }
        }),
    );
    insert(
        "PurchaseLineUpdateRequest",
        json!({
            "type": "object",
            "required": ["list_id", "line_id", "required_quantity"],
            "properties": {
                "list_id": integer,
                "line_id": integer,
                "required_quantity": number
            }
        }),
    );
    insert(
        "PurchaseStatusRequest",
        json!({
            "type": "object",
            "required": ["list_id", "status"],
            "properties": {
                "list_id": integer,
                "status": { "type": "string", "enum": ["waiting", "executed"] },
                "return_to": nullable_string
            }
        }),
    );
    insert(
        "PurchaseReceiveRequest",
        json!({
            "type": "object",
            "required": ["list_id", "part", "quantity", "location"],
            "properties": {
                "list_id": integer,
                "part": string,
                "quantity": number,
                "location": string,
                "lot": nullable_string,
                "unit_cost": { "type": "number", "nullable": true }
            }
        }),
    );
    insert(
        "PurchaseDeleteRequest",
        json!({
            "type": "object",
            "required": ["list_id"],
            "properties": { "list_id": integer }
        }),
    );
    insert(
        "BoardRevisionQuantityRequest",
        json!({
            "type": "object",
            "required": ["board", "revision", "quantity"],
            "properties": { "board": string, "revision": string, "quantity": number }
        }),
    );
    insert(
        "BuildConsumeRequest",
        json!({
            "type": "object",
            "required": ["order_id", "quantity"],
            "properties": {
                "order_id": integer,
                "quantity": number,
                "output_part": nullable_string,
                "output_location": nullable_string
            }
        }),
    );
    insert(
        "BuildLossRequest",
        json!({
            "type": "object",
            "required": ["order_id", "part", "quantity", "reason"],
            "properties": {
                "order_id": integer,
                "part": string,
                "quantity": number,
                "reason": string
            }
        }),
    );
    insert(
        "BuildOrderRequest",
        json!({
            "type": "object",
            "required": ["order_id"],
            "properties": { "order_id": integer }
        }),
    );
    insert(
        "BuildStatusRequest",
        json!({
            "type": "object",
            "required": ["order_id", "status"],
            "properties": { "order_id": integer, "status": string }
        }),
    );
    for (name, field) in [
        ("BoardsResponse", "boards"),
        ("BomReportResponse", "report"),
        ("BuildPlanResponse", "plan"),
        ("BuildReportResponse", "report"),
        ("PurchaseListResponse", "purchase_list"),
    ] {
        insert(
            name,
            json!({
                "type": "object",
                "required": [field],
                "properties": { field: string }
            }),
        );
    }
    insert(
        "BomContentsResponse",
        json!({
            "type": "object",
            "required": ["contents"],
            "properties": { "contents": string }
        }),
    );
    insert(
        "OpenApiDocument",
        json!({
            "type": "object",
            "required": ["openapi", "info", "paths", "components"],
            "properties": {
                "openapi": string,
                "info": { "type": "object" },
                "paths": { "type": "object" },
                "components": { "type": "object" }
            }
        }),
    );
    Value::Object(schemas)
}

#[allow(clippy::too_many_lines)]
async fn openapi() -> Json<Value> {
    let mut paths = serde_json::Map::new();
    let search_description = "Matches part identifiers, customer code, manufacturer, MPN, description, category, value, unit, footprint, symbol, aliases, tags and parameters";
    let movement_search_description =
        "Matches component fields, locations, reason, provenance or purchase data";
    let mut list_params = vec![openapi_search_param(search_description)];
    list_params.extend(openapi_page_params());

    paths.insert(
        "/api/v1/health".to_owned(),
        json!({
            "get": openapi_get(
                "Service health",
                "Returns local API health information.",
                Vec::new(),
                "HealthResponse",
                "Service is healthy"
            )
        }),
    );
    paths.insert(
        "/api/v1/openapi.json".to_owned(),
        json!({
            "get": openapi_get(
                "OpenAPI document",
                "Returns this OpenAPI 3.0 document with paths, components and schemas.",
                Vec::new(),
                "OpenApiDocument",
                "OpenAPI document"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts".to_owned(),
        json!({
            "get": openapi_get(
                "List catalog components",
                "Returns a paginated catalog list filtered by the same criteria used in the Web interface.",
                list_params.clone(),
                "PaginatedParts",
                "Paginated component page"
            ),
            "post": openapi_post(
                "Create component",
                "Creates a catalog component and optional alias, reference, parameter and tag.",
                "PartCreateRequest",
                "MessageResponse",
                "Component created"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock".to_owned(),
        json!({
            "get": openapi_get(
                "List stock balances",
                "Returns paginated stock balances filtered by catalog search criteria.",
                list_params,
                "PaginatedStock",
                "Paginated stock balance page"
            )
        }),
    );
    let mut movement_params = vec![
        openapi_search_param(movement_search_description),
        openapi_query_param(
            "type",
            "Filters by event type (purchase, receipt, issue, transfer or build-consumption)",
            json!({
                "type": "string",
                "enum": ["purchase", "receipt", "issue", "transfer", "build-consumption"]
            }),
        ),
    ];
    movement_params.extend(openapi_page_params());
    paths.insert(
        "/api/v1/movements".to_owned(),
        json!({
            "get": openapi_get(
                "List consolidated movements",
                "Returns paginated purchase, receipt, issue, transfer and build-consumption events.",
                movement_params,
                "PaginatedMovements",
                "Paginated movement page"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/reconcile".to_owned(),
        json!({
            "get": openapi_get(
                "Reconcile stock",
                "Rebuilds stock balances from stock lots and movements.",
                Vec::new(),
                "MessageResponse",
                "Reconciliation result"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/history".to_owned(),
        json!({
            "get": openapi_get(
                "Stock history",
                "Returns stock movement history for one component.",
                vec![openapi_required_query_param(
                    "part",
                    "Component identifier",
                    json!({ "type": "string" })
                )],
                "StockHistoryResponse",
                "Component movement history"
            )
        }),
    );
    paths.insert(
        "/api/v1/reports/stock".to_owned(),
        json!({
            "get": openapi_get(
                "Stock valuation report",
                "Returns stock quantities and estimated value per component.",
                Vec::new(),
                "StockReport",
                "Stock valuation report"
            )
        }),
    );
    paths.insert(
        "/api/v1/distributors/lookup".to_owned(),
        json!({
            "get": openapi_get(
                "Look up distributors",
                "Queries configured distributors for an MPN without changing the catalog.",
                vec![openapi_required_query_param(
                    "mpn",
                    "Manufacturer part number",
                    json!({ "type": "string" })
                )],
                "DistributorLookup",
                "Distributor lookup result"
            )
        }),
    );
    let board_revision_params = vec![
        openapi_required_query_param("board", "Board name", json!({ "type": "string" })),
        openapi_required_query_param("revision", "Board revision", json!({ "type": "string" })),
    ];
    paths.insert(
        "/api/v1/boards".to_owned(),
        json!({
            "get": openapi_get(
                "List boards",
                "Lists boards and their revisions.",
                Vec::new(),
                "BoardsResponse",
                "Boards and revisions"
            ),
            "post": openapi_post(
                "Create board",
                "Creates a board with a default revision.",
                "BoardCreateRequest",
                "MessageResponse",
                "Board created"
            )
        }),
    );
    paths.insert(
        "/api/v1/boards/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update board",
                "Updates a board or one of its revisions.",
                "BoardUpdateRequest",
                "MessageResponse",
                "Board or revision updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/boards/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete board",
                "Deletes a board or one of its revisions.",
                "BoardDeleteRequest",
                "MessageResponse",
                "Board or revision deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/import".to_owned(),
        json!({
            "post": openapi_post(
                "Import BOM CSV",
                "Imports a BOM CSV file into a board revision.",
                "BomImportRequest",
                "MessageResponse",
                "BOM imported from CSV"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/import-xml".to_owned(),
        json!({
            "post": openapi_post(
                "Import BOM XML",
                "Imports an XML BOM file into a board revision.",
                "BomImportRequest",
                "MessageResponse",
                "BOM imported from XML"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/contents".to_owned(),
        json!({
            "get": openapi_get(
                "BOM contents",
                "Lists BOM lines for a board revision.",
                board_revision_params.clone(),
                "BomContentsResponse",
                "BOM contents"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/check".to_owned(),
        json!({
            "get": openapi_get(
                "Check BOM availability",
                "Checks stock availability and shortages for a board revision.",
                board_revision_params.clone(),
                "MessageResponse",
                "BOM availability result"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/report".to_owned(),
        json!({
            "get": openapi_get(
                "BOM cost report",
                "Returns the BOM cost report for a board revision.",
                board_revision_params,
                "BomReportResponse",
                "BOM cost report"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/purchase-lists".to_owned(),
        json!({
            "post": openapi_post(
                "Create purchase list",
                "Creates a purchase list from BOM shortages for a board revision.",
                "PurchaseListRequest",
                "MessageResponse",
                "Purchase list created"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/lines/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update BOM line",
                "Updates editable fields of a BOM line.",
                "BomLineUpdateRequest",
                "MessageResponse",
                "BOM line updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/lines/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete BOM line",
                "Deletes a BOM line.",
                "BomLineDeleteRequest",
                "MessageResponse",
                "BOM line deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/lines/link".to_owned(),
        json!({
            "post": openapi_post(
                "Link BOM line",
                "Links a BOM line to a catalog component.",
                "BomLineLinkRequest",
                "MessageResponse",
                "BOM line linked to a component"
            )
        }),
    );
    paths.insert(
        "/api/v1/boms/substitutes".to_owned(),
        json!({
            "post": openapi_post(
                "Add approved substitute",
                "Adds an approved substitute to a BOM line.",
                "SubstituteRequest",
                "MessageResponse",
                "Approved substitute added"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/show".to_owned(),
        json!({
            "get": openapi_get(
                "Show purchase list",
                "Returns purchase list details and lines.",
                vec![openapi_required_query_param(
                    "list_id",
                    "Purchase list identifier",
                    json!({ "type": "integer" })
                )],
                "PurchaseListResponse",
                "Purchase list lines"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/manual".to_owned(),
        json!({
            "post": openapi_post(
                "Create manual purchase list",
                "Creates a purchase list for a component and quantity.",
                "ManualPurchaseRequest",
                "MessageResponse",
                "Manual purchase list created"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/lines/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update purchase line",
                "Updates the required quantity of a purchase line.",
                "PurchaseLineUpdateRequest",
                "MessageResponse",
                "Purchase line updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/status".to_owned(),
        json!({
            "post": openapi_post(
                "Update purchase list status",
                "Changes a purchase list status between waiting and executed.",
                "PurchaseStatusRequest",
                "MessageResponse",
                "Purchase list status updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/receive".to_owned(),
        json!({
            "post": openapi_post(
                "Receive purchase",
                "Receives stock against a purchase list line.",
                "PurchaseReceiveRequest",
                "MessageResponse",
                "Purchase received into stock"
            )
        }),
    );
    paths.insert(
        "/api/v1/purchases/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete purchase list",
                "Deletes a waiting purchase list.",
                "PurchaseDeleteRequest",
                "MessageResponse",
                "Purchase list deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/plan".to_owned(),
        json!({
            "get": openapi_get(
                "Build plan",
                "Returns buildable quantity and shortages for a board revision.",
                board_revision_params_owned(),
                "BuildPlanResponse",
                "Buildable quantity"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/prepare".to_owned(),
        json!({
            "post": openapi_post(
                "Prepare build",
                "Prepares a build by reserving stock or using purchase-backed shortages.",
                "BoardRevisionQuantityRequest",
                "MessageResponse",
                "Build prepared (reserved or purchase-backed)"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/report".to_owned(),
        json!({
            "get": openapi_get(
                "Build report",
                "Returns the build orders report.",
                Vec::new(),
                "BuildReportResponse",
                "Build order report"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/reserve".to_owned(),
        json!({
            "post": openapi_post(
                "Reserve build",
                "Reserves stock for a build order.",
                "BoardRevisionQuantityRequest",
                "MessageResponse",
                "Build stock reserved"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/consume".to_owned(),
        json!({
            "post": openapi_post(
                "Consume build",
                "Consumes reserved stock for a build order.",
                "BuildConsumeRequest",
                "MessageResponse",
                "Build stock consumed"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/loss".to_owned(),
        json!({
            "post": openapi_post(
                "Register build loss",
                "Registers a loss for a build order.",
                "BuildLossRequest",
                "MessageResponse",
                "Build loss registered"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/cancel".to_owned(),
        json!({
            "post": openapi_post(
                "Cancel build",
                "Cancels a build order and releases reservations.",
                "BuildOrderRequest",
                "MessageResponse",
                "Build cancelled"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/status".to_owned(),
        json!({
            "post": openapi_post(
                "Update build status",
                "Updates the status of a build order.",
                "BuildStatusRequest",
                "MessageResponse",
                "Build status updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/builds/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete build",
                "Deletes an unexecuted build order.",
                "BuildOrderRequest",
                "MessageResponse",
                "Unexecuted build deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update component",
                "Updates catalog master data for a component.",
                "PartUpdateRequest",
                "MessageResponse",
                "Component updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/enrich".to_owned(),
        json!({
            "post": openapi_post(
                "Apply reviewed distributor data",
                "Applies explicitly reviewed distributor fields and parameters to a component.",
                "PartEnrichRequest",
                "MessageResponse",
                "Reviewed distributor data applied to a component"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete component",
                "Deletes an unused catalog component.",
                "PartIdentifierRequest",
                "MessageResponse",
                "Component deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/import".to_owned(),
        json!({
            "post": openapi_post(
                "Import components",
                "Imports components from a CSV file path.",
                "FileImportRequest",
                "MessageResponse",
                "Components imported from CSV"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/aliases".to_owned(),
        json!({
            "post": openapi_post(
                "Add alias",
                "Adds an alias to a component.",
                "AliasRequest",
                "MessageResponse",
                "Alias added"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/aliases/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update alias",
                "Updates an alias value or kind.",
                "AliasUpdateRequest",
                "MessageResponse",
                "Alias updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/aliases/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete alias",
                "Deletes a component alias.",
                "IdPartRequest",
                "MessageResponse",
                "Alias deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/parameters".to_owned(),
        json!({
            "post": openapi_post(
                "Add parameter",
                "Adds a parameter to a component.",
                "ParameterRequest",
                "MessageResponse",
                "Parameter added"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/parameters/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update parameter",
                "Updates a component parameter.",
                "ParameterUpdateRequest",
                "MessageResponse",
                "Parameter updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/parameters/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete parameter",
                "Deletes a component parameter.",
                "IdPartRequest",
                "MessageResponse",
                "Parameter deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/tags".to_owned(),
        json!({
            "post": openapi_post(
                "Add tag",
                "Adds a tag to a component.",
                "TagRequest",
                "MessageResponse",
                "Tag added"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/tags/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update tag",
                "Renames a component tag.",
                "TagUpdateRequest",
                "MessageResponse",
                "Tag updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/tags/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete tag",
                "Deletes a component tag.",
                "TagRequest",
                "MessageResponse",
                "Tag deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/references".to_owned(),
        json!({
            "post": openapi_post(
                "Add reference",
                "Adds a reference to a component.",
                "ReferenceRequest",
                "MessageResponse",
                "Reference added"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/references/update".to_owned(),
        json!({
            "post": openapi_post(
                "Update reference",
                "Updates a component reference.",
                "ReferenceUpdateRequest",
                "MessageResponse",
                "Reference updated"
            )
        }),
    );
    paths.insert(
        "/api/v1/parts/references/delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete reference",
                "Deletes a component reference.",
                "IdPartRequest",
                "MessageResponse",
                "Reference deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/in".to_owned(),
        json!({
            "post": openapi_post(
                "Receive stock",
                "Adds stock to a location, optionally with lot and unit cost.",
                "StockInRequest",
                "MessageResponse",
                "Stock received"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/out".to_owned(),
        json!({
            "post": openapi_post(
                "Issue stock",
                "Removes stock from a location.",
                "StockOutRequest",
                "MessageResponse",
                "Stock issued"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/move".to_owned(),
        json!({
            "post": openapi_post(
                "Move stock",
                "Transfers stock between locations.",
                "StockMoveRequest",
                "MessageResponse",
                "Stock transferred"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/import".to_owned(),
        json!({
            "post": openapi_post(
                "Import stock",
                "Imports stock from a CSV or XML file path.",
                "FileImportRequest",
                "MessageResponse",
                "Stock imported from CSV or XML"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/balance-delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete stock balance",
                "Deletes an empty stock balance.",
                "StockBalanceDeleteRequest",
                "MessageResponse",
                "Empty stock balance deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/lot-delete".to_owned(),
        json!({
            "post": openapi_post(
                "Delete stock lot",
                "Deletes an empty stock lot.",
                "StockLotDeleteRequest",
                "MessageResponse",
                "Empty stock lot deleted"
            )
        }),
    );
    paths.insert(
        "/api/v1/stock/movement-delete".to_owned(),
        json!({
            "post": openapi_post(
                "Reverse stock movement",
                "Reverses a stock movement by adding a linked compensating movement; the original entry is preserved.",
                "StockMovementDeleteRequest",
                "MessageResponse",
                "Stock movement reversed with a compensating entry"
            )
        }),
    );
    paths.insert(
        "/api/v1/export".to_owned(),
        json!({
            "post": openapi_post(
                "Export data",
                "Exports the database as JSON, components CSV or stock CSV.",
                "ExportRequest",
                "MessageResponse",
                "Data exported"
            )
        }),
    );
    paths.insert(
        "/api/v1/backup".to_owned(),
        json!({
            "post": openapi_post(
                "Create backup",
                "Creates a database backup file.",
                "BackupRequest",
                "MessageResponse",
                "Database backup created"
            )
        }),
    );
    paths.insert(
        "/api/v1/restore".to_owned(),
        json!({
            "post": openapi_post(
                "Restore backup",
                "Restores a validated PartNest backup file.",
                "RestoreRequest",
                "MessageResponse",
                "Database backup restored"
            )
        }),
    );
    Json(json!({
        "openapi": "3.0.3",
        "info": {
            "title": "PartNest API",
            "version": "1.0.0",
            "description": "Local offline-first API for electronic component inventory"
        },
        "paths": Value::Object(paths),
        "components": { "schemas": openapi_schemas() }
    }))
}

fn board_revision_params_owned() -> Vec<Value> {
    vec![
        openapi_required_query_param("board", "Board name", json!({ "type": "string" })),
        openapi_required_query_param("revision", "Board revision", json!({ "type": "string" })),
    ]
}

fn normalized_search_pattern(search: Option<&str>) -> Option<String> {
    search
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"))
}

fn load_parts_page(
    connection: &rusqlite::Connection,
    search: Option<&str>,
    pagination: Pagination,
) -> Result<(Vec<ApiPart>, PageInfo)> {
    let pattern = normalized_search_pattern(search);
    let count_sql = format!(
        "SELECT COUNT(*)
         FROM parts p
         JOIN manufacturers m ON m.id = p.manufacturer_id
         WHERE ?1 IS NULL OR {}",
        catalog::PART_SEARCH_PREDICATE
    );
    let total: i64 = connection
        .query_row(&count_sql, params![pattern.as_deref()], |row| row.get(0))
        .map_err(operation_error)?;
    let info = PageInfo::new(pagination, usize::try_from(total).unwrap_or(0));
    let sql = format!(
        "SELECT p.part_number, p.company_part_number, m.name,
                p.manufacturer_part_number, p.description, p.category,
                p.value, p.unit, p.footprint, p.symbol, p.currency
         FROM parts p
         JOIN manufacturers m ON m.id = p.manufacturer_id
         WHERE ?1 IS NULL OR {}
         ORDER BY p.part_number
         LIMIT ?2 OFFSET ?3",
        catalog::PART_SEARCH_PREDICATE
    );
    let limit = i64::try_from(info.page_size).unwrap_or(i64::MAX);
    let offset = i64::try_from(info.offset()).unwrap_or(i64::MAX);
    let mut statement = connection.prepare(&sql).map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern.as_deref(), limit, offset], |row| {
            Ok(ApiPart {
                part_number: row.get(0)?,
                company_part_number: row.get(1)?,
                manufacturer: row.get(2)?,
                manufacturer_part_number: row.get(3)?,
                description: row.get(4)?,
                category: row.get(5)?,
                value: row.get(6)?,
                unit: row.get(7)?,
                footprint: row.get(8)?,
                symbol: row.get(9)?,
                currency: row.get(10)?,
            })
        })
        .map_err(operation_error)?;
    let items = rows
        .map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()?;
    Ok((items, info))
}

fn load_stock_page(
    connection: &rusqlite::Connection,
    search: Option<&str>,
    pagination: Pagination,
) -> Result<(Vec<StockTableRow>, PageInfo)> {
    let pattern = normalized_search_pattern(search);
    let count_sql = format!(
        "SELECT COUNT(*)
         FROM stock_balances b
         JOIN parts p ON p.id = b.part_id
         JOIN manufacturers m ON m.id = p.manufacturer_id
         JOIN locations l ON l.id = b.location_id
         WHERE ?1 IS NULL OR {}",
        catalog::PART_SEARCH_PREDICATE
    );
    let total: i64 = connection
        .query_row(&count_sql, params![pattern.as_deref()], |row| row.get(0))
        .map_err(operation_error)?;
    let info = PageInfo::new(pagination, usize::try_from(total).unwrap_or(0));
    let sql = format!(
        "SELECT p.part_number, l.name, b.quantity_on_hand,
                b.quantity_reserved, b.quantity_available,
                p.company_part_number, p.manufacturer_part_number,
                COALESCE(p.value, ''), COALESCE(p.unit, '')
         FROM stock_balances b
         JOIN parts p ON p.id = b.part_id
         JOIN manufacturers m ON m.id = p.manufacturer_id
         JOIN locations l ON l.id = b.location_id
         WHERE ?1 IS NULL OR {}
         ORDER BY p.part_number, l.name
         LIMIT ?2 OFFSET ?3",
        catalog::PART_SEARCH_PREDICATE
    );
    let limit = i64::try_from(info.page_size).unwrap_or(i64::MAX);
    let offset = i64::try_from(info.offset()).unwrap_or(i64::MAX);
    let mut statement = connection.prepare(&sql).map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern.as_deref(), limit, offset], |row| {
            Ok(StockTableRow {
                part_number: row.get(0)?,
                location: row.get(1)?,
                quantity_on_hand: row.get(2)?,
                quantity_reserved: row.get(3)?,
                quantity_available: row.get(4)?,
                company_part_number: row.get(5)?,
                manufacturer_part_number: row.get(6)?,
                value: row.get(7)?,
                unit: row.get(8)?,
            })
        })
        .map_err(operation_error)?;
    let items = rows
        .map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()?;
    Ok((items, info))
}

fn page_href(
    base_path: &str,
    search: Option<&str>,
    event_type: Option<&str>,
    page: usize,
    page_size: usize,
) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    if let Some(search) = search.map(str::trim).filter(|value| !value.is_empty()) {
        serializer.append_pair("search", search);
    }
    if let Some(event_type) = event_type.map(str::trim).filter(|value| !value.is_empty()) {
        serializer.append_pair("type", event_type);
    }
    serializer.append_pair("page", &page.to_string());
    serializer.append_pair("page_size", &page_size.to_string());
    format!("{base_path}?{}", serializer.finish())
}

fn pagination_nav(
    pt: bool,
    base_path: &str,
    search: Option<&str>,
    event_type: Option<&str>,
    info: PageInfo,
) -> String {
    let summary = if pt {
        format!(
            "Página {} de {} ({} itens)",
            info.page, info.total_pages, info.total
        )
    } else {
        format!(
            "Page {} of {} ({} items)",
            info.page, info.total_pages, info.total
        )
    };
    let mut html =
        format!("<nav class=\"pagination\" aria-label=\"Pagination\"><span>{summary}</span>");
    if info.page > 1 {
        let href = page_href(base_path, search, event_type, info.page - 1, info.page_size);
        let _ = write!(
            html,
            "<a class=\"button secondary\" href=\"{}\">{}</a>",
            escape_html(&href),
            if pt { "Anterior" } else { "Previous" }
        );
    }
    if info.page < info.total_pages {
        let href = page_href(base_path, search, event_type, info.page + 1, info.page_size);
        let _ = write!(
            html,
            "<a class=\"button secondary\" href=\"{}\">{}</a>",
            escape_html(&href),
            if pt { "Próxima" } else { "Next" }
        );
    }
    html.push_str("</nav>");
    html
}

async fn api_parts(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Paginated<ApiPart>>> {
    let connection = connection(&state)?;
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (items, info) = load_parts_page(&connection, query.search.as_deref(), pagination)?;
    Ok(Json(Paginated::new(items, info)))
}

async fn api_stock(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Paginated<ApiStockRow>>> {
    let connection = connection(&state)?;
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (rows, info) = load_stock_page(&connection, query.search.as_deref(), pagination)?;
    let items = rows
        .into_iter()
        .map(|row| ApiStockRow {
            part_number: row.part_number,
            location: row.location,
            quantity_on_hand: row.quantity_on_hand,
            quantity_reserved: row.quantity_reserved,
            quantity_available: row.quantity_available,
        })
        .collect();
    Ok(Json(Paginated::new(items, info)))
}

async fn api_stock_in(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiStockInRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::stock_in(
        &connection,
        &inventory::StockInInput {
            part_identifier: request.part,
            quantity: request.quantity,
            location: request.location,
            lot: request.lot,
            unit_cost: request.unit_cost,
            source: request.source.unwrap_or_else(|| "api".to_owned()),
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_stock_out(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiStockOutRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::stock_out(
        &connection,
        &inventory::StockOutInput {
            part_identifier: request.part,
            quantity: request.quantity,
            location: request.location,
            reason: request.reason.unwrap_or_else(|| "api".to_owned()),
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_stock_move(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiStockMoveRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::stock_move(
        &connection,
        &inventory::StockMoveInput {
            part_identifier: request.part,
            quantity: request.quantity,
            from: request.from,
            to: request.to,
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_stock_report(State(state): State<Arc<AppState>>) -> Result<Json<ApiStockReport>> {
    let connection = connection(&state)?;
    let mut statement = connection
        .prepare(
            "SELECT p.part_number,
                    COALESCE(SUM(b.quantity_on_hand), 0),
                    COALESCE(SUM(b.quantity_reserved), 0),
                    COALESCE(SUM(b.quantity_available), 0),
                    COALESCE((
                        SELECT SUM(sl.quantity_on_hand * COALESCE(sl.unit_cost, 0))
                        FROM stock_lots sl
                        WHERE sl.part_id = p.id
                    ), 0)
             FROM parts p
             LEFT JOIN stock_balances b ON b.part_id = p.id
             GROUP BY p.id, p.part_number
             HAVING COALESCE(SUM(b.quantity_on_hand), 0) > 0
                 OR COALESCE(SUM(b.quantity_reserved), 0) > 0
             ORDER BY p.part_number",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok(ApiStockReportRow {
                part_number: row.get(0)?,
                quantity_on_hand: row.get(1)?,
                quantity_reserved: row.get(2)?,
                quantity_available: row.get(3)?,
                estimated_value: row.get(4)?,
            })
        })
        .map_err(operation_error)?;
    let rows = rows
        .map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()?;
    let total_on_hand = rows.iter().map(|row| row.quantity_on_hand).sum();
    let total_reserved = rows.iter().map(|row| row.quantity_reserved).sum();
    let total_available = rows.iter().map(|row| row.quantity_available).sum();
    let total_value = rows.iter().map(|row| row.estimated_value).sum();
    Ok(Json(ApiStockReport {
        rows,
        total_on_hand,
        total_reserved,
        total_available,
        total_value,
    }))
}

async fn api_bom_check(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BomQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::check_bom(&connection, &query.board, &query.revision)?;
    Ok(Json(json!({ "message": message })))
}

async fn api_bom_report(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BomQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::report(&connection, &query.board, &query.revision)?;
    Ok(Json(json!({ "report": message })))
}

async fn api_purchase_list(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiBomRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::create_purchase_list(&connection, &request.board, &request.revision)?;
    Ok(Json(json!({ "message": message })))
}

async fn api_build_reserve(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiBuildReserveRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::reserve(
        &connection,
        &build::BuildReserveInput {
            board: request.board,
            revision: request.revision,
            quantity: request.quantity,
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_build_consume(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiBuildConsumeRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::consume(
        &connection,
        &build::BuildConsumeInput {
            order_id: request.order_id,
            quantity: request.quantity,
            output_part: request.output_part,
            output_location: request.output_location,
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_build_loss(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiBuildLossRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::loss(
        &connection,
        &build::BuildLossInput {
            order_id: request.order_id,
            part: request.part,
            quantity: request.quantity,
            reason: request.reason,
        },
    )?;
    Ok(Json(json!({ "message": message })))
}

async fn api_build_cancel(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ApiBuildCancelRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::cancel(&connection, request.order_id)?;
    Ok(Json(json!({ "message": message })))
}

fn message_json(message: &str) -> Json<Value> {
    Json(json!({ "message": message }))
}

async fn api_add_part(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PartForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::add_part_bundle(&connection, &part_bundle_from_form(form)?)?;
    Ok(message_json(&message))
}

async fn api_update_part(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PartUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::update_part(&connection, &part_update_input(form))?;
    Ok(message_json(&message))
}

async fn lookup_distributors(
    mpn: String,
    data_dir: PathBuf,
    settings: distributors::DistributorSettings,
) -> Result<distributors::DistributorLookup> {
    tokio::task::spawn_blocking(move || distributors::lookup(&mpn, &data_dir, &settings))
        .await
        .map_err(|error| AppError::Operation(format!("distributor lookup task failed: {error}")))?
}

async fn api_lookup_distributor(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DistributorLookupQuery>,
) -> Result<Json<distributors::DistributorLookup>> {
    let lookup = lookup_distributors(
        query.mpn,
        state.data_dir.clone(),
        state.distributors.clone(),
    )
    .await?;
    Ok(Json(lookup))
}

async fn api_enrich_part(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ApiPartEnrichForm>,
) -> Result<Json<Value>> {
    let ApiPartEnrichForm {
        part,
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
    } = form;
    let proposal = distributors::proposal_from_enrich_fields(
        mpn,
        distributor,
        manufacturer,
        description,
        category,
        footprint,
        datasheet_url,
        product_url,
        reference_description,
        parameters.unwrap_or_default(),
    );
    let connection = connection(&state)?;
    let message = distributors::apply_proposal(&connection, &part, &proposal)?;
    Ok(message_json(&message))
}

async fn api_delete_part(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PartDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::delete_part(&connection, &form.part)?;
    Ok(message_json(&message))
}

async fn api_import_parts(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ImportPathForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::import_parts(
        &connection,
        &catalog::PartImportInput {
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_add_alias(
    State(state): State<Arc<AppState>>,
    Json(form): Json<AliasForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::add_alias(
        &connection,
        &catalog::AliasInput {
            part_identifier: form.part,
            value: form.value,
            kind: form
                .kind
                .filter(|kind| !kind.trim().is_empty())
                .unwrap_or_else(|| "other".to_owned()),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_update_alias(
    State(state): State<Arc<AppState>>,
    Json(form): Json<AliasUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::update_alias(
        &connection,
        &catalog::AliasUpdateInput {
            id: form.id,
            part_identifier: form.part,
            value: form.value,
            kind: form.kind,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_alias(
    State(state): State<Arc<AppState>>,
    Json(form): Json<AliasDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::delete_alias(&connection, &form.part, form.id)?;
    Ok(message_json(&message))
}

async fn api_add_parameter(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ParameterForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::add_parameter(
        &connection,
        &catalog::ParameterInput {
            part_identifier: form.part,
            name: form.name,
            value: form.value,
            unit: form.unit.filter(|value| !value.trim().is_empty()),
            tolerance: form.tolerance,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_update_parameter(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ParameterUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::update_parameter(
        &connection,
        &catalog::ParameterUpdateInput {
            id: form.id,
            part_identifier: form.part,
            name: form.name,
            value: form.value,
            unit: form.unit,
            tolerance: form.tolerance,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_parameter(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ParameterDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::delete_parameter(&connection, &form.part, form.id)?;
    Ok(message_json(&message))
}

async fn api_add_tag(
    State(state): State<Arc<AppState>>,
    Json(form): Json<TagForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::add_tag(&connection, &form.part, &form.tag)?;
    Ok(message_json(&message))
}

async fn api_update_tag(
    State(state): State<Arc<AppState>>,
    Json(form): Json<TagUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::update_tag(&connection, &form.part, &form.old_tag, &form.tag)?;
    Ok(message_json(&message))
}

async fn api_delete_tag(
    State(state): State<Arc<AppState>>,
    Json(form): Json<TagDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::delete_tag(&connection, &form.part, &form.tag)?;
    Ok(message_json(&message))
}

async fn api_add_reference(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ReferenceForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::add_reference(
        &connection,
        &catalog::ReferenceInput {
            part_identifier: form.part,
            reference_type: form.reference_type,
            title: form.title,
            url: form.url.filter(|value| !value.trim().is_empty()),
            local_path: form.local_path.filter(|value| !value.trim().is_empty()),
            description: form.description.filter(|value| !value.trim().is_empty()),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_update_reference(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ReferenceUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::update_reference(
        &connection,
        &catalog::ReferenceUpdateInput {
            id: form.id,
            part_identifier: form.part,
            reference_type: form.reference_type,
            title: form.title,
            url: form.url.filter(|value| !value.trim().is_empty()),
            local_path: form.local_path.filter(|value| !value.trim().is_empty()),
            description: form.description,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_reference(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ReferenceDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = catalog::delete_reference(&connection, &form.part, form.id)?;
    Ok(message_json(&message))
}

async fn api_import_stock(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ImportPathForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::import_stock(
        &connection,
        &inventory::StockImportInput {
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_stock_balance(
    State(state): State<Arc<AppState>>,
    Json(form): Json<StockBalanceDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::delete_stock_balance(&connection, &form.part, &form.location)?;
    Ok(message_json(&message))
}

async fn api_delete_stock_lot(
    State(state): State<Arc<AppState>>,
    Json(form): Json<StockLotDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::delete_stock_lot(&connection, form.lot_id)?;
    Ok(message_json(&message))
}

async fn api_delete_stock_movement(
    State(state): State<Arc<AppState>>,
    Json(form): Json<StockMovementDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::reverse_stock_movement(&connection, form.movement_id)?;
    Ok(message_json(&message))
}

async fn api_stock_reconcile(State(state): State<Arc<AppState>>) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::reconcile(&connection)?;
    Ok(message_json(&message))
}

async fn api_stock_history(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PartViewQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = inventory::history(&connection, &query.part)?;
    Ok(Json(json!({ "history": message })))
}

async fn api_movements(
    State(state): State<Arc<AppState>>,
    Query(query): Query<MovementQuery>,
) -> Result<Json<Paginated<ApiMovement>>> {
    let connection = connection(&state)?;
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (_, total) = inventory::movement_records_page(
        &connection,
        query.search.as_deref(),
        query.event_type.as_deref(),
        0,
        0,
    )?;
    let info = PageInfo::new(pagination, total);
    let records = if total == 0 {
        Vec::new()
    } else {
        inventory::movement_records_page(
            &connection,
            query.search.as_deref(),
            query.event_type.as_deref(),
            info.page_size,
            info.offset(),
        )?
        .0
    };
    let items = records
        .into_iter()
        .map(|record| ApiMovement {
            event_id: record.event_id,
            event_type: record.event_type,
            component: record.component,
            quantity: record.quantity,
            source: record.source,
            destination: record.destination,
            status: record.status,
            created_at: record.created_at,
            purchase_list_id: record.purchase_list_id,
            reversal_of: record.reversal_of,
            reversed_by: record.reversed_by,
        })
        .collect();
    Ok(Json(Paginated::new(items, info)))
}

async fn api_boards(State(state): State<Arc<AppState>>) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::list_boards(&connection)?;
    Ok(Json(json!({ "boards": message })))
}

async fn api_add_board(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BoardForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::create_board(
        &connection,
        &bom::BoardInput {
            name: form.name,
            description: form.description,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_update_board(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BoardUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::update_board(
        &connection,
        &bom::BoardUpdateInput {
            board: form.board,
            revision: form.revision,
            name: form.name,
            description: form.description,
            revision_name: form.revision_name,
            source_file: form.source_file,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_board(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BoardDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let revision = form.revision.unwrap_or_default();
    let message = bom::delete_board(&connection, &form.board, &revision)?;
    Ok(message_json(&message))
}

async fn api_import_bom(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BomImportForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::import_bom(
        &connection,
        &bom::BomImportInput {
            board: form.board,
            revision: form.revision,
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_import_bom_xml(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BomImportForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::import_bom_xml(
        &connection,
        &bom::BomXmlImportInput {
            board: form.board,
            revision: form.revision,
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(message_json(&message))
}

async fn api_bom_contents(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BomQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::contents(&connection, &query.board, &query.revision)?;
    Ok(Json(json!({ "contents": message })))
}

async fn api_update_bom_line(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ApiBomLineUpdateRequest>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::update_bom_line(
        &connection,
        &bom::BomLineUpdateInput {
            line_id: form.line_id,
            identifier: form.identifier,
            description: form.description,
            quantity: form.quantity,
            dnp: form.dnp,
            expected_loss: form.expected_loss,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_bom_line(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BomLineDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::delete_bom_line(&connection, form.line_id)?;
    Ok(message_json(&message))
}

async fn api_link_bom_line(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BomLineLinkForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::link_bom_line_part(&connection, form.line_id, &form.part)?;
    Ok(message_json(&message))
}

async fn api_add_substitute(
    State(state): State<Arc<AppState>>,
    Json(form): Json<SubstituteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::add_substitute(
        &connection,
        &bom::SubstituteInput {
            bom_line_id: form.line_id,
            substitute_identifier: form.part,
            note: form.note,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_show_purchase_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PurchaseListQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::show_purchase_list(&connection, query.list_id)?;
    Ok(Json(json!({ "purchase_list": message })))
}

async fn api_manual_purchase(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ManualPurchaseForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let reason = form
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    let message = bom::create_manual_purchase_list(&connection, &form.part, form.quantity, reason)?;
    Ok(message_json(&message))
}

async fn api_update_purchase_line(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PurchaseLineUpdateForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::update_purchase_line(
        &connection,
        form.list_id,
        form.line_id,
        form.required_quantity,
    )?;
    Ok(message_json(&message))
}

async fn api_update_purchase_status(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PurchaseStatusForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::update_purchase_status(&connection, form.list_id, &form.status)?;
    Ok(message_json(&message))
}

async fn api_receive_purchase(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PurchaseReceiveForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::receive_purchase(
        &connection,
        &bom::PurchaseReceiptInput {
            purchase_list_id: form.list_id,
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            lot: form.lot,
            unit_cost: form.unit_cost,
        },
    )?;
    Ok(message_json(&message))
}

async fn api_delete_purchase_list(
    State(state): State<Arc<AppState>>,
    Json(form): Json<PurchaseDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = bom::delete_purchase_list(&connection, form.list_id)?;
    Ok(message_json(&message))
}

async fn api_build_plan(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BuildPlanQuery>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::plan(&connection, &query.board, &query.revision)?;
    Ok(Json(json!({ "plan": message })))
}

async fn api_build_prepare(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BuildPrepareForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::prepare(&connection, &form.board, &form.revision, form.quantity)?;
    Ok(message_json(&message))
}

async fn api_build_report(State(state): State<Arc<AppState>>) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::report(&connection)?;
    Ok(Json(json!({ "report": message })))
}

async fn api_build_status(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BuildStatusForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::update_status(&connection, form.order_id, &form.status)?;
    Ok(message_json(&message))
}

async fn api_delete_build(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BuildDeleteForm>,
) -> Result<Json<Value>> {
    let connection = connection(&state)?;
    let message = build::delete(&connection, form.order_id)?;
    Ok(message_json(&message))
}

async fn api_export(
    State(state): State<Arc<AppState>>,
    Json(form): Json<ExportForm>,
) -> Result<Json<Value>> {
    let message = export_data_file(&state.data_dir, &form.format, &PathBuf::from(form.output))?;
    Ok(message_json(&message))
}

async fn api_backup(
    State(state): State<Arc<AppState>>,
    Json(form): Json<BackupForm>,
) -> Result<Json<Value>> {
    let message = crate::transfer::backup(&state.data_dir, &PathBuf::from(form.output))?;
    Ok(message_json(&message))
}

async fn api_restore(
    State(state): State<Arc<AppState>>,
    Json(form): Json<RestoreForm>,
) -> Result<Json<Value>> {
    let message = crate::transfer::restore(&state.data_dir, &PathBuf::from(form.input))?;
    Ok(message_json(&message))
}

fn dashboard_metrics(connection: &rusqlite::Connection) -> Result<(i64, i64, i64, i64)> {
    let parts = connection
        .query_row("SELECT COUNT(*) FROM parts", [], |row| row.get(0))
        .map_err(operation_error)?;
    let stock = connection
        .query_row(
            "SELECT COUNT(DISTINCT part_id) FROM stock_balances
             WHERE quantity_available > 0",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let purchases = connection
        .query_row(
            "SELECT COUNT(*) FROM purchase_lists WHERE status = 'waiting'",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let builds = connection
        .query_row(
            "SELECT COUNT(*) FROM build_orders
             WHERE status IN ('planned', 'reserved', 'in_progress')",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    Ok((parts, stock, purchases, builds))
}

fn text_table(raw: &str, headers: &[&str], empty_message: &str) -> String {
    if raw.trim().is_empty() || raw.starts_with("No ") {
        return format!("<div class=\"empty\">{}</div>", escape_html(empty_message));
    }
    let mut html = String::from("<div class=\"table-wrap\"><table><thead><tr>");
    for header in headers {
        let _ = write!(html, "<th>{}</th>", escape_html(header));
    }
    html.push_str("</tr></thead><tbody>");
    for row in raw.lines() {
        html.push_str("<tr>");
        for cell in row.split('\t') {
            let rendered = cell.parse::<f64>().ok().map_or_else(
                || escape_html(cell),
                |value| {
                    if (value - value.round()).abs() < f64::EPSILON {
                        format!("{value:.0}")
                    } else {
                        format!("{value:.3}")
                    }
                },
            );
            let _ = write!(html, "<td>{rendered}</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div>");
    html
}

fn row_menu(pt: bool, items: &str) -> String {
    let label = if pt {
        "Ações da linha"
    } else {
        "Row actions"
    };
    format!(
        "<details class=\"row-menu\"><summary aria-label=\"{label}\" title=\"{label}\">⋯</summary><div class=\"row-menu-panel\">{items}</div></details>"
    )
}

fn menu_link(href: &str, label: &str) -> String {
    format!(
        "<a class=\"menu-item\" href=\"{}\">{}</a>",
        escape_html(href),
        escape_html(label)
    )
}

fn menu_dialog_button(dialog_id: &str, label: &str) -> String {
    format!(
        "<button class=\"menu-item\" type=\"button\" data-open-dialog=\"{}\">{}</button>",
        escape_html(dialog_id),
        escape_html(label)
    )
}

fn menu_dialog_button_disabled(dialog_id: &str, label: &str, disabled: bool) -> String {
    format!(
        "<button class=\"menu-item\" type=\"button\" data-open-dialog=\"{}\"{}>{}</button>",
        escape_html(dialog_id),
        if disabled { " disabled" } else { "" },
        escape_html(label)
    )
}

fn menu_form(action: &str, hidden: &str, label: &str, danger: bool) -> String {
    format!(
        "<form class=\"menu-form\" method=\"post\" action=\"{}\">{hidden}<button class=\"menu-item{}\" type=\"submit\">{}</button></form>",
        escape_html(action),
        if danger { " danger" } else { "" },
        escape_html(label)
    )
}

fn action_dialog(id: &str, title: &str, pt: bool, form: &str) -> String {
    let close = if pt { "Fechar" } else { "Close" };
    format!(
        "<dialog class=\"modal\" id=\"{}\"><div class=\"modal-header\"><h2>{}</h2><button class=\"modal-close\" type=\"button\" aria-label=\"{close}\" data-close-dialog>×</button></div>{form}</dialog>",
        escape_html(id),
        escape_html(title),
    )
}

fn parts_table(rows: &[ApiPart], pt: bool) -> String {
    if rows.is_empty() {
        return format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhum componente cadastrado."
            } else {
                "No components found."
            }
        );
    }
    let mut html = String::from("<div class=\"table-wrap\"><table><thead><tr>");
    for header in [
        if pt { "Componente" } else { "Part number" },
        if pt {
            "Código empresa"
        } else {
            "Company code"
        },
        if pt { "Fabricante" } else { "Manufacturer" },
        if pt {
            "Código fabricante"
        } else {
            "Manufacturer code"
        },
        if pt { "Descrição" } else { "Description" },
        if pt { "Valor" } else { "Value" },
        "Footprint",
        "Symbol",
        if pt { "Moeda" } else { "Currency" },
        if pt { "Ações" } else { "Actions" },
    ] {
        let _ = write!(html, "<th>{header}</th>");
    }
    html.push_str("</tr></thead><tbody>");
    for row in rows {
        let open_href = format!("/parts/view?part={}", row.part_number);
        let edit_href = format!("/parts/view?part={}#component-edit", row.part_number);
        let actions = format!(
            "{}{}",
            menu_link(&open_href, if pt { "Abrir" } else { "Open" }),
            menu_link(&edit_href, if pt { "Editar" } else { "Edit" })
        );
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} {}</td><td>{}</td><td>{}</td><td>{}</td>\
             <td class=\"row-actions\">{}</td></tr>",
            escape_html(&row.part_number),
            escape_html(&row.company_part_number),
            escape_html(&row.manufacturer),
            escape_html(&row.manufacturer_part_number),
            escape_html(&row.description),
            escape_html(row.value.as_deref().unwrap_or("")),
            escape_html(row.unit.as_deref().unwrap_or("")),
            escape_html(row.footprint.as_deref().unwrap_or("")),
            escape_html(row.symbol.as_deref().unwrap_or("")),
            escape_html(&row.currency),
            row_menu(pt, &actions)
        );
    }
    html.push_str("</tbody></table></div>");
    html
}

fn report_table(raw: &str, headers: &[&str], empty_message: &str) -> String {
    let body = raw.lines().skip(1).collect::<Vec<_>>().join("\n");
    text_table(&body, headers, empty_message)
}

#[allow(clippy::too_many_lines)]
async fn index(State(state): State<Arc<AppState>>) -> ResultHtml {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let connection = connection(&state)?;
    let metrics = dashboard_metrics(&connection)?;
    let open = if pt { "Abrir" } else { "Open" };
    let overview = format!(
        "<div class=\"table-wrap\"><table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{}</th></tr></thead><tbody>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td class=\"row-actions\">{}</td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td class=\"row-actions\">{}</td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td class=\"row-actions\">{}</td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td class=\"row-actions\">{}</td></tr>\
         </tbody></table></div>",
        if pt { "Módulo" } else { "Module" },
        if pt { "Estado" } else { "Status" },
        if pt { "Quantidade" } else { "Count" },
        if pt { "Ações" } else { "Actions" },
        if pt { "Componentes" } else { "Components" },
        if pt {
            "Catálogo ativo"
        } else {
            "Catalog ready"
        },
        metrics.0,
        row_menu(pt, &menu_link("/parts", open)),
        if pt { "Estoque" } else { "Stock" },
        if pt {
            "Itens disponíveis"
        } else {
            "Available items"
        },
        metrics.1,
        row_menu(pt, &menu_link("/stock", open)),
        if pt { "Compras" } else { "Purchasing" },
        if pt { "Listas abertas" } else { "Open lists" },
        metrics.2,
        row_menu(pt, &menu_link("/boards", open)),
        if pt { "Montagens" } else { "Builds" },
        if pt { "Ordens ativas" } else { "Active orders" },
        metrics.3,
        row_menu(pt, &menu_link("/reports/build", open)),
    );
    let daily_backups = crate::transfer::daily_backups(&state.data_dir);
    let mut daily_backup_options = String::new();
    for backup in &daily_backups {
        let label = backup
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let _ = write!(
            daily_backup_options,
            "<option value=\"{}\">{}</option>",
            escape_html(&backup.to_string_lossy()),
            escape_html(label)
        );
    }
    let daily_restore = if daily_backups.is_empty() {
        format!(
            "<p class=\"empty\">{}</p>",
            if pt {
                "Nenhum backup diário disponível."
            } else {
                "No daily backups available."
            }
        )
    } else {
        format!(
            "<label>{}<select name=\"input\" required>{daily_backup_options}</select></label>
             <button class=\"danger\" type=\"submit\">{}</button>",
            if pt {
                "Backup diário para restaurar"
            } else {
                "Daily backup to restore"
            },
            if pt {
                "Restaurar backup diário"
            } else {
                "Restore daily backup"
            }
        )
    };
    Ok(Html(page(
        &state,
        if pt { "Painel" } else { "Dashboard" },
        &format!(
            "<p>{}</p>{}
             <div class=\"grid\">
             <section class=\"card\"><h2>{}</h2><p>{}</p>
               <a href=\"/parts\">{}</a> · <a href=\"/stock\">{}</a> · <a href=\"/boards\">{}</a>
             </section>
             <section class=\"card\"><h2>{}</h2><p>{}</p>
               <a class=\"button\" href=\"/parts#new-part\">{}</a>
             </section>
             <section class=\"card\"><h2>{}</h2><form method=\"post\" action=\"/export\">
               <label>{}<select name=\"format\">
                 <option value=\"json\">JSON</option>
                 <option value=\"csv\">{}</option>
                 <option value=\"stock-csv\">{}</option>
               </select></label>
               <label>{}<input name=\"output\" required></label>
               <button type=\"submit\">{}</button>
             </form></section>
             <section class=\"card\"><h2>{}</h2><form method=\"post\" action=\"/backup\">
               <label>{}<input name=\"output\" required></label>
               <button class=\"confirm-button\" type=\"submit\">{}</button>
             </form></section>
             <section class=\"card\"><h2>{}</h2><form method=\"post\" action=\"/restore\">
               {daily_restore}
             </form>
             <form method=\"post\" action=\"/restore\">
               <label>{}<input name=\"input\" required></label>
               <button class=\"danger\" type=\"submit\">{}</button>
             </form></section></div>",
            if pt {
                "Banco de dados local e modo offline ativo."
            } else {
                "Local database and offline mode are active."
            },
            overview,
            if pt {
                "Cadastros e operações"
            } else {
                "Catalog and operations"
            },
            if pt {
                "Acesse rapidamente os módulos do seu estoque."
            } else {
                "Quick access to your inventory modules."
            },
            if pt { "Componentes" } else { "Parts" },
            if pt { "Estoque" } else { "Stock" },
            if pt {
                "Placas e BOMs"
            } else {
                "Boards and BOMs"
            },
            if pt {
                "Novo componente"
            } else {
                "New component"
            },
            if pt {
                "Abra o cadastro completo no módulo de componentes."
            } else {
                "Open the complete form in the parts module."
            },
            if pt {
                "Cadastrar componente"
            } else {
                "Add component"
            },
            if pt { "Exportar dados" } else { "Export data" },
            if pt { "Formato" } else { "Format" },
            if pt {
                "CSV de componentes"
            } else {
                "Components CSV"
            },
            if pt { "CSV de estoque" } else { "Stock CSV" },
            if pt {
                "Caminho do arquivo de saída"
            } else {
                "Output file path"
            },
            if pt { "Exportar" } else { "Export" },
            if pt { "Criar backup" } else { "Create backup" },
            if pt {
                "Caminho do arquivo de backup"
            } else {
                "Backup output path"
            },
            if pt { "Criar backup" } else { "Create backup" },
            if pt {
                "Restaurar backup"
            } else {
                "Restore backup"
            },
            if pt {
                "Caminho do backup de entrada"
            } else {
                "Backup input path"
            },
            if pt { "Restaurar" } else { "Restore" },
        ),
    )))
}

#[allow(clippy::too_many_lines)]
async fn parts(State(state): State<Arc<AppState>>, Query(query): Query<SearchQuery>) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (rows, page_info) = load_parts_page(&connection, query.search.as_deref(), pagination)?;
    let table = format!(
        "{}{}",
        parts_table(&rows, pt),
        pagination_nav(pt, "/parts", query.search.as_deref(), None, page_info)
    );
    let new_component_panel = format!(
        "<details class=\"panel\" id=\"new-part\" open><summary>{}</summary>
         <form method=\"post\" action=\"/parts/add\">
           <label>{}<input name=\"part_number\" required></label>
           <label>{}<input name=\"company_part_number\" required></label>
           <label>{}<input name=\"manufacturer\" required></label>
           <label>{}<input name=\"manufacturer_part_number\" required></label>
           <label>{}<input name=\"description\" required></label>
           <label>{}<input name=\"category\"></label>
           <label>{}<input name=\"footprint\"></label>
           <label>{}<input name=\"symbol\"></label>
           <label>{}<input name=\"value\"></label>
           <label>{}<input name=\"unit\"></label>
           <label>{}<input name=\"currency\" value=\"BRL\" maxlength=\"3\"></label>
           <label>{}<input name=\"alias_value\"></label>
           <label>{}<input name=\"alias_kind\" value=\"datasheet\"></label>
           <label>{}<input name=\"reference_type\"></label>
           <label>{}<input name=\"reference_title\"></label>
           <label>{}<input name=\"reference_url\" type=\"url\"></label>
           <label>{}<input name=\"reference_local_path\"></label>
           <label>{}<input name=\"reference_description\"></label>
           <label>{}<input name=\"parameter_name\"></label>
           <label>{}<input name=\"parameter_value\"></label>
           <label>{}<input name=\"parameter_unit\"></label>
           <label>{}<input name=\"parameter_tolerance\"></label>
           <label>{}<input name=\"tag\"></label>
           <button type=\"submit\">{}</button>
         </form></details>",
        if pt {
            "Novo componente"
        } else {
            "New component"
        },
        if pt {
            "Código interno"
        } else {
            "Internal part number"
        },
        if pt {
            "Código da empresa"
        } else {
            "Company part number"
        },
        if pt { "Fabricante" } else { "Manufacturer" },
        if pt {
            "Código do fabricante"
        } else {
            "Manufacturer part number"
        },
        if pt { "Descrição" } else { "Description" },
        if pt { "Categoria" } else { "Category" },
        "Footprint",
        "Symbol",
        if pt { "Valor" } else { "Value" },
        if pt { "Unidade do valor" } else { "Value unit" },
        if pt { "Moeda" } else { "Currency" },
        if pt {
            "Alias (opcional)"
        } else {
            "Alias (optional)"
        },
        if pt { "Tipo do alias" } else { "Alias kind" },
        if pt {
            "Tipo de referência"
        } else {
            "Reference type"
        },
        if pt {
            "Título da referência"
        } else {
            "Reference title"
        },
        if pt {
            "URL da referência"
        } else {
            "Reference URL"
        },
        if pt { "Caminho local" } else { "Local path" },
        if pt {
            "Descrição da referência"
        } else {
            "Reference description"
        },
        if pt {
            "Nome do parâmetro"
        } else {
            "Parameter name"
        },
        if pt {
            "Valor do parâmetro"
        } else {
            "Parameter value"
        },
        if pt { "Unidade" } else { "Unit" },
        if pt { "Tolerância" } else { "Tolerance" },
        "Tag",
        if pt {
            "Confirmar cadastro"
        } else {
            "Confirm registration"
        },
    );
    let export_panel = action_panel(
        if pt { "Exportar CSV" } else { "Export CSV" },
        &format!(
            "<form method=\"post\" action=\"/export\">
               <input type=\"hidden\" name=\"format\" value=\"csv\">
               <label>{}<input name=\"output\" required></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt {
                "Caminho do CSV"
            } else {
                "CSV output path"
            },
            if pt { "Exportar" } else { "Export" }
        ),
    );
    Ok(Html(page(
        &state,
        if pt { "Componentes" } else { "Parts" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><form class=\"inline\" method=\"get\" action=\"/parts\">
               <input name=\"search\" placeholder=\"{}\" value=\"{}\"><button type=\"submit\">{}</button>
             </form></div>
             <div class=\"grid\">
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/parts/import\">
               <label>{}<input name=\"file\" required></label>
               <button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/parts/import-upload\" enctype=\"multipart/form-data\">
               <label>{}<input name=\"file\" type=\"file\" accept=\".csv\" required></label>
               <button type=\"submit\">{}</button>
             </form></details>{}</div>
             {}
             {}
             <p class=\"muted\">{}</p>",
            if pt {
                "Catálogo de componentes"
            } else {
                "Component catalog"
            },
            if pt {
                "Pesquisar componente..."
            } else {
                "Search component..."
            },
            escape_html(query.search.as_deref().unwrap_or("")),
            if pt { "Pesquisar" } else { "Search" },
            if pt {
                "Importar componentes por caminho"
            } else {
                "Import components by path"
            },
            if pt { "Arquivo CSV" } else { "CSV file" },
            if pt { "Importar" } else { "Import" },
            if pt {
                "Importar componentes por upload"
            } else {
                "Import components by upload"
            },
            if pt { "Arquivo CSV" } else { "CSV file" },
            if pt { "Importar" } else { "Import" },
            export_panel,
            table,
            new_component_panel,
            if pt {
                "Use Abrir na tabela para consultar e editar aliases, referências, parâmetros e tags."
            } else {
                "Use Open in the table to view and edit aliases, references, parameters and tags."
            },
        ),
    )))
}

#[allow(clippy::too_many_lines)]
async fn part_view(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PartViewQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let part = connection
        .query_row(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description, p.category,
                    p.value, p.unit, p.footprint, p.symbol, p.currency
             FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.part_number = ?1",
            [&query.part],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, String>(10)?,
                ))
            },
        )
        .map_err(operation_error)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let (
        part_number,
        company,
        manufacturer,
        mpn,
        description,
        category,
        value,
        unit,
        footprint,
        symbol,
        currency,
    ) = part;
    let mut body = format!(
        "<p><a href=\"/parts\">← {}</a></p>
         <section class=\"card\" id=\"component-edit\"><h2>{}</h2>
         <form method=\"post\" action=\"/parts/update\">
           <input type=\"hidden\" name=\"part\" value=\"{}\">
           <label>{}<input name=\"company_part_number\" value=\"{}\" required></label>
           <label>{}<input name=\"manufacturer\" value=\"{}\" required></label>
           <label>{}<input name=\"manufacturer_part_number\" value=\"{}\" required></label>
           <label>{}<input name=\"description\" value=\"{}\" required></label>
           <label>{}<input name=\"category\" value=\"{}\"></label>
           <label>{}<input name=\"value\" value=\"{}\"></label>
           <label>{}<input name=\"unit\" value=\"{}\"></label>
           <label>{}<input name=\"footprint\" value=\"{}\"></label>
           <label>Symbol<input name=\"symbol\" value=\"{}\"></label>
           <label>{}<input name=\"currency\" value=\"{}\" maxlength=\"3\" required></label>
           <button type=\"submit\">{}</button>
         </form></section>",
        if pt {
            "Voltar aos componentes"
        } else {
            "Back to parts"
        },
        escape_html(&part_number),
        escape_html(&part_number),
        if pt {
            "Código empresa"
        } else {
            "Company code"
        },
        escape_html(&company),
        if pt { "Fabricante" } else { "Manufacturer" },
        escape_html(&manufacturer),
        if pt {
            "Código fabricante"
        } else {
            "Manufacturer code"
        },
        escape_html(&mpn),
        if pt { "Descrição" } else { "Description" },
        escape_html(&description),
        if pt { "Categoria" } else { "Category" },
        escape_html(category.as_deref().unwrap_or("")),
        if pt { "Valor" } else { "Value" },
        escape_html(value.as_deref().unwrap_or("")),
        if pt { "Unidade do valor" } else { "Value unit" },
        escape_html(unit.as_deref().unwrap_or("")),
        "Footprint",
        escape_html(footprint.as_deref().unwrap_or("")),
        escape_html(symbol.as_deref().unwrap_or("")),
        if pt { "Moeda" } else { "Currency" },
        escape_html(&currency),
        if pt {
            "Salvar componente"
        } else {
            "Save component"
        },
    );

    let part_attribute = escape_html(&part_number);
    let _ = write!(
        body,
        "<section class=\"card\" id=\"component-enrich\"><h2>{}</h2>
         <p class=\"muted\">{}</p>
         <form method=\"post\" action=\"/parts/lookup\">
           <input type=\"hidden\" name=\"part\" value=\"{}\">
           <label>MPN<input name=\"mpn\" value=\"{}\" required></label>
           <button type=\"submit\">{}</button>
         </form></section>",
        if pt {
            "Consultar distribuidores"
        } else {
            "Look up distributors"
        },
        if pt {
            "A consulta exibe os dados retornados para revisão antes de aplicar ao componente."
        } else {
            "Lookup shows returned data for review before applying it to the component."
        },
        escape_html(&part_number),
        escape_html(&mpn),
        if pt { "Consultar" } else { "Look up" },
    );
    let delete_label = if pt { "Excluir" } else { "Delete" };
    let edit_label = if pt { "Editar" } else { "Edit" };
    let mut metadata_dialogs = String::new();
    let mut aliases = String::new();
    let mut statement = connection
        .prepare(
            "SELECT id, value, kind FROM part_aliases
             WHERE part_id = (SELECT id FROM parts WHERE part_number = ?1)
             ORDER BY value",
        )
        .map_err(operation_error)?;
    for row in statement
        .query_map([&part_number], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (id, value, kind) = row.map_err(operation_error)?;
        let dialog_id = format!("alias-edit-{id}");
        let form = format!(
            "<form method=\"post\" action=\"/parts/alias/update\">
               <input type=\"hidden\" name=\"id\" value=\"{id}\">
               <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
               <label>Alias<input name=\"value\" value=\"{}\" required></label>
               <label>{}<input name=\"kind\" value=\"{}\" required></label>
               <button type=\"submit\">{}</button>
             </form>",
            escape_html(&value),
            if pt { "Tipo" } else { "Kind" },
            escape_html(&kind),
            if pt { "Salvar" } else { "Save" }
        );
        metadata_dialogs.push_str(&action_dialog(
            &dialog_id,
            if pt { "Editar alias" } else { "Edit alias" },
            pt,
            &form,
        ));
        let hidden = format!(
            "<input type=\"hidden\" name=\"id\" value=\"{id}\">
             <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">"
        );
        let actions = format!(
            "{}{}",
            menu_dialog_button(&dialog_id, edit_label),
            menu_form("/parts/alias/delete", &hidden, delete_label, true)
        );
        let _ = write!(
            aliases,
            "<tr><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&value),
            escape_html(&kind),
            row_menu(pt, &actions)
        );
    }

    let mut parameters = String::new();
    let mut statement = connection
        .prepare(
            "SELECT id, name, value, unit, tolerance FROM part_parameters
             WHERE part_id = (SELECT id FROM parts WHERE part_number = ?1)
             ORDER BY name",
        )
        .map_err(operation_error)?;
    for row in statement
        .query_map([&part_number], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (id, name, value, unit, tolerance) = row.map_err(operation_error)?;
        let dialog_id = format!("parameter-edit-{id}");
        let form = format!(
            "<form method=\"post\" action=\"/parts/parameter/update\">
               <input type=\"hidden\" name=\"id\" value=\"{id}\">
               <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
               <label>{}<input name=\"name\" value=\"{}\" required></label>
               <label>{}<input name=\"value\" value=\"{}\" required></label>
               <label>{}<input name=\"unit\" value=\"{}\"></label>
               <label>{}<input name=\"tolerance\" value=\"{}\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Nome" } else { "Name" },
            escape_html(&name),
            if pt { "Valor" } else { "Value" },
            escape_html(&value),
            if pt { "Unidade" } else { "Unit" },
            escape_html(unit.as_deref().unwrap_or("")),
            if pt { "Tolerância" } else { "Tolerance" },
            escape_html(tolerance.as_deref().unwrap_or("")),
            if pt { "Salvar" } else { "Save" }
        );
        metadata_dialogs.push_str(&action_dialog(
            &dialog_id,
            if pt {
                "Editar parâmetro"
            } else {
                "Edit parameter"
            },
            pt,
            &form,
        ));
        let hidden = format!(
            "<input type=\"hidden\" name=\"id\" value=\"{id}\">
             <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">"
        );
        let actions = format!(
            "{}{}",
            menu_dialog_button(&dialog_id, edit_label),
            menu_form("/parts/parameter/delete", &hidden, delete_label, true)
        );
        let _ = write!(
            parameters,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&name),
            escape_html(&value),
            escape_html(unit.as_deref().unwrap_or("")),
            escape_html(tolerance.as_deref().unwrap_or("")),
            row_menu(pt, &actions)
        );
    }

    let mut tags = String::new();
    let mut statement = connection
        .prepare(
            "SELECT tag FROM part_tags
             WHERE part_id = (SELECT id FROM parts WHERE part_number = ?1)
             ORDER BY tag",
        )
        .map_err(operation_error)?;
    for (index, row) in statement
        .query_map([&part_number], |row| row.get::<_, String>(0))
        .map_err(operation_error)?
        .enumerate()
    {
        let tag = row.map_err(operation_error)?;
        let dialog_id = format!("tag-edit-{index}");
        let form = format!(
            "<form method=\"post\" action=\"/parts/tag/update\">
               <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
               <input type=\"hidden\" name=\"old_tag\" value=\"{}\">
               <label>Tag<input name=\"tag\" value=\"{}\" required></label>
               <button type=\"submit\">{}</button>
             </form>",
            escape_html(&tag),
            escape_html(&tag),
            if pt { "Salvar" } else { "Save" }
        );
        metadata_dialogs.push_str(&action_dialog(
            &dialog_id,
            if pt { "Editar tag" } else { "Edit tag" },
            pt,
            &form,
        ));
        let hidden = format!(
            "<input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
             <input type=\"hidden\" name=\"tag\" value=\"{}\">",
            escape_html(&tag)
        );
        let actions = format!(
            "{}{}",
            menu_dialog_button(&dialog_id, edit_label),
            menu_form("/parts/tag/delete", &hidden, delete_label, true)
        );
        let _ = write!(
            tags,
            "<tr><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&tag),
            row_menu(pt, &actions)
        );
    }

    let mut references = String::new();
    let mut statement = connection
        .prepare(
            "SELECT r.id, r.reference_type, r.title, r.url, r.local_path, r.description
             FROM catalog_references r
             JOIN part_references pr ON pr.reference_id = r.id
             JOIN parts p ON p.id = pr.part_id
             WHERE p.part_number = ?1 ORDER BY r.title",
        )
        .map_err(operation_error)?;
    for row in statement
        .query_map([&part_number], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (id, reference_type, title, url, local_path, reference_description) =
            row.map_err(operation_error)?;
        let dialog_id = format!("reference-edit-{id}");
        let form = format!(
            "<form method=\"post\" action=\"/parts/reference/update\">
               <input type=\"hidden\" name=\"id\" value=\"{id}\">
               <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
               <label>{}<input name=\"reference_type\" value=\"{}\" required></label>
               <label>{}<input name=\"title\" value=\"{}\" required></label>
               <label>URL<input name=\"url\" value=\"{}\"></label>
               <label>{}<input name=\"local_path\" value=\"{}\"></label>
               <label>{}<input name=\"description\" value=\"{}\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Tipo" } else { "Type" },
            escape_html(&reference_type),
            if pt { "Título" } else { "Title" },
            escape_html(&title),
            escape_html(url.as_deref().unwrap_or("")),
            if pt { "Caminho local" } else { "Local path" },
            escape_html(local_path.as_deref().unwrap_or("")),
            if pt { "Descrição" } else { "Description" },
            escape_html(reference_description.as_deref().unwrap_or("")),
            if pt { "Salvar" } else { "Save" }
        );
        metadata_dialogs.push_str(&action_dialog(
            &dialog_id,
            if pt {
                "Editar referência"
            } else {
                "Edit reference"
            },
            pt,
            &form,
        ));
        let hidden = format!(
            "<input type=\"hidden\" name=\"id\" value=\"{id}\">
             <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">"
        );
        let actions = format!(
            "{}{}",
            menu_dialog_button(&dialog_id, edit_label),
            menu_form("/parts/reference/delete", &hidden, delete_label, true)
        );
        let _ = write!(
            references,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&reference_type),
            escape_html(&title),
            escape_html(url.as_deref().unwrap_or("—")),
            escape_html(local_path.as_deref().unwrap_or("—")),
            escape_html(reference_description.as_deref().unwrap_or("—")),
            row_menu(pt, &actions)
        );
    }

    let add_panels = format!(
        "{}{}{}{}",
        action_panel(
            if pt { "Adicionar alias" } else { "Add alias" },
            &format!(
                "<form method=\"post\" action=\"/aliases/add\">
                   <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
                   <label>{}<input name=\"value\" required></label>
                   <label>{}<input name=\"kind\" value=\"datasheet\"></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                "Alias",
                if pt { "Tipo" } else { "Kind" },
                if pt { "Adicionar alias" } else { "Add alias" }
            ),
        ),
        action_panel(
            if pt {
                "Adicionar parâmetro"
            } else {
                "Add parameter"
            },
            &format!(
                "<form method=\"post\" action=\"/parameters/add\">
                   <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
                   <label>{}<input name=\"name\" required></label>
                   <label>{}<input name=\"value\" required></label>
                   <label>{}<input name=\"unit\"></label>
                   <label>{}<input name=\"tolerance\"></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                if pt { "Nome" } else { "Name" },
                if pt { "Valor" } else { "Value" },
                if pt { "Unidade" } else { "Unit" },
                if pt { "Tolerância" } else { "Tolerance" },
                if pt {
                    "Adicionar parâmetro"
                } else {
                    "Add parameter"
                }
            ),
        ),
        action_panel(
            if pt { "Adicionar tag" } else { "Add tag" },
            &format!(
                "<form method=\"post\" action=\"/tags/add\">
                   <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
                   <label>{}<input name=\"tag\" required></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                "Tag",
                if pt { "Adicionar tag" } else { "Add tag" }
            ),
        ),
        action_panel(
            if pt {
                "Adicionar referência"
            } else {
                "Add reference"
            },
            &format!(
                "<form method=\"post\" action=\"/references/add\">
                   <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
                   <label>{}<input name=\"reference_type\" value=\"datasheet\" required></label>
                   <label>{}<input name=\"title\" required></label>
                   <label>URL<input name=\"url\" type=\"url\"></label>
                   <label>{}<input name=\"local_path\"></label>
                   <label>{}<input name=\"description\"></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                if pt { "Tipo" } else { "Type" },
                if pt { "Título" } else { "Title" },
                if pt { "Caminho local" } else { "Local path" },
                if pt { "Descrição" } else { "Description" },
                if pt {
                    "Adicionar referência"
                } else {
                    "Add reference"
                }
            ),
        ),
    );
    let _ = write!(body, "{add_panels}");
    let empty = if pt {
        "Nenhum registro."
    } else {
        "No records."
    };
    let actions_header = if pt { "Ações" } else { "Actions" };
    let empty_aliases = format!("<tr><td colspan=\"3\">{empty}</td></tr>");
    let empty_parameters = format!("<tr><td colspan=\"5\">{empty}</td></tr>");
    let empty_tags = format!("<tr><td colspan=\"2\">{empty}</td></tr>");
    let empty_references = format!("<tr><td colspan=\"6\">{empty}</td></tr>");
    let _ = write!(
        body,
        "<section class=\"grid\">
         <section class=\"card\"><h3>Aliases</h3><table><thead><tr><th>Alias</th><th>{}</th><th class=\"no-sort\">{actions_header}</th></tr></thead><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>{}</h3><table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{actions_header}</th></tr></thead><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>Tags</h3><table><thead><tr><th>Tag</th><th class=\"no-sort\">{actions_header}</th></tr></thead><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>{}</h3><table><thead><tr><th>{}</th><th>{}</th><th>URL</th><th>{}</th><th>{}</th><th class=\"no-sort\">{actions_header}</th></tr></thead><tbody>{}</tbody></table></section>
         </section>{metadata_dialogs}",
        if pt { "Tipo" } else { "Kind" },
        if aliases.is_empty() { &empty_aliases } else { &aliases },
        if pt { "Parâmetros" } else { "Parameters" },
        if pt { "Nome" } else { "Name" },
        if pt { "Valor" } else { "Value" },
        if pt { "Unidade" } else { "Unit" },
        if pt { "Tolerância" } else { "Tolerance" },
        if parameters.is_empty() { &empty_parameters } else { &parameters },
        if tags.is_empty() { &empty_tags } else { &tags },
        if pt { "Referências" } else { "References" },
        if pt { "Tipo" } else { "Type" },
        if pt { "Título" } else { "Title" },
        if pt { "Caminho local" } else { "Local path" },
        if pt { "Descrição" } else { "Description" },
        if references.is_empty() { &empty_references } else { &references },
    );
    let _ = write!(
        body,
        "<section class=\"card\"><h3>{}</h3><form class=\"inline-form\" method=\"post\" action=\"/parts/delete\">
         <input type=\"hidden\" name=\"part\" value=\"{part_attribute}\">
         <button class=\"danger\" type=\"submit\">{delete_label}</button></form></section>",
        if pt { "Excluir componente" } else { "Delete component" }
    );
    Ok(Html(page(
        &state,
        if pt {
            "Detalhe do componente"
        } else {
            "Component detail"
        },
        &body,
    )))
}

fn part_bundle_from_form(form: PartForm) -> Result<catalog::PartBundleInput> {
    let alias = form
        .alias_value
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            (
                value,
                form.alias_kind
                    .clone()
                    .filter(|kind| !kind.trim().is_empty())
                    .unwrap_or_else(|| "other".to_owned()),
            )
        });
    let reference = match (
        form.reference_type.filter(|value| !value.trim().is_empty()),
        form.reference_title
            .filter(|value| !value.trim().is_empty()),
    ) {
        (None, None) => None,
        (Some(reference_type), Some(title)) => {
            let url = form.reference_url.filter(|value| !value.trim().is_empty());
            let local_path = form
                .reference_local_path
                .filter(|value| !value.trim().is_empty());
            if url.is_none() && local_path.is_none() {
                return Err(AppError::InvalidArguments(
                    "a reference needs a URL or local path".to_owned(),
                ));
            }
            Some((
                reference_type,
                title,
                url,
                local_path,
                form.reference_description
                    .filter(|value| !value.trim().is_empty()),
            ))
        }
        _ => {
            return Err(AppError::InvalidArguments(
                "reference type and title must be provided together".to_owned(),
            ));
        }
    };
    let parameter = match (
        form.parameter_name.filter(|value| !value.trim().is_empty()),
        form.parameter_value
            .filter(|value| !value.trim().is_empty()),
    ) {
        (None, None) => None,
        (Some(name), Some(value)) => Some((
            name,
            value,
            form.parameter_unit.filter(|unit| !unit.trim().is_empty()),
            form.parameter_tolerance
                .filter(|tolerance| !tolerance.trim().is_empty()),
        )),
        _ => {
            return Err(AppError::InvalidArguments(
                "parameter name and value must be provided together".to_owned(),
            ));
        }
    };
    Ok(catalog::PartBundleInput {
        part: catalog::PartInput {
            part_number: form.part_number,
            company_part_number: form.company_part_number,
            manufacturer: form.manufacturer,
            manufacturer_part_number: form.manufacturer_part_number,
            description: form.description,
            category: form.category,
            value: form.value,
            unit: form.unit,
            footprint: form.footprint,
            symbol: form.symbol,
        },
        currency: form
            .currency
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.to_uppercase()),
        alias,
        reference,
        parameter,
        tag: form.tag.filter(|value| !value.trim().is_empty()),
    })
}

fn part_update_input(form: PartUpdateForm) -> catalog::PartUpdateInput {
    let currency = form
        .currency
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.to_uppercase());
    catalog::PartUpdateInput {
        identifier: form.part.clone(),
        part_number: Some(form.part),
        company_part_number: Some(form.company_part_number),
        manufacturer: Some(form.manufacturer),
        manufacturer_part_number: Some(form.manufacturer_part_number),
        description: Some(form.description),
        category: form.category,
        value: form.value,
        unit: form.unit,
        footprint: form.footprint,
        symbol: form.symbol,
        currency,
    }
}

fn export_data_file(
    data_dir: &std::path::Path,
    format: &str,
    output: &std::path::Path,
) -> Result<String> {
    match format.trim().to_ascii_lowercase().as_str() {
        "json" => crate::transfer::export_json(data_dir, output),
        "csv" => crate::transfer::export_components_csv(data_dir, output),
        "stock-csv" => crate::transfer::export_stock_csv(data_dir, output),
        _ => Err(AppError::InvalidArguments(
            "supported export formats are json, csv and stock-csv".to_owned(),
        )),
    }
}

async fn add_part(State(state): State<Arc<AppState>>, Form(form): Form<PartForm>) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::add_part_bundle(&connection, &part_bundle_from_form(form)?)?;
    Ok(maintenance_page(&state, "/parts", &message))
}

async fn import_parts_path(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ImportPathForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::import_parts(
        &connection,
        &catalog::PartImportInput {
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(maintenance_page(&state, "/parts", &message))
}

async fn read_single_upload(mut multipart: Multipart) -> Result<(Option<String>, Vec<u8>)> {
    let mut file_name = None;
    let mut file_bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(operation_error)? {
        match field.name() {
            Some("file") => {
                file_name = field.file_name().map(str::to_owned);
                file_bytes = Some(field.bytes().await.map_err(operation_error)?);
            }
            Some(name) => {
                return Err(AppError::InvalidArguments(format!(
                    "unexpected upload field: {name}"
                )));
            }
            None => {
                return Err(AppError::InvalidArguments(
                    "upload field has no name".to_owned(),
                ));
            }
        }
    }
    let file_bytes = file_bytes
        .ok_or_else(|| AppError::InvalidArguments("upload is missing file".to_owned()))?;
    if file_bytes.is_empty() {
        return Err(AppError::InvalidArguments(
            "uploaded file is empty".to_owned(),
        ));
    }
    Ok((file_name, file_bytes.to_vec()))
}

fn upload_extension(file_name: Option<&str>) -> Option<String> {
    file_name
        .and_then(|name| std::path::Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
}

fn write_upload_temp(state: &AppState, extension: &str, bytes: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(&state.data_dir).map_err(operation_error)?;
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(operation_error)?
        .as_nanos();
    let path = state.data_dir.join(format!(
        ".partnest-upload-{}-{suffix}.{extension}",
        std::process::id()
    ));
    std::fs::write(&path, bytes).map_err(operation_error)?;
    Ok(path)
}

async fn import_parts_upload(
    State(state): State<Arc<AppState>>,
    multipart: Multipart,
) -> ResultHtml {
    let (file_name, bytes) = read_single_upload(multipart).await?;
    let extension = match upload_extension(file_name.as_deref()) {
        None => "csv",
        Some(extension) if extension == "csv" => "csv",
        Some(_) => {
            return Err(AppError::Operation(
                "component import file must have a .csv extension".to_owned(),
            ));
        }
    };
    let path = write_upload_temp(&state, extension, &bytes)?;
    let connection = connection(&state)?;
    let result = catalog::import_parts(
        &connection,
        &catalog::PartImportInput { file: path.clone() },
    );
    let _ = std::fs::remove_file(&path);
    let message = result?;
    Ok(maintenance_page(&state, "/parts", &message))
}

async fn import_stock_path(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ImportPathForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = inventory::import_stock(
        &connection,
        &inventory::StockImportInput {
            file: PathBuf::from(form.file),
        },
    )?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn import_stock_upload(
    State(state): State<Arc<AppState>>,
    multipart: Multipart,
) -> ResultHtml {
    let (file_name, bytes) = read_single_upload(multipart).await?;
    let extension = match upload_extension(file_name.as_deref()) {
        Some(extension) if extension == "csv" || extension == "xml" => extension,
        Some(_) => {
            return Err(AppError::Operation(
                "stock import file must have a .csv or .xml extension".to_owned(),
            ));
        }
        None => {
            if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<') {
                "xml".to_owned()
            } else {
                "csv".to_owned()
            }
        }
    };
    let path = write_upload_temp(&state, &extension, &bytes)?;
    let connection = connection(&state)?;
    let result = inventory::import_stock(
        &connection,
        &inventory::StockImportInput { file: path.clone() },
    );
    let _ = std::fs::remove_file(&path);
    let message = result?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn lookup_distributor(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PartLookupForm>,
) -> ResultHtml {
    {
        let connection = connection(&state)?;
        let _ = catalog::find_part_id(&connection, &form.part)?;
    }
    let lookup =
        lookup_distributors(form.mpn, state.data_dir.clone(), state.distributors.clone()).await?;
    if let Some(proposal) = lookup.proposal.as_ref() {
        Ok(review_proposal_page(&state, &form.part, proposal))
    } else {
        Ok(part_maintenance_page(
            &state,
            &form.part,
            &lookup.no_match_message(),
        ))
    }
}

async fn enrich_part(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PartEnrichForm>,
) -> ResultHtml {
    let PartEnrichForm {
        part,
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
    } = form;
    let parameters = parameters
        .as_deref()
        .map(parse_parameters_json)
        .transpose()?
        .unwrap_or_default();
    let proposal = distributors::proposal_from_enrich_fields(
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
    );
    let connection = connection(&state)?;
    let message = distributors::apply_proposal(&connection, &part, &proposal)?;
    Ok(part_maintenance_page(&state, &part, &message))
}

fn parse_parameters_json(value: &str) -> Result<Vec<distributors::DistributorParameter>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(value).map_err(|error| {
        AppError::InvalidArguments(format!("invalid distributor parameters: {error}"))
    })
}

fn parameters_json(parameters: &[distributors::DistributorParameter]) -> String {
    serde_json::to_string(parameters).unwrap_or_else(|_| "[]".to_owned())
}

fn review_proposal_page(
    state: &AppState,
    part: &str,
    proposal: &distributors::DistributorProposal,
) -> Html<String> {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let parameter_rows = if proposal.parameters.is_empty() {
        format!(
            "<tr><td colspan=\"2\">{}</td></tr>",
            if pt {
                "Nenhum parâmetro retornado."
            } else {
                "No parameters returned."
            }
        )
    } else {
        let mut rows = String::new();
        for parameter in &proposal.parameters {
            let _ = write!(
                rows,
                "<tr><td>{}</td><td>{}</td></tr>",
                escape_html(&parameter.name),
                escape_html(&parameter.value)
            );
        }
        rows
    };
    let body = format!(
        "<p><a href=\"/parts/view?part={}\">← {}</a></p>
         <section class=\"card\"><h2>{}</h2>
         <p>{}: <strong>{}</strong> · MPN: <strong>{}</strong></p>
         <form method=\"post\" action=\"/parts/enrich\">
           <input type=\"hidden\" name=\"part\" value=\"{}\">
           <input type=\"hidden\" name=\"mpn\" value=\"{}\">
           <input type=\"hidden\" name=\"distributor\" value=\"{}\">
           <input type=\"hidden\" name=\"reference_description\" value=\"{}\">
           <input type=\"hidden\" name=\"parameters\" value=\"{}\">
           <label>{}<input name=\"manufacturer\" value=\"{}\"></label>
           <label>{}<input name=\"description\" value=\"{}\"></label>
           <label>{}<input name=\"category\" value=\"{}\"></label>
           <label>{}<input name=\"footprint\" value=\"{}\"></label>
           <label>{}<input name=\"datasheet_url\" value=\"{}\"></label>
           <label>{}<input name=\"product_url\" value=\"{}\"></label>
           <button type=\"submit\">{}</button>
         </form>
         <h3>{}</h3>
         <table><thead><tr><th>{}</th><th>{}</th></tr></thead><tbody>{}</tbody></table>
         </section>",
        escape_html(part),
        if pt {
            "Voltar ao componente"
        } else {
            "Back to component"
        },
        if pt {
            "Revisar dados do distribuidor"
        } else {
            "Review distributor data"
        },
        if pt { "Distribuidor" } else { "Distributor" },
        escape_html(&proposal.distributor),
        escape_html(&proposal.mpn),
        escape_html(part),
        escape_html(&proposal.mpn),
        escape_html(&proposal.distributor),
        escape_html(proposal.reference_description.as_deref().unwrap_or("")),
        escape_html(&parameters_json(&proposal.parameters)),
        if pt { "Fabricante" } else { "Manufacturer" },
        escape_html(proposal.manufacturer.as_deref().unwrap_or("")),
        if pt { "Descrição" } else { "Description" },
        escape_html(proposal.description.as_deref().unwrap_or("")),
        if pt { "Categoria" } else { "Category" },
        escape_html(proposal.category.as_deref().unwrap_or("")),
        "Footprint",
        escape_html(proposal.footprint.as_deref().unwrap_or("")),
        if pt {
            "URL do datasheet"
        } else {
            "Datasheet URL"
        },
        escape_html(proposal.datasheet_url.as_deref().unwrap_or("")),
        if pt { "URL do produto" } else { "Product URL" },
        escape_html(proposal.product_url.as_deref().unwrap_or("")),
        if pt {
            "Aplicar dados revisados"
        } else {
            "Apply reviewed data"
        },
        if pt { "Parâmetros" } else { "Parameters" },
        if pt { "Nome" } else { "Name" },
        if pt { "Valor" } else { "Value" },
        parameter_rows,
    );
    Html(page(
        state,
        if pt {
            "Revisão de distribuidor"
        } else {
            "Distributor review"
        },
        &body,
    ))
}

async fn update_part(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PartUpdateForm>,
) -> ResultHtml {
    let part = form.part.clone();
    let connection = connection(&state)?;
    let message = catalog::update_part(&connection, &part_update_input(form))?;
    Ok(part_maintenance_page(&state, &part, &message))
}

async fn update_alias(
    State(state): State<Arc<AppState>>,
    Form(form): Form<AliasUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::update_alias(
        &connection,
        &catalog::AliasUpdateInput {
            id: form.id,
            part_identifier: form.part.clone(),
            value: form.value,
            kind: form.kind,
        },
    )?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn update_parameter(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ParameterUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::update_parameter(
        &connection,
        &catalog::ParameterUpdateInput {
            id: form.id,
            part_identifier: form.part.clone(),
            name: form.name,
            value: form.value,
            unit: form.unit,
            tolerance: form.tolerance,
        },
    )?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn update_tag(
    State(state): State<Arc<AppState>>,
    Form(form): Form<TagUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::update_tag(&connection, &form.part, &form.old_tag, &form.tag)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn update_reference(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ReferenceUpdateForm>,
) -> ResultHtml {
    let url = form.url.filter(|value| !value.trim().is_empty());
    let local_path = form.local_path.filter(|value| !value.trim().is_empty());
    if url.is_none() && local_path.is_none() {
        return Err(AppError::InvalidArguments(
            "a reference needs a URL or local path".to_owned(),
        ));
    }
    let part = form.part.clone();
    let connection = connection(&state)?;
    let message = catalog::update_reference(
        &connection,
        &catalog::ReferenceUpdateInput {
            id: form.id,
            part_identifier: form.part,
            reference_type: form.reference_type,
            title: form.title,
            url,
            local_path,
            description: form.description,
        },
    )?;
    Ok(part_maintenance_page(&state, &part, &message))
}

async fn delete_part(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PartDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::delete_part(&connection, &form.part)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts\">{}</a></p>",
            escape_html(&message),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar aos componentes"
            } else {
                "Back to parts"
            }
        ),
    )))
}

async fn delete_alias(
    State(state): State<Arc<AppState>>,
    Form(form): Form<AliasDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::delete_alias(&connection, &form.part, form.id)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn delete_parameter(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ParameterDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::delete_parameter(&connection, &form.part, form.id)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn delete_tag(
    State(state): State<Arc<AppState>>,
    Form(form): Form<TagDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::delete_tag(&connection, &form.part, &form.tag)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn delete_reference(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ReferenceDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::delete_reference(&connection, &form.part, form.id)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

fn part_maintenance_page(state: &AppState, part: &str, message: &str) -> Html<String> {
    Html(page(
        state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a data-back-link href=\"/parts/view?part={}\">{}</a></p>",
            escape_html(message),
            escape_html(part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    ))
}

async fn delete_stock_balance(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockBalanceDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = inventory::delete_stock_balance(&connection, &form.part, &form.location)?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn delete_stock_lot(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockLotDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = inventory::delete_stock_lot(&connection, form.lot_id)?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn delete_stock_movement(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockMovementDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = inventory::reverse_stock_movement(&connection, form.movement_id)?;
    Ok(maintenance_page(&state, "/movements", &message))
}

async fn update_bom_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomLineUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let dnp = form
        .dnp
        .filter(|value| !value.trim().is_empty())
        .map(|value| match value.trim().to_ascii_lowercase().as_str() {
            "true" | "on" | "1" | "yes" => Ok(true),
            "false" | "off" | "0" | "no" => Ok(false),
            _ => Err(AppError::InvalidArguments(
                "dnp must be true or false".to_owned(),
            )),
        })
        .transpose()?;
    let input = bom::BomLineUpdateInput {
        line_id: form.line_id,
        identifier: form.identifier.filter(|value| !value.trim().is_empty()),
        description: form.description.filter(|value| !value.trim().is_empty()),
        quantity: optional_number(form.quantity, "quantity")?,
        dnp,
        expected_loss: optional_number(form.expected_loss, "expected_loss")?,
    };
    let message = bom::update_bom_line(&connection, &input)?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn delete_bom_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomLineDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::delete_bom_line(&connection, form.line_id)?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn link_bom_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomLineLinkForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::link_bom_line_part(&connection, form.line_id, &form.part)?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn link_purchase_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseLineLinkForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message =
        bom::link_purchase_line_part(&connection, form.list_id, form.line_id, &form.part)?;
    Ok(maintenance_page(
        &state,
        &format!("/bom/purchase-list?list_id={}", form.list_id),
        &message,
    ))
}

fn optional_number(value: Option<String>, field: &str) -> Result<Option<f64>> {
    value
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            value
                .trim()
                .parse::<f64>()
                .map_err(|_| AppError::InvalidArguments(format!("{field} must be a number")))
        })
        .transpose()
}

fn maintenance_page(state: &AppState, href: &str, message: &str) -> Html<String> {
    Html(page(
        state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a data-back-link href=\"{}\">{}</a></p>",
            escape_html(message),
            escape_html(href),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    ))
}

async fn export_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ExportForm>,
) -> ResultHtml {
    let output = std::path::PathBuf::from(form.output);
    let result = export_data_file(&state.data_dir, &form.format, &output)?;
    Ok(maintenance_page(&state, "/", &result))
}

async fn backup_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BackupForm>,
) -> ResultHtml {
    let result = crate::transfer::backup(&state.data_dir, &PathBuf::from(form.output))?;
    Ok(maintenance_page(&state, "/", &result))
}

async fn restore_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<RestoreForm>,
) -> ResultHtml {
    let result = crate::transfer::restore(&state.data_dir, &PathBuf::from(form.input))?;
    Ok(maintenance_page(&state, "/", &result))
}

async fn add_reference(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ReferenceForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::add_reference(
        &connection,
        &catalog::ReferenceInput {
            part_identifier: form.part.clone(),
            reference_type: form.reference_type,
            title: form.title,
            url: form.url.filter(|value| !value.trim().is_empty()),
            local_path: form.local_path.filter(|value| !value.trim().is_empty()),
            description: form.description.filter(|value| !value.trim().is_empty()),
        },
    )?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn add_alias(State(state): State<Arc<AppState>>, Form(form): Form<AliasForm>) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::add_alias(
        &connection,
        &catalog::AliasInput {
            part_identifier: form.part.clone(),
            value: form.value,
            kind: form
                .kind
                .filter(|kind| !kind.trim().is_empty())
                .unwrap_or_else(|| "other".to_owned()),
        },
    )?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn add_parameter(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ParameterForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::add_parameter(
        &connection,
        &catalog::ParameterInput {
            part_identifier: form.part.clone(),
            name: form.name,
            value: form.value,
            unit: form.unit.filter(|value| !value.trim().is_empty()),
            tolerance: form.tolerance,
        },
    )?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

async fn add_tag(State(state): State<Arc<AppState>>, Form(form): Form<TagForm>) -> ResultHtml {
    let connection = connection(&state)?;
    let message = catalog::add_tag(&connection, &form.part, &form.tag)?;
    Ok(part_maintenance_page(&state, &form.part, &message))
}

#[allow(clippy::too_many_lines)]
async fn stock(State(state): State<Arc<AppState>>, Query(query): Query<SearchQuery>) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (rows, page_info) = load_stock_page(&connection, query.search.as_deref(), pagination)?;
    let rows_text = rows
        .iter()
        .map(|row| {
            format!(
                "{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{}\t{}\t{}\t{}",
                row.part_number,
                row.location,
                row.quantity_on_hand,
                row.quantity_reserved,
                row.quantity_available,
                row.company_part_number,
                row.manufacturer_part_number,
                row.value,
                row.unit
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let headers: [&str; 9] = if pt {
        [
            "Componente",
            "Local",
            "Em estoque",
            "Reservado",
            "Disponível",
            "Código empresa",
            "Código fabricante",
            "Valor",
            "Unidade",
        ]
    } else {
        [
            "Component",
            "Location",
            "On hand",
            "Reserved",
            "Available",
            "Company code",
            "Manufacturer code",
            "Value",
            "Unit",
        ]
    };
    let table = format!(
        "{}{}",
        text_table(
            &rows_text,
            &headers,
            if pt {
                "Nenhum saldo encontrado para este filtro."
            } else {
                "No stock found for this filter."
            },
        ),
        pagination_nav(pt, "/stock", query.search.as_deref(), None, page_info)
    );
    let parts = part_options(&connection)?;
    let locations = location_options(&connection)?;
    let import_panels = format!(
        "{}{}",
        action_panel(
            if pt {
                "Importar estoque por caminho"
            } else {
                "Import stock by path"
            },
            &format!(
                "<form method=\"post\" action=\"/stock/import\">
                   <label>{}<input name=\"file\" required></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                if pt {
                    "Arquivo CSV ou XML"
                } else {
                    "CSV or XML file"
                },
                if pt { "Importar" } else { "Import" }
            ),
        ),
        action_panel(
            if pt {
                "Importar estoque por upload"
            } else {
                "Import stock by upload"
            },
            &format!(
                "<form method=\"post\" action=\"/stock/import-upload\" enctype=\"multipart/form-data\">
                   <label>{}<input name=\"file\" type=\"file\" accept=\".csv,.xml\" required></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                if pt {
                    "Arquivo CSV ou XML"
                } else {
                    "CSV or XML file"
                },
                if pt { "Importar" } else { "Import" }
            ),
        ),
    );
    let extra_panels = format!(
        "{}{}",
        action_panel(
            if pt { "Exportar CSV" } else { "Export CSV" },
            &format!(
                "<form method=\"post\" action=\"/export\">
                   <input type=\"hidden\" name=\"format\" value=\"stock-csv\">
                   <label>{}<input name=\"output\" required></label>
                   <button type=\"submit\">{}</button>
                 </form>",
                if pt {
                    "Caminho do CSV"
                } else {
                    "CSV output path"
                },
                if pt { "Exportar" } else { "Export" }
            ),
        ),
        action_panel(
            if pt { "Histórico" } else { "History" },
            &format!(
                "<form method=\"get\" action=\"/stock/history\">
                   {}<button type=\"submit\">{}</button>
                 </form>",
                select_field(
                    "part",
                    if pt { "Componente" } else { "Component" },
                    &parts,
                    true
                ),
                if pt {
                    "Consultar histórico"
                } else {
                    "Show history"
                }
            ),
        ),
    );
    let stock_in_panel = action_panel(
        if pt { "Entrada de estoque" } else { "Stock receipt" },
        &format!(
            "<form method=\"post\" action=\"/stock/in\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}<label>{}<input name=\"lot\"></label>
               <label>{}<input name=\"unit_cost\" type=\"number\" step=\"any\" min=\"0\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field("location", if pt { "Local" } else { "Location" }, &locations, true),
            if pt { "Lote (opcional)" } else { "Lot (optional)" },
            if pt {
                "Custo unitário (opcional)"
            } else {
                "Unit cost (optional)"
            },
            if pt { "Receber" } else { "Receive" }
        ),
    );
    let stock_out_panel = action_panel(
        if pt { "Saída de estoque" } else { "Stock issue" },
        &format!(
            "<form method=\"post\" action=\"/stock/out\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}<label>{}<input name=\"reason\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field("location", if pt { "Local" } else { "Location" }, &locations, true),
            if pt { "Motivo (opcional)" } else { "Reason (optional)" },
            if pt { "Retirar" } else { "Issue" }
        ),
    );
    let stock_move_panel = action_panel(
        if pt {
            "Transferência de estoque"
        } else {
            "Stock transfer"
        },
        &format!(
            "<form method=\"post\" action=\"/stock/move\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}{}<button type=\"submit\">{}</button>
             </form>",
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field(
                "from",
                if pt { "Origem" } else { "From" },
                &locations,
                true
            ),
            select_field(
                "to",
                if pt { "Destino" } else { "To" },
                &locations,
                true
            ),
            if pt { "Transferir" } else { "Transfer" }
        ),
    );
    let stock_balance_panel = action_panel(
        if pt {
            "Excluir saldo zerado"
        } else {
            "Delete empty balance"
        },
        &format!(
            "<form method=\"post\" action=\"/stock/balance-delete\">
               {}{}<button class=\"danger\" type=\"submit\">{}</button>
             </form>",
            select_field(
                "part",
                if pt { "Componente" } else { "Component" },
                &parts,
                true
            ),
            select_field(
                "location",
                if pt { "Local" } else { "Location" },
                &locations,
                true
            ),
            if pt {
                "Excluir saldo"
            } else {
                "Delete balance"
            }
        ),
    );
    let stock_lot_panel = action_panel(
        if pt {
            "Excluir lote zerado"
        } else {
            "Delete empty lot"
        },
        &format!(
            "<form method=\"post\" action=\"/stock/lot-delete\">
               <label>{}<input name=\"lot_id\" type=\"number\" min=\"1\" required></label>
               <button class=\"danger\" type=\"submit\">{}</button>
             </form>",
            if pt { "ID do lote" } else { "Lot ID" },
            if pt { "Excluir lote" } else { "Delete lot" }
        ),
    );
    let reconcile_label = if pt {
        "Conferir saldos"
    } else {
        "Reconcile balances"
    };
    let search_value = escape_html(query.search.as_deref().unwrap_or(""));
    Ok(Html(page(
        &state,
        if pt { "Estoque" } else { "Stock" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><form class=\"inline\" method=\"get\" action=\"/stock\">
               <input name=\"search\" placeholder=\"{}\" value=\"{search_value}\"><button type=\"submit\">{}</button>
             </form></div>
             <div class=\"toolbar\">
               <form class=\"inline\" method=\"get\" action=\"/stock/reconcile\"><button type=\"submit\">{reconcile_label}</button></form>
               <a class=\"button secondary\" href=\"/reports/stock\">{}</a>
             </div>
             {import_panels}{extra_panels}{table}
             <div class=\"grid\">{stock_in_panel}{stock_out_panel}{stock_move_panel}{stock_balance_panel}{stock_lot_panel}</div>",
            if pt {
                "Movimentação e saldos"
            } else {
                "Stock movement and balances"
            },
            if pt {
                "Pesquisar componente..."
            } else {
                "Search component..."
            },
            if pt { "Pesquisar" } else { "Search" },
            if pt { "Relatório de estoque" } else { "Stock report" },
        ),
    )))
}

async fn stock_history(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PartViewQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let history = inventory::history(&connection, &query.part)?;
    let mut rows = String::new();
    for line in history.lines() {
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let _ = write!(
            rows,
            "<tr><td>{}</td><td>{}</td></tr>",
            escape_html(key),
            escape_html(value)
        );
    }
    let body = if history.trim().is_empty() || history == "No stock movements found" {
        format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma movimentação para este componente."
            } else {
                "No stock movements for this component."
            }
        )
    } else {
        format!(
            "<p class=\"muted\">{}</p><div class=\"table-wrap\"><table><thead><tr><th>{}</th><th>{}</th></tr></thead><tbody>{rows}</tbody></table></div>",
            escape_html(&query.part),
            if pt { "Campo" } else { "Field" },
            if pt { "Valor" } else { "Value" }
        )
    };
    Ok(Html(page(
        &state,
        if pt {
            "Histórico de estoque"
        } else {
            "Stock history"
        },
        &format!(
            "<p><a class=\"button secondary\" href=\"/stock\">← {}</a></p>{body}",
            if pt {
                "Voltar ao estoque"
            } else {
                "Back to stock"
            }
        ),
    )))
}
fn movement_type_label(event_type: &str, pt: bool) -> &str {
    match (event_type, pt) {
        ("purchase", true) => "Compra",
        ("purchase", false) => "Purchase",
        ("receipt", true) => "Chegada",
        ("receipt", false) => "Receipt",
        ("in", true) => "Entrada",
        ("in", false) => "Stock in",
        ("issue", true) => "Saída",
        ("issue", false) => "Stock out",
        ("transfer", true) => "Transferência",
        ("transfer", false) => "Transfer",
        ("loss", true) => "Perda",
        ("loss", false) => "Loss",
        ("build-consumption" | "consumption", true) => "Consumo",
        ("build-consumption" | "consumption", false) => "Consumption",
        (other, _) => other,
    }
}

fn movement_type_options(selected: Option<&str>, pt: bool) -> String {
    let mut html = String::from("<option value=\"\">");
    html.push_str(if pt { "Todos os tipos" } else { "All types" });
    html.push_str("</option>");
    for value in [
        "purchase",
        "receipt",
        "issue",
        "transfer",
        "build-consumption",
    ] {
        let selected_attribute = if selected == Some(value) {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            html,
            "<option value=\"{value}\"{selected_attribute}>{}</option>",
            movement_type_label(value, pt)
        );
    }
    html
}

#[allow(clippy::too_many_lines)]
fn movements_table(pt: bool, records: &[inventory::MovementRecord]) -> String {
    if records.is_empty() {
        return format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma movimentação encontrada."
            } else {
                "No movements found."
            }
        );
    }
    let mut html = String::from(
        "<div class=\"table-wrap\"><table><thead><tr>\
         <th>Tipo</th><th>Componente</th><th>Quantidade</th><th>Origem</th>\
         <th>Destino</th><th>Status</th><th>Relação</th><th>Data</th><th class=\"no-sort\">Ações</th>\
         </tr></thead><tbody>",
    );
    if !pt {
        html = html
            .replace("<th>Tipo</th>", "<th>Type</th>")
            .replace("<th>Componente</th>", "<th>Component</th>")
            .replace("<th>Quantidade</th>", "<th>Quantity</th>")
            .replace("<th>Origem</th>", "<th>Source</th>")
            .replace("<th>Destino</th>", "<th>Destination</th>")
            .replace("<th>Relação</th>", "<th>Link</th>")
            .replace("<th>Data</th>", "<th>Date</th>")
            .replace(
                "<th class=\"no-sort\">Ações</th>",
                "<th class=\"no-sort\">Actions</th>",
            );
    }
    for record in records {
        let purchase_id = record
            .purchase_list_id
            .map_or_else(|| "-".to_owned(), |id| id.to_string());
        let mut actions = String::new();
        if record.event_type == "purchase" && purchase_id != "-" {
            let href = format!("/bom/purchase-list?list_id={purchase_id}");
            actions.push_str(&menu_link(
                &href,
                if pt { "Visualizar lista" } else { "View list" },
            ));
            let next_status = if record.status == "waiting" {
                "executed"
            } else {
                "waiting"
            };
            let status_label = if record.status == "waiting" {
                if pt {
                    "Marcar como executada"
                } else {
                    "Mark as executed"
                }
            } else if pt {
                "Marcar como pendente"
            } else {
                "Mark as waiting"
            };
            let hidden = format!(
                "<input type=\"hidden\" name=\"list_id\" value=\"{}\">\
                 <input type=\"hidden\" name=\"status\" value=\"{next_status}\">",
                escape_html(&purchase_id)
            );
            actions.push_str(&menu_form(
                "/bom/purchase-status",
                &hidden,
                status_label,
                false,
            ));
            if record.status == "waiting" {
                let hidden = format!(
                    "<input type=\"hidden\" name=\"list_id\" value=\"{}\">",
                    escape_html(&purchase_id)
                );
                actions.push_str(&menu_form(
                    "/bom/purchase-delete",
                    &hidden,
                    if pt { "Excluir lista" } else { "Delete list" },
                    true,
                ));
            }
        } else if let Some(movement_id) = record.event_id.strip_prefix("movement:")
            && record.reversal_of.is_none()
            && record.reversed_by.is_none()
            && (matches!(record.event_type.as_str(), "issue" | "transfer")
                || (record.event_type == "receipt" && purchase_id == "-"))
        {
            let hidden = format!(
                "<input type=\"hidden\" name=\"movement_id\" value=\"{}\">",
                escape_html(movement_id)
            );
            actions.push_str(&menu_form(
                "/stock/movement-delete",
                &hidden,
                if pt { "Estornar" } else { "Reverse" },
                true,
            ));
        }
        let actions = if actions.is_empty() {
            "<span class=\"muted\">—</span>".to_owned()
        } else {
            row_menu(pt, &actions)
        };
        let relation = if let Some(original_id) = record.reversal_of {
            format!(
                "{} #{original_id}",
                if pt { "Estorno de" } else { "Reversal of" }
            )
        } else if let Some(compensation_id) = record.reversed_by {
            format!(
                "{} #{compensation_id}",
                if pt { "Estornado por" } else { "Reversed by" }
            )
        } else {
            "—".to_owned()
        };
        let quantity = format!("{:.0}", record.quantity);
        let _ = write!(
            html,
            "<tr data-event-id=\"{}\"><td><span class=\"badge\">{}</span></td>\
             <td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&record.event_id),
            escape_html(movement_type_label(&record.event_type, pt)),
            escape_html(&record.component),
            escape_html(&quantity),
            escape_html(&record.source),
            escape_html(&record.destination),
            escape_html(&record.status),
            escape_html(&relation),
            escape_html(&record.created_at),
            actions
        );
    }
    html.push_str("</tbody></table></div>");
    html
}

async fn movements(
    State(state): State<Arc<AppState>>,
    Query(query): Query<MovementQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let selected_type = query
        .event_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);
    let pagination = Pagination::from_query(query.page, query.page_size);
    let (_, total) = inventory::movement_records_page(
        &connection,
        query.search.as_deref(),
        selected_type.as_deref(),
        0,
        0,
    )?;
    let page_info = PageInfo::new(pagination, total);
    let records = if total == 0 {
        Vec::new()
    } else {
        inventory::movement_records_page(
            &connection,
            query.search.as_deref(),
            selected_type.as_deref(),
            page_info.page_size,
            page_info.offset(),
        )?
        .0
    };
    let table = format!(
        "{}{}",
        movements_table(pt, &records),
        pagination_nav(
            pt,
            "/movements",
            query.search.as_deref(),
            selected_type.as_deref(),
            page_info
        )
    );
    let type_options = movement_type_options(selected_type.as_deref(), pt);
    let extra_panel = action_panel(
        if pt {
            "Consultar lista por ID"
        } else {
            "Show list by ID"
        },
        &format!(
            "<form method=\"get\" action=\"/bom/purchase-list\">
               <label>{}<input name=\"list_id\" type=\"number\" min=\"1\" required></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "ID da lista" } else { "List ID" },
            if pt { "Consultar" } else { "Show" }
        ),
    );
    Ok(Html(page(
        &state,
        if pt { "Movimentação" } else { "Movements" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><form class=\"inline\" method=\"get\" action=\"/movements\">
               <input name=\"search\" placeholder=\"{}\" value=\"{}\">
               <select name=\"type\" aria-label=\"{}\">{}</select>
               <button type=\"submit\">{}</button>
             </form><a class=\"button\" href=\"/stock\">{}</a></div>{}{}
             <p class=\"muted\">{}</p>",
            if pt {
                "Compras, chegadas e movimentações de estoque em uma única tabela."
            } else {
                "Purchases, receipts, and stock movements in one table."
            },
            if pt {
                "Pesquisar componente, local, motivo..."
            } else {
                "Search component, location, reason..."
            },
            escape_html(query.search.as_deref().unwrap_or("")),
            if pt { "Tipo" } else { "Type" },
            type_options,
            if pt { "Filtrar" } else { "Filter" },
            if pt {
                "Adicionar movimento"
            } else {
                "Add movement"
            },
            table,
            extra_panel,
            if pt {
                "Ordens executadas e movimentos de estoque são preservados para auditoria."
            } else {
                "Executed orders and stock movements are preserved for audit."
            },
        ),
    )))
}

async fn stock_report(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let report = inventory::report(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let table = report_table(
        &report,
        &[
            if pt { "Componente" } else { "Component" },
            if pt { "Em estoque" } else { "On hand" },
            if pt { "Reservado" } else { "Reserved" },
            if pt { "Disponível" } else { "Available" },
            if pt { "Valor" } else { "Value" },
        ],
        if pt {
            "Nenhum estoque para reportar."
        } else {
            "No stock to report."
        },
    );
    Ok(Html(page(
        &state,
        if pt {
            "Relatório de estoque"
        } else {
            "Stock report"
        },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><div class=\"toolbar\">
              <a class=\"button secondary\" href=\"/stock\">{}</a>
              <a class=\"button secondary\" href=\"/reports/build\">{}</a>
            </div></div>{}",
            if pt { "Início" } else { "Home" },
            if pt { "Estoque" } else { "Stock" },
            if pt { "Montagens" } else { "Builds" },
            table
        ),
    )))
}

async fn build_report(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let report = build::report(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let table = text_table(
        &report,
        &[
            if pt { "Ordem" } else { "Order" },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            "Status",
            if pt { "Planejado" } else { "Planned" },
            if pt { "Consumido" } else { "Consumed" },
            if pt { "Instalado" } else { "Installed" },
            if pt { "Perdido" } else { "Lost" },
            if pt {
                "Lista de compras"
            } else {
                "Purchase list"
            },
            if pt {
                "Custo estimado"
            } else {
                "Estimated cost"
            },
        ],
        if pt {
            "Nenhuma montagem registrada."
        } else {
            "No build orders found."
        },
    );
    Ok(Html(page(
        &state,
        if pt {
            "Relatório de montagem"
        } else {
            "Build report"
        },
        &format!(
            "<div class=\"toolbar\"><p><a href=\"/\">{}</a> · <a href=\"/reports/stock\">{}</a></p></div>{}",
            if pt { "Início" } else { "Home" },
            if pt { "Estoque" } else { "Stock" },
            table
        ),
    )))
}

async fn stock_in(State(state): State<Arc<AppState>>, Form(form): Form<StockInForm>) -> ResultHtml {
    let connection = connection(&state)?;
    let unit_cost = optional_number(form.unit_cost, "unit_cost")?;
    let message = inventory::stock_in(
        &connection,
        &inventory::StockInInput {
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            lot: form.lot.filter(|value| !value.trim().is_empty()),
            unit_cost,
            source: "web".to_owned(),
        },
    )?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn stock_out(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockOutForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let reason = form
        .reason
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "web".to_owned());
    let message = inventory::stock_out(
        &connection,
        &inventory::StockOutInput {
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            reason,
        },
    )?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn stock_move(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockMoveForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = inventory::stock_move(
        &connection,
        &inventory::StockMoveInput {
            part_identifier: form.part,
            quantity: form.quantity,
            from: form.from,
            to: form.to,
        },
    )?;
    Ok(maintenance_page(&state, "/stock", &message))
}

async fn reconcile_stock(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let result = inventory::reconcile(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Conferência de estoque"
        } else {
            "Stock reconciliation"
        },
        &format!(
            "<p><a href=\"/stock\">{}</a></p><pre>{}</pre>",
            if pt {
                "Voltar para estoque"
            } else {
                "Back to stock"
            },
            escape_html(&result)
        ),
    )))
}

#[allow(clippy::too_many_lines)]
fn boards_table(connection: &rusqlite::Connection, pt: bool) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT b.name, COALESCE(br.name, '-'),
                    COALESCE(b.description, ''), COALESCE(br.source_file, '')
             FROM boards b
             LEFT JOIN board_revisions br ON br.board_id = b.id
             WHERE b.name <> '__manual_purchasing__'
             ORDER BY b.name, br.name",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
    let mut dialogs = String::new();
    for (index, row) in statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(operation_error)?
        .enumerate()
    {
        let (board, revision, description, source_file) = row.map_err(operation_error)?;
        let has_revision = revision != "-";
        let revision_fields = if has_revision {
            format!(
                "<label>{}<input name=\"revision_name\" value=\"{}\" required></label>
                 <label>{}<input name=\"source_file\" value=\"{}\"></label>",
                if pt { "Revisão" } else { "Revision" },
                escape_html(&revision),
                if pt { "Arquivo fonte" } else { "Source file" },
                escape_html(&source_file)
            )
        } else {
            String::new()
        };
        let board_attr = escape_html(&board);
        let revision_attr = escape_html(&revision);
        let delete_label = if has_revision {
            if pt {
                "Excluir revisão"
            } else {
                "Delete revision"
            }
        } else if pt {
            "Excluir placa"
        } else {
            "Delete board"
        };
        let dialog_id = format!("board-edit-{index}");
        let update_form = format!(
            "<form method=\"post\" action=\"/boards/update\">
               <input type=\"hidden\" name=\"board\" value=\"{board_attr}\">
               <input type=\"hidden\" name=\"revision\" value=\"{revision_attr}\">
               <label>{}<input name=\"name\" value=\"{}\" required></label>
               <label>{}<input name=\"description\" value=\"{}\"></label>
               {revision_fields}
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Nome da placa" } else { "Board name" },
            escape_html(&board),
            if pt { "Descrição" } else { "Description" },
            escape_html(&description),
            if pt { "Salvar" } else { "Save" }
        );
        dialogs.push_str(&action_dialog(
            &dialog_id,
            if pt { "Editar placa" } else { "Edit board" },
            pt,
            &update_form,
        ));
        let hidden = format!(
            "<input type=\"hidden\" name=\"board\" value=\"{board_attr}\">
             <input type=\"hidden\" name=\"revision\" value=\"{revision_attr}\">"
        );
        let actions = format!(
            "{}{}",
            menu_dialog_button(&dialog_id, if pt { "Editar" } else { "Edit" }),
            menu_form("/boards/delete", &hidden, delete_label, true)
        );
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&board),
            escape_html(&revision),
            escape_html(&description),
            escape_html(&source_file),
            row_menu(pt, &actions)
        );
    }
    if rows_html.is_empty() {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma placa cadastrada."
            } else {
                "No boards found."
            }
        ));
    }
    Ok(format!(
        "<div class=\"table-wrap\"><table><thead><tr>
         <th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{}</th>
         </tr></thead><tbody>{}</tbody></table></div>{dialogs}",
        if pt { "Placa" } else { "Board" },
        if pt { "Revisão" } else { "Revision" },
        if pt { "Descrição" } else { "Description" },
        if pt { "Arquivo fonte" } else { "Source file" },
        if pt { "Ações" } else { "Actions" },
        rows_html
    ))
}

#[allow(clippy::too_many_lines)]
async fn boards(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let table = boards_table(&connection, pt)?;
    let boards = board_options(&connection)?;
    let board_select = select_field("board", if pt { "Placa" } else { "Board" }, &boards, true);
    let board_select_extra =
        select_field("board", if pt { "Placa" } else { "Board" }, &boards, true);
    let revision_input = format!(
        "<label>{}<input name=\"revision\" required placeholder=\"A\"></label>",
        if pt { "Revisão" } else { "Revision" }
    );
    let extra_actions = format!(
        "{}{}{}{}{}{}",
        action_panel(
            if pt { "Visualizar BOM" } else { "View BOM" },
            &format!(
                "<form method=\"get\" action=\"/builds\">{board_select_extra}{revision_input}<button type=\"submit\">{}</button></form>",
                if pt { "Abrir BOM" } else { "Open BOM" }
            )
        ),
        action_panel(
            if pt { "Verificar BOM" } else { "Check BOM" },
            &format!(
                "<form method=\"get\" action=\"/bom/check\">{board_select_extra}{revision_input}<button type=\"submit\">{}</button></form>",
                if pt { "Verificar" } else { "Check" }
            )
        ),
        action_panel(
            if pt {
                "Relatório da BOM"
            } else {
                "BOM report"
            },
            &format!(
                "<form method=\"get\" action=\"/reports/bom\">{board_select_extra}{revision_input}<button type=\"submit\">{}</button></form>",
                if pt { "Ver relatório" } else { "View report" }
            )
        ),
        action_panel(
            if pt {
                "Lista de compras"
            } else {
                "Purchase list"
            },
            &format!(
                "<form method=\"post\" action=\"/bom/purchase-list\">{board_select_extra}{revision_input}<button type=\"submit\">{}</button></form>",
                if pt { "Gerar lista" } else { "Create list" }
            )
        ),
        action_panel(
            if pt {
                "Importar BOM CSV por caminho"
            } else {
                "Import BOM CSV by path"
            },
            &format!(
                "<form method=\"post\" action=\"/bom/import\">{board_select_extra}{revision_input}<label>{}<input name=\"file\" required></label><button type=\"submit\">{}</button></form>",
                if pt { "Arquivo CSV" } else { "CSV file" },
                if pt { "Importar" } else { "Import" }
            ),
        ),
        action_panel(
            if pt {
                "Importar BOM XML por caminho"
            } else {
                "Import BOM XML by path"
            },
            &format!(
                "<form method=\"post\" action=\"/bom/import-xml\">{board_select_extra}{revision_input}<label>{}<input name=\"file\" required></label><button type=\"submit\">{}</button></form>",
                if pt { "Arquivo XML" } else { "XML file" },
                if pt { "Importar XML" } else { "Import XML" }
            ),
        ),
    );
    Ok(Html(page(
        &state,
        if pt {
            "Placas e BOMs"
        } else {
            "Boards and BOMs"
        },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><a href=\"/\">{}</a></div>
             {}
             <div class=\"grid\">
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/boards/add\">
               <label>{}<input name=\"name\" required></label>
               <label>{}<input name=\"description\"></label><button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/bom/import-upload\" enctype=\"multipart/form-data\">
               {}<label>{}<input name=\"revision\" required></label>
               <label>{}<input name=\"file\" type=\"file\" accept=\".csv\" required></label><button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/bom/import-xml-upload\" enctype=\"multipart/form-data\">
               {}<label>{}<input name=\"revision\" required></label>
               <label>{}<input name=\"file\" type=\"file\" accept=\".xml\" required></label><button type=\"submit\">{}</button>
             </form></details></div>{extra_actions}",
            if pt { "Cadastro e importação de placas e BOMs" } else { "Board and BOM registration and import" },
            if pt { "Voltar ao painel" } else { "Back to dashboard" },
            table,
            if pt { "Adicionar placa" } else { "Add board" },
            if pt { "Nome da placa" } else { "Board name" },
            if pt { "Descrição" } else { "Description" },
            if pt { "Salvar" } else { "Save" },
            if pt {
                "Importar BOM KiCad"
            } else {
                "Import KiCad BOM"
            },
            board_select.clone(),
            if pt { "Nova revisão" } else { "New revision" },
            if pt { "Arquivo CSV" } else { "CSV file" },
            if pt { "Importar" } else { "Import" },
            if pt { "Importar BOM XML do KiCad" } else { "Import KiCad XML BOM" },
            board_select,
            if pt { "Nova revisão" } else { "New revision" },
            if pt { "Arquivo XML" } else { "XML file" },
            if pt { "Importar XML" } else { "Import XML" },
        ),
    )))
}

async fn add_board(State(state): State<Arc<AppState>>, Form(form): Form<BoardForm>) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::create_board(
        &connection,
        &bom::BoardInput {
            name: form.name,
            description: form.description,
        },
    )?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn update_board(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BoardUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::update_board(
        &connection,
        &bom::BoardUpdateInput {
            board: form.board,
            revision: form.revision,
            name: form.name,
            description: form.description,
            revision_name: form.revision_name,
            source_file: form.source_file,
        },
    )?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn delete_board(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BoardDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let revision = form.revision.unwrap_or_default();
    let message = bom::delete_board(&connection, &form.board, &revision)?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn import_bom(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomImportForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::import_bom(
        &connection,
        &bom::BomImportInput {
            board: form.board,
            revision: form.revision,
            file: form.file.into(),
        },
    )?;
    Ok(maintenance_page(&state, "/boards", &result))
}

async fn import_bom_xml(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomImportForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::import_bom_xml(
        &connection,
        &bom::BomXmlImportInput {
            board: form.board,
            revision: form.revision,
            file: form.file.into(),
        },
    )?;
    Ok(maintenance_page(&state, "/boards", &result))
}

async fn import_bom_upload(State(state): State<Arc<AppState>>, multipart: Multipart) -> ResultHtml {
    import_uploaded_bom(state, multipart, false).await
}

async fn import_bom_xml_upload(
    State(state): State<Arc<AppState>>,
    multipart: Multipart,
) -> ResultHtml {
    import_uploaded_bom(state, multipart, true).await
}

async fn import_uploaded_bom(
    state: Arc<AppState>,
    mut multipart: Multipart,
    xml: bool,
) -> ResultHtml {
    let mut board = None;
    let mut revision = None;
    let mut file_bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(operation_error)? {
        match field.name() {
            Some("board") => board = Some(field.text().await.map_err(operation_error)?),
            Some("revision") => revision = Some(field.text().await.map_err(operation_error)?),
            Some("file") => file_bytes = Some(field.bytes().await.map_err(operation_error)?),
            Some(name) => {
                return Err(AppError::InvalidArguments(format!(
                    "unexpected upload field: {name}"
                )));
            }
            None => {
                return Err(AppError::InvalidArguments(
                    "upload field has no name".to_owned(),
                ));
            }
        }
    }
    let board =
        board.ok_or_else(|| AppError::InvalidArguments("upload is missing board".to_owned()))?;
    let revision = revision
        .ok_or_else(|| AppError::InvalidArguments("upload is missing revision".to_owned()))?;
    let file_bytes = file_bytes
        .ok_or_else(|| AppError::InvalidArguments("upload is missing file".to_owned()))?;
    if file_bytes.is_empty() {
        return Err(AppError::InvalidArguments(
            "uploaded file is empty".to_owned(),
        ));
    }
    std::fs::create_dir_all(&state.data_dir).map_err(operation_error)?;
    let path = state.data_dir.join(format!(
        ".partnest-upload-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(operation_error)?
            .as_nanos()
    ));
    std::fs::write(&path, file_bytes).map_err(operation_error)?;
    let connection = connection(&state)?;
    let result = if xml {
        bom::import_bom_xml(
            &connection,
            &bom::BomXmlImportInput {
                board,
                revision,
                file: path.clone(),
            },
        )
    } else {
        bom::import_bom(
            &connection,
            &bom::BomImportInput {
                board,
                revision,
                file: path.clone(),
            },
        )
    };
    let message = match result {
        Ok(message) => message,
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
    };
    std::fs::remove_file(&path).map_err(operation_error)?;
    Ok(maintenance_page(&state, "/boards", &message))
}

async fn check_bom(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BomQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::check_bom(&connection, &query.board, &query.revision)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Verificação da BOM"
        } else {
            "BOM check"
        },
        &format!(
            "<p><a href=\"/boards\">{}</a></p><pre>{}</pre>
             <form method=\"post\" action=\"/bom/purchase-list\">
               <input type=\"hidden\" name=\"board\" value=\"{}\">
               <input type=\"hidden\" name=\"revision\" value=\"{}\">
               <button type=\"submit\">{}</button>
             </form>",
            if pt {
                "Voltar para placas"
            } else {
                "Back to boards"
            },
            escape_html(&result),
            escape_html(&query.board),
            escape_html(&query.revision),
            if pt {
                "Gerar lista de compras"
            } else {
                "Create purchase list"
            },
        ),
    )))
}

async fn bom_report(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BomQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::report(&connection, &query.board, &query.revision)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Relatório de custo da BOM"
        } else {
            "BOM cost report"
        },
        &format!(
            "<p><a href=\"/\">{}</a> · <a href=\"/boards\">{}</a></p><pre>{}</pre>",
            if pt { "Início" } else { "Home" },
            if pt { "Placas" } else { "Boards" },
            escape_html(&result)
        ),
    )))
}

async fn purchase_list(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BomQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::create_purchase_list_for_quantity(
        &connection,
        &form.board,
        &form.revision,
        form.quantity.unwrap_or(1.0),
    )?;
    Ok(maintenance_page(&state, "/builds", &result))
}

#[allow(clippy::too_many_lines)]
async fn show_purchase_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PurchaseListQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let locations = location_options(&connection)?;
    let parts = part_options(&connection)?;
    let status: String = connection
        .query_row(
            "SELECT status FROM purchase_lists WHERE id = ?1",
            params![query.list_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let mut statement = connection
        .prepare(
            "SELECT pl.id,
                    COALESCE(p.part_number, pl.identifier),
                    COALESCE(p.company_part_number, '-'),
                    COALESCE((
                        SELECT GROUP_CONCAT(DISTINCT COALESCE(sp.company_part_number, sp.part_number))
                        FROM bom_lines bl
                        JOIN bom_substitutes bs ON bs.bom_line_id = bl.id
                        JOIN parts sp ON sp.id = bs.substitute_part_id
                        JOIN purchase_lists source_pl ON source_pl.revision_id = bl.revision_id
                        WHERE source_pl.id = pl.purchase_list_id
                          AND (
                              (bl.part_id IS NOT NULL AND bl.part_id = pl.part_id)
                              OR (
                                  bl.identifier IS NOT NULL
                                  AND bl.identifier = pl.identifier
                              )
                          )
                    ), '-'),
                    pl.required_quantity, pl.available_quantity,
                    pl.missing_quantity, pl.received_quantity,
                    pl.part_id IS NOT NULL
             FROM purchase_lines pl
             LEFT JOIN parts p ON p.id = pl.part_id
             WHERE pl.purchase_list_id = ?1
             ORDER BY pl.id",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
    let mut dialogs = String::new();
    let edit_label = if pt { "Editar" } else { "Edit" };
    let receive_label = if pt { "Receber" } else { "Receive" };
    let link_label = if pt {
        "Vincular componente"
    } else {
        "Link component"
    };
    for row in statement
        .query_map(params![query.list_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, f64>(7)?,
                row.get::<_, bool>(8)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (
            line_id,
            component,
            company_part,
            substitute,
            required,
            available,
            missing,
            received,
            linked,
        ) = row.map_err(operation_error)?;
        let edit_disabled = status != "waiting";
        let receive_disabled = status != "waiting" || missing <= f64::EPSILON;
        let mut actions = String::new();
        if linked {
            let receive_id = format!("purchase-receive-{line_id}");
            let receive_form = format!(
                "<form method=\"post\" action=\"/bom/receive\">
                   <input type=\"hidden\" name=\"list_id\" value=\"{}\">
                   <input type=\"hidden\" name=\"part\" value=\"{}\">
                   <label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" max=\"{missing}\" value=\"{missing}\" required></label>
                   <label>{}<select name=\"location\" required><option value=\"\">—</option>{locations}</select></label>
                   <label>{}<input name=\"lot\"></label>
                   <label>{}<input name=\"unit_cost\" type=\"number\" step=\"any\" min=\"0\"></label>
                   <button type=\"submit\" {}>{receive_label}</button>
                 </form>",
                query.list_id,
                escape_html(&component),
                if pt { "Quantidade" } else { "Quantity" },
                if pt { "Local" } else { "Location" },
                if pt { "Lote" } else { "Lot" },
                if pt {
                    "Custo unitário"
                } else {
                    "Unit cost"
                },
                if receive_disabled { "disabled" } else { "" },
            );
            dialogs.push_str(&action_dialog(
                &receive_id,
                if pt {
                    "Receber item da lista"
                } else {
                    "Receive list item"
                },
                pt,
                &receive_form,
            ));
            actions.push_str(&menu_dialog_button_disabled(
                &receive_id,
                receive_label,
                receive_disabled,
            ));

            let edit_id = format!("purchase-edit-{line_id}");
            let edit_form = format!(
                "<form method=\"post\" action=\"/bom/purchase-line/update\">
                   <input type=\"hidden\" name=\"list_id\" value=\"{}\">
                   <input type=\"hidden\" name=\"line_id\" value=\"{line_id}\">
                   <label>{}<input name=\"required_quantity\" type=\"number\" step=\"any\" min=\"{received}\" value=\"{required}\" required {}/></label>
                   <button type=\"submit\" {}>{}</button>
                 </form>",
                query.list_id,
                if pt {
                    "Quantidade necessária"
                } else {
                    "Required quantity"
                },
                if edit_disabled { "disabled" } else { "" },
                if edit_disabled { "disabled" } else { "" },
                if pt { "Salvar" } else { "Save" },
            );
            dialogs.push_str(&action_dialog(
                &edit_id,
                if pt {
                    "Editar quantidade necessária"
                } else {
                    "Edit required quantity"
                },
                pt,
                &edit_form,
            ));
            actions.push_str(&menu_dialog_button_disabled(
                &edit_id,
                edit_label,
                edit_disabled,
            ));
        } else {
            let link_dialog = format!("purchase-link-{line_id}");
            let link_form = format!(
                "<form method=\"post\" action=\"/bom/purchase-line-link\">
                   <input type=\"hidden\" name=\"list_id\" value=\"{}\">
                   <input type=\"hidden\" name=\"line_id\" value=\"{line_id}\">
                   <label>{}<select name=\"part\" required><option value=\"\">—</option>{parts}</select></label>
                   <button type=\"submit\">{link_label}</button>
                 </form>",
                query.list_id,
                if pt { "Componente" } else { "Component" },
            );
            dialogs.push_str(&action_dialog(
                &link_dialog,
                if pt {
                    "Vincular componente à linha"
                } else {
                    "Link component to line"
                },
                pt,
                &link_form,
            ));
            actions.push_str(&menu_dialog_button(&link_dialog, link_label));
        }
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.0}</td><td>{:.0}</td><td>{:.0}</td><td>{:.0}</td>
             <td class=\"row-actions\">{}</td></tr>",
            escape_html(&component),
            escape_html(&company_part),
            escape_html(&substitute),
            required,
            available,
            missing,
            received,
            row_menu(pt, &actions)
        );
    }
    let table = if rows_html.is_empty() {
        format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "A lista não possui linhas."
            } else {
                "This purchase list has no lines."
            }
        )
    } else {
        format!(
            "<div class=\"table-wrap\"><table><thead><tr>
             <th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{}</th>
             </tr></thead><tbody>{}</tbody></table></div>{dialogs}",
            if pt { "Componente" } else { "Component" },
            if pt { "Código interno" } else { "Company part" },
            if pt { "Substituto" } else { "Substitute" },
            if pt { "Necessário" } else { "Required" },
            if pt { "Disponível" } else { "Available" },
            if pt { "Faltante" } else { "Missing" },
            if pt { "Recebido" } else { "Received" },
            if pt { "Ações" } else { "Actions" },
            rows_html
        )
    };
    let status_options = format!(
        "<option value=\"waiting\" {}>{}</option>
         <option value=\"executed\" {}>{}</option>",
        if status == "waiting" { "selected" } else { "" },
        if pt { "Pendente" } else { "Waiting" },
        if status == "executed" { "selected" } else { "" },
        if pt { "Executada" } else { "Executed" },
    );
    let delete_control = if status == "waiting" {
        format!(
            "<form class=\"inline-form\" method=\"post\" action=\"/bom/purchase-delete\">
               <input type=\"hidden\" name=\"list_id\" value=\"{}\">
               <button class=\"danger\" type=\"submit\">{}</button>
             </form>",
            query.list_id,
            if pt { "Excluir" } else { "Delete" }
        )
    } else {
        String::new()
    };
    let controls = format!(
        "<form class=\"inline-form\" method=\"post\" action=\"/bom/purchase-status\">
           <input type=\"hidden\" name=\"list_id\" value=\"{}\">
           <input type=\"hidden\" name=\"return_to\" value=\"list\">
           <select name=\"status\" aria-label=\"Status\">{}</select>
           <button type=\"submit\">{}</button>
         </form>{}",
        query.list_id,
        status_options,
        if pt {
            "Atualizar status"
        } else {
            "Update status"
        },
        delete_control
    );
    Ok(Html(page(
        &state,
        if pt {
            "Lista de compras"
        } else {
            "Purchase list"
        },
        &format!(
            "<div class=\"toolbar\"><p><a href=\"/movements\">{}</a></p>
             <span class=\"badge\">{}</span>{}</div>{}",
            if pt {
                "Voltar para movimentação"
            } else {
                "Back to movements"
            },
            escape_html(&status),
            controls,
            table
        ),
    )))
}

async fn update_purchase_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseLineUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::update_purchase_line(
        &connection,
        form.list_id,
        form.line_id,
        form.required_quantity,
    )?;
    Ok(maintenance_page(
        &state,
        &format!("/bom/purchase-list?list_id={}", form.list_id),
        &message,
    ))
}

async fn update_purchase_status(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseStatusForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::update_purchase_status(&connection, form.list_id, &form.status)?;
    let target = if form.return_to.as_deref() == Some("list") {
        format!("/bom/purchase-list?list_id={}", form.list_id)
    } else {
        "/movements".to_owned()
    };
    Ok(maintenance_page(&state, &target, &message))
}

async fn delete_purchase_list(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::delete_purchase_list(&connection, form.list_id)?;
    Ok(maintenance_page(&state, "/movements", &message))
}

async fn add_substitute(
    State(state): State<Arc<AppState>>,
    Form(form): Form<SubstituteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::add_substitute(
        &connection,
        &bom::SubstituteInput {
            bom_line_id: form.line_id,
            substitute_identifier: form.part,
            note: form.note,
        },
    )?;
    Ok(maintenance_page(&state, "/boards", &result))
}

async fn receive_purchase(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseReceiveForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::receive_purchase(
        &connection,
        &bom::PurchaseReceiptInput {
            purchase_list_id: form.list_id,
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            lot: form.lot,
            unit_cost: form.unit_cost,
        },
    )?;
    Ok(maintenance_page(
        &state,
        &format!("/bom/purchase-list?list_id={}", form.list_id),
        &result,
    ))
}

fn selected_select_field(
    name: &str,
    label: &str,
    options: &str,
    required: bool,
    selected: Option<&str>,
) -> String {
    let mut field = select_field(name, label, options, required);
    if let Some(selected) = selected {
        let value = format!("value=\"{}\"", escape_html(selected));
        field = field.replace(&value, &format!("{value} selected"));
    }
    field
}

#[allow(clippy::too_many_lines)]
fn build_orders_table(connection: &rusqlite::Connection, pt: bool) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT bo.id, b.name, br.name, bo.status,
                    bo.quantity_planned, bo.quantity_consumed, bo.created_at,
                    pl.id
             FROM build_orders bo
             JOIN board_revisions br ON br.id = bo.revision_id
             JOIN boards b ON b.id = br.board_id
             LEFT JOIN purchase_lists pl ON pl.build_order_id = bo.id
             ORDER BY bo.id DESC",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
    for row in statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<i64>>(7)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (id, board, revision, status, planned, consumed, created_at, purchase_list_id) =
            row.map_err(operation_error)?;
        let mut status_options = String::new();
        for (value, label) in [
            ("planned", if pt { "Planejada" } else { "Planned" }),
            ("reserved", if pt { "Reservada" } else { "Reserved" }),
            (
                "in_progress",
                if pt { "Em andamento" } else { "In progress" },
            ),
            ("completed", if pt { "Concluída" } else { "Completed" }),
            ("cancelled", if pt { "Cancelada" } else { "Cancelled" }),
        ] {
            let _ = write!(
                status_options,
                "<option value=\"{value}\" {}>{label}</option>",
                if status == value { "selected" } else { "" }
            );
        }
        let purchase =
            purchase_list_id.map_or_else(|| "—".to_owned(), |list_id| format!("#{list_id}"));
        let purchase_action = purchase_list_id.map_or_else(String::new, |list_id| {
            menu_link(
                &format!("/bom/purchase-list?list_id={list_id}"),
                if pt {
                    "Abrir lista de compras"
                } else {
                    "Open purchase list"
                },
            )
        });
        let hidden = format!("<input type=\"hidden\" name=\"order_id\" value=\"{id}\">");
        let status_form = format!(
            "<form class=\"menu-form menu-form-stack\" method=\"post\" action=\"/build/status\">
               <input type=\"hidden\" name=\"order_id\" value=\"{id}\">
               <label>{}<select name=\"status\" aria-label=\"Status\">{status_options}</select></label>
               <button class=\"menu-item\" type=\"submit\">Status</button>
             </form>",
            "Status"
        );
        let actions = format!(
            "{}{}{}",
            purchase_action,
            status_form,
            menu_form(
                "/build/delete",
                &hidden,
                if pt { "Excluir" } else { "Delete" },
                true
            )
        );
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td><span class=\"badge\">{}</span></td>
             <td>{:.0}</td><td>{:.0}</td><td>{}</td><td>{}</td><td class=\"row-actions\">{}</td></tr>",
            id,
            escape_html(&board),
            escape_html(&revision),
            escape_html(&status),
            planned,
            consumed,
            escape_html(&created_at),
            purchase,
            row_menu(pt, &actions)
        );
    }
    if rows_html.is_empty() {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma montagem planejada ou executada."
            } else {
                "No planned or executed builds."
            }
        ));
    }
    Ok(format!(
        "<div class=\"table-wrap\"><table><thead><tr>
         <th>ID</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{}</th>
         </tr></thead><tbody>{}</tbody></table></div>",
        if pt { "Placa" } else { "Board" },
        if pt { "Revisão" } else { "Revision" },
        "Status",
        if pt { "Planejado" } else { "Planned" },
        if pt { "Executado" } else { "Executed" },
        if pt { "Criado em" } else { "Created" },
        if pt { "Compra" } else { "Purchase" },
        if pt { "Ações" } else { "Actions" },
        rows_html
    ))
}

fn purchase_lists_table(connection: &rusqlite::Connection, pt: bool) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT pl.id, b.name, br.name, pl.status, pl.created_at
             FROM purchase_lists pl
             JOIN board_revisions br ON br.id = pl.revision_id
             JOIN boards b ON b.id = br.board_id
             ORDER BY pl.id DESC",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
    for row in statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (id, board, revision, status, created_at) = row.map_err(operation_error)?;
        let actions = menu_link(
            &format!("/bom/purchase-list?list_id={id}"),
            if pt { "Abrir lista" } else { "Open list" },
        );
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td><span class=\"badge\">{}</span></td>\
             <td>{}</td><td class=\"row-actions\">{}</td></tr>",
            id,
            escape_html(&board),
            escape_html(&revision),
            escape_html(&status),
            escape_html(&created_at),
            row_menu(pt, &actions)
        );
    }
    if rows_html.is_empty() {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma lista de compras encontrada."
            } else {
                "No purchase lists found."
            }
        ));
    }
    Ok(format!(
        "<div class=\"table-wrap\"><table><thead><tr>
         <th>ID</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th class=\"no-sort\">{}</th>
         </tr></thead><tbody>{}</tbody></table></div>",
        if pt { "Placa" } else { "Board" },
        if pt { "Revisão" } else { "Revision" },
        "Status",
        if pt { "Criada em" } else { "Created" },
        if pt { "Ações" } else { "Actions" },
        rows_html
    ))
}

#[allow(clippy::too_many_lines)]
fn bom_contents_table(
    connection: &rusqlite::Connection,
    board: Option<&str>,
    revision: Option<&str>,
    parts: &str,
    pt: bool,
) -> Result<String> {
    let (Some(board), Some(revision)) = (board, revision) else {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Selecione uma placa e uma revisão para visualizar a BOM."
            } else {
                "Select a board and revision to view the BOM."
            }
        ));
    };
    let mut statement = connection
        .prepare(
            "SELECT bl.id, bl.reference, bl.identifier, COALESCE(p.part_number, ''),
                    COALESCE(p.company_part_number, '-'),
                    COALESCE((
                        SELECT GROUP_CONCAT(DISTINCT COALESCE(sp.company_part_number, sp.part_number))
                        FROM bom_substitutes bs
                        JOIN parts sp ON sp.id = bs.substitute_part_id
                        WHERE bs.bom_line_id = bl.id
                    ), '-'),
                    COALESCE(bl.description, ''), bl.quantity, bl.dnp,
                    bl.expected_loss
             FROM bom_lines bl
             JOIN board_revisions br ON br.id = bl.revision_id
             JOIN boards b ON b.id = br.board_id
             LEFT JOIN parts p ON p.id = bl.part_id
             WHERE b.name = ?1 AND br.name = ?2
             ORDER BY bl.reference",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
    let mut dialogs = String::new();
    for row in statement
        .query_map(params![board, revision], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, f64>(7)?,
                row.get::<_, bool>(8)?,
                row.get::<_, f64>(9)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (
            line_id,
            reference,
            identifier,
            part,
            company_part,
            substitute,
            description,
            quantity,
            dnp,
            loss,
        ) = row.map_err(operation_error)?;
        let edit_dialog_id = format!("bom-line-edit-{line_id}");
        let edit_form = format!(
            "<form method=\"post\" action=\"/bom/line-update\">
               <input type=\"hidden\" name=\"line_id\" value=\"{line_id}\">
               <label>{}<input name=\"identifier\" value=\"{}\" required></label>
               <label>{}<input name=\"description\" value=\"{}\"></label>
               <label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" value=\"{quantity}\" required></label>
               <label>DNP<select name=\"dnp\" aria-label=\"DNP\">
                 <option value=\"false\" {}>{}</option>
                 <option value=\"true\" {}>DNP</option>
               </select></label>
               <label>{}<input name=\"expected_loss\" type=\"number\" step=\"any\" min=\"0\" value=\"{loss}\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Identificador" } else { "Identifier" },
            escape_html(&identifier),
            if pt { "Descrição" } else { "Description" },
            escape_html(&description),
            if pt { "Quantidade" } else { "Quantity" },
            if dnp { "" } else { "selected" },
            if pt { "Não" } else { "No" },
            if dnp { "selected" } else { "" },
            if pt { "Perda esperada" } else { "Expected loss" },
            if pt { "Salvar" } else { "Save" }
        );
        dialogs.push_str(&action_dialog(
            &edit_dialog_id,
            if pt {
                "Editar linha da BOM"
            } else {
                "Edit BOM line"
            },
            pt,
            &edit_form,
        ));
        let link_dialog_id = format!("bom-line-link-{line_id}");
        let link_form = format!(
            "<form method=\"post\" action=\"/bom/line-link\">
               <input type=\"hidden\" name=\"line_id\" value=\"{line_id}\">
               <label>{}<select name=\"part\" required><option value=\"\">—</option>{parts}</select></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Componente" } else { "Component" },
            if pt { "Vincular componente" } else { "Link component" }
        );
        dialogs.push_str(&action_dialog(
            &link_dialog_id,
            if pt {
                "Vincular componente à linha"
            } else {
                "Link component to BOM line"
            },
            pt,
            &link_form,
        ));
        let hidden = format!("<input type=\"hidden\" name=\"line_id\" value=\"{line_id}\">");
        let actions = format!(
            "{}{}{}",
            menu_dialog_button(&edit_dialog_id, if pt { "Editar" } else { "Edit" }),
            menu_dialog_button(
                &link_dialog_id,
                if pt {
                    "Vincular componente"
                } else {
                    "Link component"
                }
            ),
            menu_form(
                "/bom/line-delete",
                &hidden,
                if pt { "Excluir" } else { "Delete" },
                true
            )
        );
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.0}</td><td>{}</td><td>{:.0}</td><td class=\"row-actions\">{}</td></tr>",
            escape_html(&reference),
            escape_html(&identifier),
            escape_html(&part),
            escape_html(&company_part),
            escape_html(&substitute),
            escape_html(&description),
            quantity,
            if dnp { "DNP" } else { "—" },
            loss,
            row_menu(pt, &actions)
        );
    }
    if rows_html.is_empty() {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "A BOM selecionada não possui linhas."
            } else {
                "The selected BOM has no lines."
            }
        ));
    }
    Ok(format!(
        "<div class=\"table-wrap\"><table><thead><tr>
         <th>Ref</th><th>Identifier</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>DNP</th><th>{}</th><th class=\"no-sort\">{}</th>
         </tr></thead><tbody>{}</tbody></table></div>{dialogs}",
        if pt { "Componente" } else { "Component" },
        if pt { "Código interno" } else { "Company part" },
        if pt { "Substituto" } else { "Substitute" },
        if pt { "Descrição" } else { "Description" },
        if pt { "Quantidade" } else { "Quantity" },
        if pt {
            "Perda esperada"
        } else {
            "Expected loss"
        },
        if pt { "Ações" } else { "Actions" },
        rows_html
    ))
}

#[allow(clippy::too_many_lines)]
async fn builds(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BuildsQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let boards = board_options(&connection)?;
    let revisions = revision_options(&connection)?;
    let parts = part_options(&connection)?;
    let locations = location_options(&connection)?;
    let purchase_lists = purchase_list_options(&connection)?;
    let build_orders = build_order_options(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let board_select = selected_select_field(
        "board",
        if pt { "Placa" } else { "Board" },
        &boards,
        true,
        query.board.as_deref(),
    );
    let revision_select = selected_select_field(
        "revision",
        if pt { "Revisão" } else { "Revision" },
        &revisions,
        true,
        query.revision.as_deref(),
    );
    let orders_table = build_orders_table(&connection, pt)?;
    let purchase_lists_table = purchase_lists_table(&connection, pt)?;
    let bom_table = bom_contents_table(
        &connection,
        query.board.as_deref(),
        query.revision.as_deref(),
        &parts,
        pt,
    )?;
    let availability = match (query.board.as_deref(), query.revision.as_deref()) {
        (Some(board), Some(revision)) => {
            let buildable = build::available_quantity(&connection, board, revision)?;
            format!(
                "<span class=\"badge\">{}: {:.0}</span>",
                if pt {
                    "Montagens possíveis"
                } else {
                    "Buildable units"
                },
                buildable
            )
        }
        _ => String::new(),
    };
    let part_select = select_field(
        "part",
        if pt { "Componente" } else { "Component" },
        &parts,
        true,
    );
    let output_part_select = select_field(
        "output_part",
        if pt {
            "Placa montada"
        } else {
            "Assembled board"
        },
        &parts,
        true,
    );
    let output_location_select = select_field(
        "output_location",
        if pt {
            "Local da placa"
        } else {
            "Board location"
        },
        &locations,
        true,
    );
    let purchase_list_select = format!(
        "<label>{}<select name=\"list_id\" required><option value=\"\">—</option>{}</select></label>",
        if pt {
            "Lista de compras"
        } else {
            "Purchase list"
        },
        purchase_lists
    );
    let build_order_select = format!(
        "<label>{}<select name=\"order_id\" required><option value=\"\">—</option>{}</select></label>",
        if pt {
            "Ordem de montagem"
        } else {
            "Build order"
        },
        build_orders
    );
    let purchase_request_fields = format!(
        "<input type=\"hidden\" name=\"board\" value=\"{}\">
         <input type=\"hidden\" name=\"revision\" value=\"{}\">",
        escape_html(query.board.as_deref().unwrap_or("")),
        escape_html(query.revision.as_deref().unwrap_or(""))
    );
    let extra_actions = format!(
        "{}{}",
        action_panel(
            if pt {
                "Planejar montagem"
            } else {
                "Plan build"
            },
            &format!(
                "<form method=\"get\" action=\"/build/plan\">{}{}<button type=\"submit\">{}</button></form>",
                board_select,
                revision_select,
                if pt { "Planejar" } else { "Plan" }
            )
        ),
        action_panel(
            if pt {
                "Reservar montagem"
            } else {
                "Reserve build"
            },
            &format!(
                "<form method=\"post\" action=\"/build/reserve\">{}{}<label>{}<input name=\"quantity\" type=\"number\" step=\"1\" min=\"1\" required></label><button type=\"submit\">{}</button></form>",
                board_select,
                revision_select,
                if pt { "Quantidade" } else { "Quantity" },
                if pt { "Reservar" } else { "Reserve" }
            )
        ),
    );
    Ok(Html(page(
        &state,
        if pt { "Montagens" } else { "Builds" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p>
             <a class=\"button secondary\" href=\"/reports/build\">{}</a></div>
             <section class=\"card\"><form class=\"inline\" method=\"get\" action=\"/builds\">
               {}{}<button type=\"submit\">{}</button>
             </form><div class=\"toolbar\"><span>{}</span></div></section>
             <h2>{}</h2>{}
             <h2>{}</h2>{}
             <h2>{}</h2>{}
             <section class=\"card workflow-summary\">
               <h2>{}</h2>
               <p>{}</p>
               <ol><li>{}</li><li>{}</li><li>{}</li><li>{}</li></ol>
             </section>
             <div class=\"grid\">
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/build/prepare\">
               {}{}<label>{}<input name=\"quantity\" type=\"number\" step=\"1\" min=\"1\" required></label>
               <button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/bom/purchase-list\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"1\" min=\"1\" value=\"1\" required></label>
               <button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"get\" action=\"/bom/purchase-list\">
               {}<button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"get\" action=\"/bom/purchase-list\">
               {}<button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/purchase/manual\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               <label>{}<input name=\"reason\"></label><button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/build/consume\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"1\" min=\"1\" required></label>
               {}{}
               <button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/build/loss\">
               {}{}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               <label>{}<input name=\"reason\" required></label><button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/build/cancel\">
               {}<button type=\"submit\">{}</button>
             </form></details></div>{extra_actions}",
            if pt {
                "Planeje a montagem, compre o que faltar e registre o consumo"
            } else {
                "Plan the build, buy shortages and record consumption"
            },
            if pt { "Relatório de montagens" } else { "Build report" },
            board_select,
            revision_select,
            if pt { "Mostrar BOM" } else { "Show BOM" },
            availability,
            if pt { "Montagens planejadas e executadas" } else { "Planned and executed builds" },
            orders_table,
            if pt { "Conteúdo da BOM selecionada" } else { "Selected BOM contents" },
            bom_table,
            if pt { "Listas de compras" } else { "Purchase lists" },
            purchase_lists_table,
            if pt { "Fluxo operacional" } else { "Operational workflow" },
            if pt {
                "O sistema reserva automaticamente quando o estoque atende a BOM. Caso contrário, cria uma lista de compras."
            } else {
                "The system reserves automatically when stock covers the BOM. Otherwise it creates a purchase list."
            },
            if pt { "Selecione a BOM e a quantidade." } else { "Select the BOM and quantity." },
            if pt { "Receba a lista de compras; os itens entram no estoque." } else { "Receive the purchase list; items enter stock." },
            if pt { "Consuma os componentes da ordem." } else { "Consume the order components." },
            if pt { "Ao concluir, a placa montada é adicionada ao estoque." } else { "When complete, the assembled board is added to stock." },
            if pt { "Planejar montagem" } else { "Plan build" },
            board_select,
            revision_select,
            if pt { "Quantidade de placas" } else { "Board quantity" },
            if pt { "Reservar ou criar compra" } else { "Reserve or create purchase" },
            if pt { "Gerar ordem de compra para a BOM" } else { "Generate purchase order for BOM" },
            purchase_request_fields,
            if pt { "Quantidade de montagens" } else { "Build quantity" },
            if pt { "Gerar ordem de compra" } else { "Generate purchase order" },
            if pt { "Consultar lista de compras" } else { "Show purchase list" },
            purchase_list_select.clone(),
            if pt { "Consultar" } else { "Show" },
            if pt { "Abrir lista para receber compra" } else { "Open list to receive purchase" },
            purchase_list_select,
            if pt { "Abrir lista" } else { "Open list" },
            if pt { "Criar lista de compras manual" } else { "Create manual purchase list" },
            part_select.clone(),
            if pt { "Quantidade" } else { "Quantity" },
            if pt { "Motivo (opcional)" } else { "Reason (optional)" },
            if pt { "Criar lista" } else { "Create list" },
            if pt { "Consumir componentes da montagem" } else { "Consume build components" },
            build_order_select.clone(),
            if pt { "Quantidade montada" } else { "Built quantity" },
            output_part_select,
            output_location_select,
            if pt { "Consumir e adicionar placa ao estoque" } else { "Consume and add board to stock" },
            if pt { "Registrar perda" } else { "Register loss" },
            build_order_select,
            part_select,
            if pt { "Quantidade perdida" } else { "Lost quantity" },
            if pt { "Motivo" } else { "Reason" },
            if pt { "Registrar perda" } else { "Register loss" },
            if pt { "Cancelar reserva" } else { "Cancel reservation" },
            build_order_select,
            if pt { "Cancelar montagem" } else { "Cancel build" },
        ),
    )))
}

async fn build_prepare(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildPrepareForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = build::prepare(&connection, &form.board, &form.revision, form.quantity)?;
    Ok(maintenance_page(&state, "/builds", &message))
}

async fn manual_purchase(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ManualPurchaseForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = bom::create_manual_purchase_list(
        &connection,
        &form.part,
        form.quantity,
        form.reason
            .as_deref()
            .filter(|value| !value.trim().is_empty()),
    )?;
    Ok(maintenance_page(&state, "/builds", &message))
}

async fn build_plan(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BuildPlanQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::plan(&connection, &query.board, &query.revision)?;
    Ok(Html(page(
        &state,
        "Build plan",
        &format!(
            "<p>{}</p><pre>{}</pre>",
            escape_html("Back to boards"),
            escape_html(&result)
        ),
    )))
}

async fn build_reserve(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildReserveForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::reserve(
        &connection,
        &build::BuildReserveInput {
            board: form.board,
            revision: form.revision,
            quantity: form.quantity,
        },
    )?;
    Ok(maintenance_page(&state, "/builds", &result))
}

async fn build_consume(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildConsumeForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::consume(
        &connection,
        &build::BuildConsumeInput {
            order_id: form.order_id,
            quantity: form.quantity,
            output_part: form.output_part.filter(|value| !value.trim().is_empty()),
            output_location: form
                .output_location
                .filter(|value| !value.trim().is_empty()),
        },
    )?;
    Ok(maintenance_page(&state, "/builds", &result))
}

async fn build_loss(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildLossForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::loss(
        &connection,
        &build::BuildLossInput {
            order_id: form.order_id,
            part: form.part,
            quantity: form.quantity,
            reason: form.reason,
        },
    )?;
    Ok(maintenance_page(&state, "/builds", &result))
}

async fn build_cancel(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildCancelForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::cancel(&connection, form.order_id)?;
    Ok(maintenance_page(&state, "/builds", &result))
}

async fn update_build_status(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildStatusForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = build::update_status(&connection, form.order_id, &form.status)?;
    Ok(maintenance_page(&state, "/builds", &message))
}

async fn delete_build(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildDeleteForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let message = build::delete(&connection, form.order_id)?;
    Ok(maintenance_page(&state, "/builds", &message))
}

type ResultHtml = Result<Html<String>>;

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

fn connection(state: &AppState) -> Result<rusqlite::Connection> {
    let path = database_path(&state.data_dir);
    if !path.exists() {
        return Err(AppError::Operation(format!(
            "database not found at {}",
            path.display()
        )));
    }
    let connection = open_database(&path)?;
    apply_migrations(&connection)?;
    Ok(connection)
}

fn select_options(
    connection: &rusqlite::Connection,
    query: &str,
    numeric_value: bool,
) -> Result<String> {
    let mut statement = connection.prepare(query).map_err(operation_error)?;
    let mut rows = statement.query([]).map_err(operation_error)?;
    let mut options = String::new();
    while let Some(row) = rows.next().map_err(operation_error)? {
        if numeric_value {
            let value: i64 = row.get(0).map_err(operation_error)?;
            let label: String = row.get(1).map_err(operation_error)?;
            let _ = write!(
                options,
                "<option value=\"{}\">{}</option>",
                value,
                escape_html(&label)
            );
        } else {
            let value: String = row.get(0).map_err(operation_error)?;
            let label: String = row.get(1).map_err(operation_error)?;
            let _ = write!(
                options,
                "<option value=\"{}\">{}</option>",
                escape_html(&value),
                escape_html(&label)
            );
        }
    }
    Ok(options)
}

fn part_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT p.part_number,
                 p.part_number || ' · ' || COALESCE(m.name, 'Sem fabricante')
          FROM parts p
          LEFT JOIN manufacturers m ON m.id = p.manufacturer_id
          ORDER BY p.part_number",
        false,
    )
}

fn location_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT name, name || COALESCE(' · ' || description, '')
          FROM locations
          ORDER BY name",
        false,
    )
}

fn board_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT name, name || COALESCE(' · ' || description, '')
          FROM boards
          WHERE name <> '__manual_purchasing__'
          ORDER BY name",
        false,
    )
}

fn revision_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT br.name, b.name || ' · revisão ' || br.name
          FROM board_revisions br
          JOIN boards b ON b.id = br.board_id
          WHERE b.name <> '__manual_purchasing__'
          ORDER BY b.name, br.name",
        false,
    )
}

fn purchase_list_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT pl.id,
                 '#' || pl.id || ' · ' || b.name || ' · revisão ' || br.name ||
                 ' · ' || pl.status
          FROM purchase_lists pl
          JOIN board_revisions br ON br.id = pl.revision_id
          JOIN boards b ON b.id = br.board_id
          ORDER BY pl.id DESC",
        true,
    )
}

fn build_order_options(connection: &rusqlite::Connection) -> Result<String> {
    select_options(
        connection,
        "SELECT bo.id,
                 '#' || bo.id || ' · ' || b.name || ' · revisão ' || br.name ||
                 ' · ' || bo.status
          FROM build_orders bo
          JOIN board_revisions br ON br.id = bo.revision_id
          JOIN boards b ON b.id = br.board_id
          ORDER BY bo.id DESC",
        true,
    )
}

fn select_field(name: &str, label: &str, options: &str, required: bool) -> String {
    format!(
        "<label>{label}<select name=\"{name}\" {required}><option value=\"\">—</option>{options}</select></label>",
        label = escape_html(label),
        name = escape_html(name),
        required = if required { "required" } else { "" },
        options = options
    )
}

#[allow(clippy::too_many_lines)]
fn action_panel(summary: &str, body: &str) -> String {
    format!(
        "<details class=\"panel\"><summary>{}</summary>{body}</details>",
        escape_html(summary)
    )
}

#[allow(clippy::too_many_lines)]
fn page(state: &AppState, title: &str, body: &str) -> String {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let daily_backups = crate::transfer::daily_backups(&state.data_dir);
    let mut daily_restore = if daily_backups.is_empty() {
        format!(
            "<p class=\"muted\">{}</p>",
            if pt {
                "Nenhum backup diário disponível."
            } else {
                "No daily backups available."
            }
        )
    } else {
        let mut options = String::new();
        for backup in &daily_backups {
            let label = backup
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let _ = write!(
                options,
                "<option value=\"{}\">{}</option>",
                escape_html(&backup.to_string_lossy()),
                escape_html(label)
            );
        }
        format!(
            "<form method=\"post\" action=\"/restore\">
               <label>{}<select name=\"input\" required>{options}</select></label>
               <button class=\"danger\" type=\"submit\">{}</button>
             </form>",
            if pt {
                "Backup diário para restaurar"
            } else {
                "Daily backup to restore"
            },
            if pt {
                "Restaurar backup diário"
            } else {
                "Restore daily backup"
            }
        )
    };
    if !daily_backups.is_empty() {
        let _ = write!(
            daily_restore,
            "<p class=\"muted\">{}</p>",
            if pt {
                "Ou informe outro caminho no painel de restauração."
            } else {
                "Or inform another path in the restore form."
            }
        );
    }
    let help_shortcuts = if pt {
        "<dt>/</dt><dd>Focar a busca da tela</dd>\
         <dt>1-5</dt><dd>Componentes, Estoque, BOM, Montagens, Movimentação</dd>\
         <dt>p s b m</dt><dd>Atalhos diretos para as telas principais</dd>\
         <dt>a</dt><dd>Focar a barra de ações</dd>\
         <dt>↑ ↓ Home End Enter</dt><dd>Selecionar linha da tabela e abrir</dd>\
         <dt>r</dt><dd>Atualizar a tela</dd>\
         <dt>d</dt><dd>Voltar ao painel</dd>\
         <dt>?</dt><dd>Abrir esta ajuda</dd>\
         <dt>Esc</dt><dd>Fechar diálogo ou sair do campo</dd>"
    } else {
        "<dt>/</dt><dd>Focus the screen search</dd>\
         <dt>1-5</dt><dd>Parts, Stock, BOM, Builds, Movements</dd>\
         <dt>p s b m</dt><dd>Direct shortcuts to the main screens</dd>\
         <dt>a</dt><dd>Focus the action bar</dd>\
         <dt>↑ ↓ Home End Enter</dt><dd>Select a table row and open it</dd>\
         <dt>r</dt><dd>Refresh the screen</dd>\
         <dt>d</dt><dd>Back to the dashboard</dd>\
         <dt>?</dt><dd>Open this help</dd>\
         <dt>Esc</dt><dd>Close a dialog or leave the field</dd>"
    };
    let nav = [
        ("/", "⌂", if pt { "Painel" } else { "Dashboard" }),
        ("/parts", "◈", if pt { "Componentes" } else { "Parts" }),
        ("/stock", "▣", if pt { "Estoque" } else { "Stock" }),
        (
            "/movements",
            "⇄",
            if pt { "Movimentação" } else { "Movements" },
        ),
        (
            "/boards",
            "▤",
            if pt {
                "Placas e BOMs"
            } else {
                "Boards and BOMs"
            },
        ),
        ("/builds", "⚙", if pt { "Montagens" } else { "Builds" }),
    ];
    let mut top_tabs = String::new();
    for (href, _icon, label) in nav {
        let _ = write!(top_tabs, "<a href=\"{href}\">{}</a>", escape_html(label));
    }
    format!(
        r#"<!doctype html><html lang="{lang}"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · PartNest</title>
<link rel="stylesheet" href="/assets/app.css"></head><body>
<div class="shell">
  <header class="topbar">
    <a class="brand" href="/"><span class="brand-mark">P</span><span><strong>PartNest</strong><small>{tagline}</small></span></a>
    <nav class="top-tabs" aria-label="{nav_label}">{top_tabs}</nav>
    <div class="global-actions">
      <button class="button secondary" type="button" data-open-dialog="global-export-dialog">{export_json}</button>
      <button class="button secondary" type="button" data-open-dialog="global-backup-dialog">{backup}</button>
      <button class="button secondary" type="button" data-open-dialog="global-restore-dialog">{restore}</button>
      <div class="theme-tabs" role="tablist" aria-label="Theme">
        <button class="theme-tab" type="button" data-theme-tab="light">☀ {light}</button>
        <button class="theme-tab" type="button" data-theme-tab="dark">☾ {dark}</button>
      </div>
    </div>
  </header>
  <div class="app-layout">
    <aside class="sidebar">
      <div class="sidebar-section">{nav_section}</div>
      <a href="/">⌂ <span>{dashboard}</span></a>
      <div class="sidebar-section">{inventory}</div>
      <a href="/parts">◈ <span>{parts}</span></a>
      <a href="/stock">▣ <span>{stock}</span></a>
      <a href="/movements">⇄ <span>{movements}</span></a>
      <div class="sidebar-section">{engineering}</div>
      <a href="/boards">▤ <span>{boards}</span></a>
      <a href="/builds">⚙ <span>{builds}</span></a>
      <div class="sidebar-section">{reports}</div>
      <a href="/reports/stock">◒ <span>{stock}</span></a>
      <a href="/reports/build">◴ <span>{builds}</span></a>
      <div class="status">● {offline}</div>
    </aside>
    <main>
      <div class="screen-heading"><p class="eyebrow">PartNest workspace</p><h1>{title}</h1></div>
      <div class="command-bar" data-command-bar><span class="action-label">{actions}</span></div>
      <div class="screen-body">{body}</div>
    </main>
  </div>
</div>
<footer class="statusbar"><span class="status-message" data-status-message>{ready}</span><span>PartNest · {version}</span></footer>
<dialog class="modal" id="global-export-dialog">
  <div class="modal-header"><h2>{export_title}</h2><button class="modal-close" type="button" aria-label="Close" data-close-dialog>×</button></div>
  <form method="post" action="/export">
    <label>{format}<select name="format"><option value="json">JSON</option><option value="csv">{csv_parts}</option><option value="stock-csv">{csv_stock}</option></select></label>
    <label>{output}<input name="output" required></label>
    <button type="submit">{export_button}</button>
  </form>
</dialog>
<dialog class="modal" id="global-backup-dialog">
  <div class="modal-header"><h2>{backup_title}</h2><button class="modal-close" type="button" aria-label="Close" data-close-dialog>×</button></div>
  <form method="post" action="/backup">
    <label>{backup_output}<input name="output" required></label>
    <button class="confirm-button" type="submit">{backup_button}</button>
  </form>
</dialog>
<dialog class="modal" id="global-restore-dialog">
  <div class="modal-header"><h2>{restore_title}</h2><button class="modal-close" type="button" aria-label="Close" data-close-dialog>×</button></div>
  {daily_restore}
  <form method="post" action="/restore">
    <label>{restore_input}<input name="input" required></label>
    <button class="danger" type="submit">{restore_button}</button>
  </form>
</dialog>
<dialog class="modal" id="help-dialog">
  <div class="modal-header"><h2>{help_title}</h2><button class="modal-close" type="button" aria-label="Close" data-close-dialog>×</button></div>
  <dl class="help-list">{help_shortcuts}</dl>
</dialog>
<script src="/assets/app.js"></script></body></html>"#,
        lang = if pt { "pt-BR" } else { "en" },
        title = escape_html(title),
        tagline = if pt {
            "offline · banco local"
        } else {
            "offline · local database"
        },
        nav_label = if pt { "Navegação" } else { "Navigation" },
        top_tabs = top_tabs,
        export_json = if pt { "Exportar JSON" } else { "Export JSON" },
        backup = "Backup",
        restore = if pt { "Restaurar" } else { "Restore" },
        light = if pt { "Claro" } else { "Light" },
        dark = if pt { "Escuro" } else { "Dark" },
        nav_section = if pt { "Navegação" } else { "Navigation" },
        dashboard = if pt { "Painel" } else { "Dashboard" },
        inventory = if pt { "Inventário" } else { "Inventory" },
        parts = if pt { "Componentes" } else { "Parts" },
        stock = if pt { "Estoque" } else { "Stock" },
        movements = if pt { "Movimentação" } else { "Movements" },
        engineering = if pt { "Engenharia" } else { "Engineering" },
        boards = if pt {
            "Placas e BOMs"
        } else {
            "Boards and BOMs"
        },
        builds = if pt { "Montagens" } else { "Builds" },
        reports = if pt { "Relatórios" } else { "Reports" },
        offline = if pt {
            "Offline · banco local"
        } else {
            "Offline · local database"
        },
        actions = if pt { "Ações" } else { "Actions" },
        body = body,
        ready = if pt { "Pronto" } else { "Ready" },
        export_title = if pt { "Exportar dados" } else { "Export data" },
        format = if pt { "Formato" } else { "Format" },
        csv_parts = if pt {
            "CSV de componentes"
        } else {
            "Components CSV"
        },
        csv_stock = if pt { "CSV de estoque" } else { "Stock CSV" },
        output = if pt {
            "Caminho do arquivo de saída"
        } else {
            "Output file path"
        },
        export_button = if pt { "Exportar" } else { "Export" },
        backup_title = if pt { "Criar backup" } else { "Create backup" },
        backup_output = if pt {
            "Caminho do arquivo de backup"
        } else {
            "Backup output path"
        },
        backup_button = if pt { "Criar backup" } else { "Create backup" },
        restore_title = if pt {
            "Restaurar backup"
        } else {
            "Restore backup"
        },
        restore_input = if pt {
            "Caminho do backup de entrada"
        } else {
            "Backup input path"
        },
        restore_button = if pt { "Restaurar" } else { "Restore" },
        help_title = if pt {
            "Ajuda e atalhos"
        } else {
            "Help and shortcuts"
        },
        version = env!("CARGO_PKG_VERSION"),
    )
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{dashboard_metrics, escape_html};

    #[test]
    fn escapes_html_text() {
        assert_eq!(
            escape_html("<script>alert(\"x\")</script>"),
            "&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;"
        );
    }

    #[test]
    fn dashboard_counts_waiting_purchase_lists() {
        let connection = Connection::open_in_memory().expect("database should open");
        crate::catalog::apply_migration(&connection).expect("catalog schema should exist");
        crate::inventory::apply_migration(&connection).expect("inventory schema should exist");
        crate::bom::apply_migration(&connection).expect("bom schema should exist");
        crate::build::apply_migration(&connection).expect("build schema should exist");
        connection
            .execute("INSERT INTO boards (name) VALUES ('controller')", [])
            .expect("board should exist");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name) VALUES (1, 'A')",
                [],
            )
            .expect("revision should exist");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, status) VALUES (1, 'waiting')",
                [],
            )
            .expect("waiting list should exist");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, status) VALUES (1, 'executed')",
                [],
            )
            .expect("executed list should exist");

        let (_, _, purchases, _) =
            dashboard_metrics(&connection).expect("dashboard metrics should load");
        assert_eq!(purchases, 1);
    }

    use std::{
        fs,
        path::{Path, PathBuf},
        process, thread,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    use reqwest::blocking::{Client, Response};
    use serde_json::{Value, json};

    use crate::{
        Language,
        distributors::{self, test_support::FakeDistributorServer},
        farnell,
    };

    fn temporary_directory() -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be valid")
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("partnest-web-test-{}-{suffix}", process::id()));
        fs::create_dir_all(&directory).expect("temporary directory should be created");
        let database = crate::database_path(&directory);
        let connection = crate::open_database(&database).expect("database should open");
        crate::apply_migrations(&connection).expect("migrations should apply");
        directory
    }

    fn spawn_web_server(data_dir: &Path) -> String {
        spawn_web_server_with_distributors(
            data_dir,
            distributors::DistributorSettings::from_environment(),
        )
    }

    fn spawn_web_server_with_distributors(
        data_dir: &Path,
        distributor_settings: distributors::DistributorSettings,
    ) -> String {
        spawn_web_server_with_config(data_dir, distributor_settings, None)
    }

    fn spawn_web_server_with_config(
        data_dir: &Path,
        distributor_settings: distributors::DistributorSettings,
        web_token: Option<&str>,
    ) -> String {
        let listener =
            std::net::TcpListener::bind(("127.0.0.1", 0)).expect("temporary port should bind");
        let port = listener
            .local_addr()
            .expect("listener should have an address")
            .port();
        drop(listener);
        let directory = data_dir.to_path_buf();
        let server_token = web_token.map(str::to_owned);
        thread::spawn(move || {
            let _ = super::serve_with_config(
                directory,
                Language::English,
                "127.0.0.1",
                port,
                distributor_settings,
                server_token,
            );
        });
        let base = format!("http://127.0.0.1:{port}");
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("http client should build");
        for _ in 0..200 {
            let mut request = client.get(format!("{base}/health"));
            if let Some(token) = web_token {
                request = request.header("Authorization", format!("Bearer {token}"));
            }
            if let Ok(response) = request.send()
                && response.status().is_success()
            {
                return base;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("web server did not start at {base}");
    }

    fn client() -> Client {
        Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("http client should build")
    }

    fn success_body(response: Response, expected: &str) -> String {
        let status = response.status();
        let body = response.text().expect("response body should be readable");
        assert!(status.is_success(), "unexpected status {status}: {body}");
        assert!(
            body.contains(expected),
            "expected {expected:?} in response body: {body}"
        );
        body
    }

    fn error_body(response: Response, expected: &str) -> String {
        let status = response.status();
        let body = response.text().expect("response body should be readable");
        assert!(
            !status.is_success(),
            "expected an error, got {status}: {body}"
        );
        assert!(
            body.contains(expected),
            "expected {expected:?} in error body: {body}"
        );
        body
    }

    fn post_json(client: &Client, url: &str, body: &Value) -> Response {
        client
            .post(url)
            .json(body)
            .send()
            .expect("request should complete")
    }

    fn post_form(client: &Client, url: &str, fields: &[(&str, &str)]) -> Response {
        client
            .post(url)
            .form(fields)
            .send()
            .expect("request should complete")
    }

    fn post_upload(
        client: &Client,
        url: &str,
        file_name: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Response {
        let boundary = "----partnest-test-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        client
            .post(url)
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .expect("upload request should complete")
    }

    fn write_fixture(directory: &Path, name: &str, content: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, content).expect("fixture should be written");
        path
    }

    fn query_i64(directory: &Path, sql: &str) -> i64 {
        let connection =
            crate::open_database(&crate::database_path(directory)).expect("database should open");
        connection
            .query_row(sql, [], |row| row.get(0))
            .expect("query should return a row")
    }

    fn create_part_payload(part: &str, company: &str, mpn: &str) -> Value {
        json!({
            "part_number": part,
            "company_part_number": company,
            "manufacturer": "Acme",
            "manufacturer_part_number": mpn,
            "description": "Test component",
            "category": "ic",
            "value": "1.5",
            "unit": "each",
            "footprint": "SOT-23",
            "currency": "USD",
            "symbol": "U1"
        })
    }

    #[test]
    fn movement_reversal_keeps_original_and_exposes_pair_in_api_and_web() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-REVERSE", "CMP-REVERSE", "MPN-REVERSE"),
        );
        success_body(response, "PART-REVERSE");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/in"),
            &json!({
                "part": "PART-REVERSE",
                "quantity": 3.0,
                "location": "Drawer R",
                "lot": "LOT-R",
                "unit_cost": 0.25
            }),
        );
        success_body(response, "Added");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/out"),
            &json!({
                "part": "PART-REVERSE",
                "quantity": 1.0,
                "location": "Drawer R",
                "reason": "calibration"
            }),
        );
        success_body(response, "Removed");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/movement-delete"),
            &json!({ "movement_id": 2 }),
        );
        success_body(
            response,
            "Reversed stock movement 2 with compensating movement 3",
        );
        let stock: Value = client
            .get(format!("{base}/api/v1/stock?search=PART-REVERSE"))
            .send()
            .expect("stock request should complete")
            .json()
            .expect("stock response should be JSON");
        assert_eq!(stock["items"][0]["quantity_on_hand"], 3.0);
        assert_eq!(stock["items"][0]["quantity_reserved"], 0.0);
        assert_eq!(stock["items"][0]["quantity_available"], 3.0);

        let movements: Value = client
            .get(format!("{base}/api/v1/movements?search=PART-REVERSE"))
            .send()
            .expect("movements request should complete")
            .json()
            .expect("movements response should be JSON");
        let rows = movements["items"]
            .as_array()
            .expect("movements should contain an items array");
        assert_eq!(rows.len(), 3);
        let original = rows
            .iter()
            .find(|row| row["event_id"] == "movement:2")
            .expect("original movement should remain");
        assert_eq!(original["event_type"], "issue");
        assert_eq!(original["reversed_by"], 3);
        assert!(original["reversal_of"].is_null());
        let compensation = rows
            .iter()
            .find(|row| row["event_id"] == "movement:3")
            .expect("compensating movement should be listed");
        assert_eq!(compensation["event_type"], "receipt");
        assert_eq!(compensation["reversal_of"], 2);
        assert!(compensation["reversed_by"].is_null());

        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/movement-delete"),
            &json!({ "movement_id": 2 }),
        );
        error_body(response, "already reversed by movement 3");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/movement-delete"),
            &json!({ "movement_id": 3 }),
        );
        error_body(response, "compensating entry");

        let html = client
            .get(format!("{base}/movements?search=PART-REVERSE"))
            .send()
            .expect("movements page should load")
            .text()
            .expect("movements page should be text");
        assert!(html.contains("Reversal of #2"), "{html}");
        assert!(html.contains("Reversed by #3"), "{html}");
        assert!(!html.contains("name=\"movement_id\" value=\"2\""));
        assert!(!html.contains("name=\"movement_id\" value=\"3\""));
        assert!(html.contains("name=\"movement_id\" value=\"1\""));
        std::fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn web_and_api_search_and_movement_filters_share_catalog_criteria() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-SEARCH", "CMP-SEARCH", "MPN-SEARCH"),
        );
        success_body(response, "PART-SEARCH");
        let mut other = create_part_payload("PART-OTHER", "CMP-OTHER", "MPN-OTHER");
        other["manufacturer"] = json!("Othermaker");
        other["description"] = json!("Unrelated sensor");
        let response = post_json(&client, &format!("{base}/api/v1/parts"), &other);
        success_body(response, "PART-OTHER");

        for (route, payload, message) in [
            (
                "/api/v1/parts/aliases",
                json!({
                    "part": "PART-SEARCH",
                    "value": "ALIAS-SEARCH",
                    "kind": "legacy"
                }),
                "Added alias to PART-SEARCH",
            ),
            (
                "/api/v1/parts/parameters",
                json!({
                    "part": "PART-SEARCH",
                    "name": "Voltage",
                    "value": "3V3",
                    "unit": "V"
                }),
                "Added parameter to PART-SEARCH",
            ),
            (
                "/api/v1/parts/tags",
                json!({ "part": "PART-SEARCH", "tag": "rf-radio" }),
                "Added tag to PART-SEARCH",
            ),
        ] {
            let response = post_json(&client, &format!("{base}{route}"), &payload);
            success_body(response, message);
        }

        for search in ["ALIAS-SEARCH", "rf-radio", "3V3", "Othermaker", "Acme"] {
            let parts: Value = client
                .get(format!("{base}/api/v1/parts?search={search}"))
                .send()
                .expect("parts API request should complete")
                .json()
                .expect("parts API response should be JSON");
            let rows = parts["items"]
                .as_array()
                .expect("parts response should contain an items array");
            let expected = if search == "Othermaker" {
                "PART-OTHER"
            } else {
                "PART-SEARCH"
            };
            assert_eq!(rows.len(), 1, "search {search} should match one part");
            assert_eq!(rows[0]["part_number"], expected);
        }
        let none: Value = client
            .get(format!("{base}/api/v1/parts?search=missing-token"))
            .send()
            .expect("empty parts API request should complete")
            .json()
            .expect("empty parts API response should be JSON");
        assert_eq!(none["items"].as_array().map(Vec::len), Some(0));
        assert_eq!(none["page"], 1);
        assert_eq!(none["page_size"], 25);
        assert_eq!(none["total"], 0);
        assert_eq!(none["total_pages"], 1);

        let parts_html = client
            .get(format!("{base}/parts?search=rf-radio"))
            .send()
            .expect("parts page should load")
            .text()
            .expect("parts page should be text");
        assert!(parts_html.contains("PART-SEARCH"));
        assert!(parts_html.contains("value=\"rf-radio\""));
        assert!(!parts_html.contains("PART-OTHER"));
        let parts_html = client
            .get(format!("{base}/parts?search=missing-token"))
            .send()
            .expect("empty parts page should load")
            .text()
            .expect("empty parts page should be text");
        assert!(parts_html.contains("No components found."));
        assert!(!parts_html.contains("PART-SEARCH"));

        for (part, quantity, location) in [
            ("PART-SEARCH", 4.0, "Drawer S"),
            ("PART-OTHER", 2.0, "Drawer O"),
        ] {
            let response = post_json(
                &client,
                &format!("{base}/api/v1/stock/in"),
                &json!({ "part": part, "quantity": quantity, "location": location }),
            );
            success_body(response, "Added");
        }

        for (search, expected_part) in [("rf-radio", "PART-SEARCH"), ("Othermaker", "PART-OTHER")] {
            let stock: Value = client
                .get(format!("{base}/api/v1/stock?search={search}"))
                .send()
                .expect("stock API request should complete")
                .json()
                .expect("stock API response should be JSON");
            let rows = stock["items"]
                .as_array()
                .expect("stock response should contain an items array");
            assert_eq!(rows.len(), 1, "stock search {search} should match one row");
            assert_eq!(rows[0]["part_number"], expected_part);
        }
        let stock_html = client
            .get(format!("{base}/stock?search=rf-radio"))
            .send()
            .expect("stock page should load")
            .text()
            .expect("stock page should be text");
        assert!(stock_html.contains("<td>PART-SEARCH</td><td>Drawer S</td>"));
        assert!(!stock_html.contains("<td>PART-OTHER</td>"));
        assert!(!stock_html.contains("<td>Drawer O</td>"));
        let stock_html = client
            .get(format!("{base}/stock?search=missing-token"))
            .send()
            .expect("empty stock page should load")
            .text()
            .expect("empty stock page should be text");
        assert!(stock_html.contains("No stock found for this filter."));

        let response = post_json(
            &client,
            &format!("{base}/api/v1/purchases/manual"),
            &json!({ "part": "PART-SEARCH", "quantity": 2.0, "reason": "reorder" }),
        );
        success_body(response, "Created manual purchase list");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/out"),
            &json!({
                "part": "PART-SEARCH",
                "quantity": 1.0,
                "location": "Drawer S",
                "reason": "calibration"
            }),
        );
        success_body(response, "Removed");

        let issues: Value = client
            .get(format!("{base}/api/v1/movements?search=calibration"))
            .send()
            .expect("movements API request should complete")
            .json()
            .expect("movements API response should be JSON");
        let issue_rows = issues["items"]
            .as_array()
            .expect("movements should contain an items array");
        assert_eq!(issue_rows.len(), 1);
        assert_eq!(issue_rows[0]["event_type"], "issue");
        assert_eq!(issue_rows[0]["component"], "PART-SEARCH");
        assert_eq!(issue_rows[0]["source"], "Drawer S");

        let purchases: Value = client
            .get(format!("{base}/api/v1/movements?type=purchase"))
            .send()
            .expect("purchase movements request should complete")
            .json()
            .expect("purchase movements response should be JSON");
        let purchase_rows = purchases["items"]
            .as_array()
            .expect("movements should contain an items array");
        assert_eq!(purchase_rows.len(), 1);
        assert_eq!(purchase_rows[0]["event_type"], "purchase");
        assert_eq!(purchase_rows[0]["status"], "waiting");

        let tag_movements: Value = client
            .get(format!("{base}/api/v1/movements?search=rf-radio"))
            .send()
            .expect("tagged movements request should complete")
            .json()
            .expect("tagged movements response should be JSON");
        let tagged_rows = tag_movements["items"]
            .as_array()
            .expect("movements should contain an items array");
        assert_eq!(tagged_rows.len(), 2);
        assert!(
            tagged_rows
                .iter()
                .all(|row| row["component"] == "PART-SEARCH")
        );

        let unknown: Value = client
            .get(format!("{base}/api/v1/movements?type=missing"))
            .send()
            .expect("unknown type request should complete")
            .json()
            .expect("unknown type response should be JSON");
        assert_eq!(unknown["items"].as_array().map(Vec::len), Some(0));

        let movements_html = client
            .get(format!("{base}/movements?search=calibration&type=issue"))
            .send()
            .expect("movements page should load")
            .text()
            .expect("movements page should be text");
        assert!(movements_html.contains("PART-SEARCH"));
        assert!(movements_html.contains("Drawer S"));
        assert!(movements_html.contains("value=\"issue\" selected"));
        let movements_html = client
            .get(format!("{base}/movements?type=purchase"))
            .send()
            .expect("purchase movements page should load")
            .text()
            .expect("purchase movements page should be text");
        assert!(movements_html.contains("purchase:"));
        assert!(!movements_html.contains("Drawer S"));
        let movements_html = client
            .get(format!("{base}/movements?search=missing-token"))
            .send()
            .expect("empty movements page should load")
            .text()
            .expect("empty movements page should be text");
        assert!(movements_html.contains("No movements found."));

        let openapi: Value = client
            .get(format!("{base}/api/v1/openapi.json"))
            .send()
            .expect("openapi request should complete")
            .json()
            .expect("openapi response should be JSON");
        let parameters = openapi["paths"]["/api/v1/movements"]["get"]["parameters"]
            .as_array()
            .expect("movement parameters should be listed");
        assert!(parameters.iter().any(|param| param["name"] == "search"));
        assert!(parameters.iter().any(|param| param["name"] == "type"));
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn web_purchase_list_links_orphan_lines_and_manages_status() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-LINK", "CMP-LINK", "MPN-LINK"),
        );
        success_body(response, "PART-LINK");

        let response = post_form(
            &client,
            &format!("{base}/boards/add"),
            &[
                ("name", "purchase-ux"),
                ("description", "Purchase UX board"),
            ],
        );
        success_body(response, "Created board purchase-ux");

        let bom = write_fixture(
            &data_dir,
            "purchase-ux-bom.csv",
            "Reference,Quantity,MPN\nU1,1,UNKNOWN-LINK\n",
        );
        let bom_path = bom.to_string_lossy().into_owned();
        let response = post_form(
            &client,
            &format!("{base}/bom/import"),
            &[
                ("board", "purchase-ux"),
                ("revision", "A"),
                ("file", bom_path.as_str()),
            ],
        );
        success_body(response, "Imported");

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-list"),
            &[
                ("board", "purchase-ux"),
                ("revision", "A"),
                ("quantity", "1"),
            ],
        );
        success_body(response, "Created purchase list");

        let list_id = query_i64(
            &data_dir,
            "SELECT id FROM purchase_lists ORDER BY id LIMIT 1",
        );
        let line_id = query_i64(
            &data_dir,
            "SELECT id FROM purchase_lines ORDER BY id LIMIT 1",
        );
        let list_id_text = list_id.to_string();
        let line_id_text = line_id.to_string();

        let list_page = client
            .get(format!("{base}/bom/purchase-list?list_id={list_id}"))
            .send()
            .expect("purchase list page should load")
            .text()
            .expect("purchase list page should be text");
        assert!(list_page.contains("action=\"/bom/purchase-status\""));
        assert!(list_page.contains("name=\"return_to\" value=\"list\""));
        assert!(list_page.contains("action=\"/bom/purchase-delete\""));
        assert!(list_page.contains("action=\"/bom/purchase-line-link\""));
        assert!(list_page.contains("UNKNOWN-LINK"));
        assert!(!list_page.contains("action=\"/bom/receive\""));

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-line-link"),
            &[
                ("list_id", "999"),
                ("line_id", line_id_text.as_str()),
                ("part", "PART-LINK"),
            ],
        );
        error_body(response, "not found in purchase list");

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-line-link"),
            &[
                ("list_id", list_id_text.as_str()),
                ("line_id", line_id_text.as_str()),
                ("part", "PART-LINK"),
            ],
        );
        let body = success_body(response, "Linked purchase line");
        assert!(body.contains(&format!("href=\"/bom/purchase-list?list_id={list_id}\"")));

        {
            let connection = crate::open_database(&crate::database_path(&data_dir))
                .expect("database should open");
            let bom_part: Option<i64> = connection
                .query_row("SELECT part_id FROM bom_lines", [], |row| row.get(0))
                .expect("BOM line part should load");
            let purchase_part: Option<i64> = connection
                .query_row("SELECT part_id FROM purchase_lines", [], |row| row.get(0))
                .expect("purchase line part should load");
            assert!(bom_part.is_some());
            assert_eq!(bom_part, purchase_part);
        }

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-line-link"),
            &[
                ("list_id", list_id_text.as_str()),
                ("line_id", line_id_text.as_str()),
                ("part", "PART-LINK"),
            ],
        );
        error_body(response, "already linked to a catalog component");

        let linked_page = client
            .get(format!("{base}/bom/purchase-list?list_id={list_id}"))
            .send()
            .expect("linked purchase list page should load")
            .text()
            .expect("linked purchase list page should be text");
        assert!(linked_page.contains("action=\"/bom/receive\""));
        assert!(!linked_page.contains("action=\"/bom/purchase-line-link\""));

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-status"),
            &[
                ("list_id", list_id_text.as_str()),
                ("status", "executed"),
                ("return_to", "list"),
            ],
        );
        let body = success_body(response, "Updated purchase list");
        assert!(body.contains(&format!("href=\"/bom/purchase-list?list_id={list_id}\"")));

        let executed_page = client
            .get(format!("{base}/bom/purchase-list?list_id={list_id}"))
            .send()
            .expect("executed purchase list page should load")
            .text()
            .expect("executed purchase list page should be text");
        assert!(executed_page.contains("value=\"executed\" selected"));
        assert!(!executed_page.contains("action=\"/bom/purchase-delete\""));

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-status"),
            &[
                ("list_id", list_id_text.as_str()),
                ("status", "waiting"),
                ("return_to", "list"),
            ],
        );
        success_body(response, "Updated purchase list");

        let waiting_page = client
            .get(format!("{base}/bom/purchase-list?list_id={list_id}"))
            .send()
            .expect("waiting purchase list page should load")
            .text()
            .expect("waiting purchase list page should be text");
        assert!(waiting_page.contains("action=\"/bom/purchase-delete\""));

        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-delete"),
            &[("list_id", list_id_text.as_str())],
        );
        let body = success_body(response, "Deleted purchase list");
        assert!(body.contains("href=\"/movements\""));
        let lists = query_i64(&data_dir, "SELECT COUNT(*) FROM purchase_lists");
        assert_eq!(lists, 0);
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn api_supports_catalog_stock_board_export_and_maintenance_routes() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let openapi: Value = client
            .get(format!("{base}/api/v1/openapi.json"))
            .send()
            .expect("openapi request should complete")
            .json()
            .expect("openapi response should be JSON");
        for path in [
            "/api/v1/parts",
            "/api/v1/parts/update",
            "/api/v1/parts/enrich",
            "/api/v1/parts/delete",
            "/api/v1/parts/import",
            "/api/v1/distributors/lookup",
            "/api/v1/parts/tags",
            "/api/v1/movements",
            "/api/v1/stock/import",
            "/api/v1/boards/update",
            "/api/v1/boards/delete",
            "/api/v1/boms/lines/update",
            "/api/v1/purchases/receive",
            "/api/v1/builds/status",
            "/api/v1/builds/delete",
            "/api/v1/export",
            "/api/v1/backup",
            "/api/v1/restore",
        ] {
            assert!(
                openapi["paths"].get(path).is_some(),
                "openapi should document {path}"
            );
        }

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-100", "CMP-100", "LM100"),
        );
        success_body(response, "PART-100");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/tags"),
            &json!({ "part": "PART-100", "tag": "power" }),
        );
        success_body(response, "Added tag to PART-100");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/tags/update"),
            &json!({ "part": "PART-100", "old_tag": "power", "tag": "regulator" }),
        );
        success_body(response, "Updated tag for PART-100");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/tags/delete"),
            &json!({ "part": "PART-100", "tag": "regulator" }),
        );
        success_body(response, "Deleted tag regulator from PART-100");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/update"),
            &json!({
                "part": "PART-100",
                "company_part_number": "CMP-101",
                "manufacturer": "Acme",
                "manufacturer_part_number": "LM100",
                "description": "Updated regulator",
                "category": "ic",
                "value": "2.0",
                "unit": "each",
                "footprint": "SOT-23",
                "currency": "USD"
            }),
        );
        success_body(response, "PART-100");
        let parts = client
            .get(format!("{base}/api/v1/parts?search=PART-100"))
            .send()
            .expect("parts request should complete")
            .text()
            .expect("parts response should be text");
        assert!(parts.contains("CMP-101"));

        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/in"),
            &json!({
                "part": "PART-100",
                "quantity": 5.0,
                "location": "Drawer A"
            }),
        );
        success_body(response, "Added 5.000 units of PART-100 to Drawer A");
        let stock_csv = write_fixture(
            &data_dir,
            "api-stock.csv",
            "part_number,quantity,location\nPART-100,2,Drawer B\n",
        );
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/import"),
            &json!({ "file": stock_csv }),
        );
        success_body(response, "Imported 1 stock entry");
        let stock = client
            .get(format!("{base}/api/v1/stock?search=PART-100"))
            .send()
            .expect("stock request should complete")
            .text()
            .expect("stock response should be text");
        assert!(stock.contains("Drawer A"));
        assert!(stock.contains("Drawer B"));
        client
            .get(format!("{base}/api/v1/stock/reconcile"))
            .send()
            .expect("reconcile request should complete");
        client
            .get(format!("{base}/api/v1/stock/history?part=PART-100"))
            .send()
            .expect("history request should complete");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/boards"),
            &json!({ "name": "api-board", "description": "API board" }),
        );
        success_body(response, "api-board");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/boards/update"),
            &json!({
                "board": "api-board",
                "name": "api-board-v2",
                "description": "Updated API board"
            }),
        );
        success_body(response, "Updated board api-board-v2");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/boards/delete"),
            &json!({ "board": "api-board-v2", "revision": "-" }),
        );
        success_body(response, "Deleted board api-board-v2");

        for (format, expected) in [
            ("csv", "Exported component table"),
            ("stock-csv", "Exported stock table"),
            ("json", "Exported PartNest data"),
        ] {
            let output = data_dir.join(format!("export.{format}"));
            let response = post_json(
                &client,
                &format!("{base}/api/v1/export"),
                &json!({ "format": format, "output": output }),
            );
            success_body(response, expected);
            assert!(output.exists(), "exported file should exist: {format}");
            let content = fs::read_to_string(&output).expect("export should be readable");
            assert!(content.contains("PART-100"));
        }
        let output = data_dir.join("invalid.out");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/export"),
            &json!({ "format": "xml", "output": output }),
        );
        error_body(response, "supported export formats");

        let dashboard = client
            .get(format!("{base}/"))
            .send()
            .expect("dashboard should load")
            .text()
            .expect("dashboard should be text");
        assert!(dashboard.contains("Restore daily backup"));
        assert!(dashboard.contains("partnest-"));

        let backup = data_dir.join("api-backup.db");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/backup"),
            &json!({ "output": backup }),
        );
        success_body(response, "Created database backup");
        assert!(backup.exists());
        let response = post_json(
            &client,
            &format!("{base}/api/v1/restore"),
            &json!({ "input": backup }),
        );
        success_body(response, "Restored database");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/delete"),
            &json!({ "part": "PART-100" }),
        );
        error_body(response, "is referenced by stock balances");
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn api_supports_bom_build_and_purchase_routes() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-BUILD", "CMP-BUILD", "MPN-BUILD"),
        );
        success_body(response, "PART-BUILD");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/stock/in"),
            &json!({
                "part": "PART-BUILD",
                "quantity": 2.0,
                "location": "Drawer A"
            }),
        );
        success_body(response, "Added 2.000 units");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/boards"),
            &json!({ "name": "build-board", "description": "Build board" }),
        );
        success_body(response, "build-board");
        let bom = write_fixture(
            &data_dir,
            "api-bom.csv",
            "Reference,Quantity,MPN,Description\nU1,1,MPN-BUILD,Regulator\n",
        );
        let response = post_json(
            &client,
            &format!("{base}/api/v1/boms/import"),
            &json!({
                "board": "build-board",
                "revision": "A",
                "file": bom
            }),
        );
        success_body(response, "Imported");
        let contents = client
            .get(format!(
                "{base}/api/v1/boms/contents?board=build-board&revision=A"
            ))
            .send()
            .expect("contents request should complete")
            .text()
            .expect("contents response should be text");
        assert!(contents.contains("U1"));
        let line_id = query_i64(&data_dir, "SELECT id FROM bom_lines ORDER BY id LIMIT 1");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/boms/lines/update"),
            &json!({ "line_id": line_id, "quantity": 2.0 }),
        );
        success_body(response, "Updated BOM line");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/boms/lines/link"),
            &json!({ "line_id": line_id, "part": "CMP-BUILD" }),
        );
        success_body(response, "Linked BOM line");

        let plan = client
            .get(format!(
                "{base}/api/v1/builds/plan?board=build-board&revision=A"
            ))
            .send()
            .expect("plan request should complete")
            .text()
            .expect("plan response should be text");
        assert!(plan.contains("buildable=1"));
        let response = post_json(
            &client,
            &format!("{base}/api/v1/builds/prepare"),
            &json!({
                "board": "build-board",
                "revision": "A",
                "quantity": 1.0
            }),
        );
        success_body(response, "reserved build order");
        let order_id = query_i64(
            &data_dir,
            "SELECT id FROM build_orders ORDER BY id DESC LIMIT 1",
        );
        let response = post_json(
            &client,
            &format!("{base}/api/v1/builds/status"),
            &json!({ "order_id": order_id, "status": "cancelled" }),
        );
        success_body(response, "Cancelled build order");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/builds/delete"),
            &json!({ "order_id": order_id }),
        );
        success_body(response, "Deleted build order");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/purchases/manual"),
            &json!({
                "part": "PART-BUILD",
                "quantity": 2.0,
                "reason": "api test"
            }),
        );
        success_body(response, "Created manual purchase list");
        let list_id = query_i64(
            &data_dir,
            "SELECT id FROM purchase_lists ORDER BY id DESC LIMIT 1",
        );
        let response = post_json(
            &client,
            &format!("{base}/api/v1/purchases/receive"),
            &json!({
                "list_id": list_id,
                "part": "PART-BUILD",
                "quantity": 1.0,
                "location": "Drawer C",
                "lot": "API-LOT",
                "unit_cost": 0.5
            }),
        );
        success_body(response, "Received");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/purchases/status"),
            &json!({ "list_id": list_id, "status": "executed" }),
        );
        success_body(response, "Updated purchase list");
        let response = post_json(
            &client,
            &format!("{base}/api/v1/purchases/delete"),
            &json!({ "list_id": list_id }),
        );
        error_body(
            response,
            "executed or received purchase lists cannot be deleted",
        );
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn web_supports_board_build_upload_export_and_detailed_feedback() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-WEB", "CMP-WEB", "MPN-WEB"),
        );
        success_body(response, "PART-WEB");

        let parts_csv = b"part_number,company_part_number,manufacturer,manufacturer_part_number,description\nPART-UPLOAD,CMP-UP,Acme,MPN-UP,Uploaded component\n";
        let response = post_upload(
            &client,
            &format!("{base}/parts/import-upload"),
            "components.csv",
            "text/csv",
            parts_csv,
        );
        success_body(response, "Imported 1 component(s)");
        let parts = client
            .get(format!("{base}/api/v1/parts?search=PART-UPLOAD"))
            .send()
            .expect("parts request should complete")
            .text()
            .expect("parts response should be text");
        assert!(parts.contains("CMP-UP"));

        let stock_csv =
            b"part_number,quantity,location,lot,unit_cost\nPART-UPLOAD,4,Drawer U,LOT-U,0.5\n";
        let response = post_upload(
            &client,
            &format!("{base}/stock/import-upload"),
            "stock.csv",
            "text/csv",
            stock_csv,
        );
        success_body(response, "Imported 1 stock entry");
        let stock_xml = br#"<stock><item manufacturer_part_number="MPN-UP" quantity="2" location="Drawer X" /></stock>"#;
        let response = post_upload(
            &client,
            &format!("{base}/stock/import-upload"),
            "stock.xml",
            "application/xml",
            stock_xml,
        );
        success_body(response, "Imported 1 stock entry");
        let stock = client
            .get(format!("{base}/api/v1/stock?search=PART-UPLOAD"))
            .send()
            .expect("stock request should complete")
            .text()
            .expect("stock response should be text");
        assert!(stock.contains("Drawer U"));
        assert!(stock.contains("Drawer X"));

        let stock_page = client
            .get(format!("{base}/stock"))
            .send()
            .expect("stock page should load")
            .text()
            .expect("stock page should be text");
        assert!(stock_page.contains("name=\"unit_cost\""));
        assert!(stock_page.contains("name=\"reason\""));
        let response = post_form(
            &client,
            &format!("{base}/stock/in"),
            &[
                ("part", "PART-UPLOAD"),
                ("quantity", "3"),
                ("location", "Drawer U"),
            ],
        );
        success_body(response, "Added 3.000 units of PART-UPLOAD to Drawer U");
        let response = post_form(
            &client,
            &format!("{base}/stock/in"),
            &[
                ("part", "PART-UPLOAD"),
                ("quantity", "2"),
                ("location", "Drawer U"),
                ("lot", "WEB-LOT"),
                ("unit_cost", "1.25"),
            ],
        );
        success_body(response, "Added 2.000 units of PART-UPLOAD to Drawer U");
        {
            let connection = crate::open_database(&crate::database_path(&data_dir))
                .expect("database should open");
            let unit_cost: f64 = connection
                .query_row(
                    "SELECT unit_cost FROM stock_movements
                     WHERE source = 'web' ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .expect("unit cost should be recorded");
            assert_eq!(unit_cost, 1.25);
        }
        let response = post_form(
            &client,
            &format!("{base}/stock/in"),
            &[
                ("part", "PART-UPLOAD"),
                ("quantity", "1"),
                ("location", "Drawer U"),
                ("unit_cost", "not-a-number"),
            ],
        );
        error_body(response, "unit_cost must be a number");
        let response = post_form(
            &client,
            &format!("{base}/stock/out"),
            &[
                ("part", "PART-UPLOAD"),
                ("quantity", "1"),
                ("location", "Drawer U"),
                ("reason", "assembly test"),
            ],
        );
        success_body(response, "Removed 1.000 units of PART-UPLOAD from Drawer U");
        {
            let connection = crate::open_database(&crate::database_path(&data_dir))
                .expect("database should open");
            let reason: String = connection
                .query_row(
                    "SELECT reason FROM stock_movements
                     WHERE movement_type = 'issue' ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .expect("issue reason should be recorded");
            assert_eq!(reason, "assembly test");
        }

        let response = post_form(
            &client,
            &format!("{base}/boards/add"),
            &[("name", "webboard"), ("description", "Web board")],
        );
        success_body(response, "Created board webboard");
        let bom = write_fixture(
            &data_dir,
            "web-bom.csv",
            "Reference,Quantity,MPN,Description\nU1,1,MPN-UP,Uploaded component\n",
        );
        let bom_path = bom.to_string_lossy().into_owned();
        let response = post_form(
            &client,
            &format!("{base}/bom/import"),
            &[
                ("board", "webboard"),
                ("revision", "A"),
                ("file", bom_path.as_str()),
            ],
        );
        success_body(response, "Imported");
        let boards = client
            .get(format!("{base}/boards"))
            .send()
            .expect("boards page should load")
            .text()
            .expect("boards page should be text");
        assert!(boards.contains("action=\"/boards/update\""));
        assert!(boards.contains("action=\"/boards/delete\""));
        let response = post_form(
            &client,
            &format!("{base}/boards/update"),
            &[
                ("board", "webboard"),
                ("revision", "A"),
                ("name", "webboard"),
                ("description", "Updated web board"),
                ("revision_name", "B"),
                ("source_file", "webboard.kicad_sch"),
            ],
        );
        success_body(response, "Updated board webboard revision B");
        let response = post_form(
            &client,
            &format!("{base}/boards/delete"),
            &[("board", "webboard"), ("revision", "B")],
        );
        success_body(response, "Deleted board webboard revision B");
        let response = post_form(
            &client,
            &format!("{base}/boards/add"),
            &[("name", "emptyboard"), ("description", "No revisions")],
        );
        success_body(response, "Created board emptyboard");
        let response = post_form(
            &client,
            &format!("{base}/boards/delete"),
            &[("board", "emptyboard"), ("revision", "-")],
        );
        success_body(response, "Deleted board emptyboard");

        let response = post_form(
            &client,
            &format!("{base}/boards/add"),
            &[("name", "webbuild"), ("description", "Build board")],
        );
        success_body(response, "Created board webbuild");
        let response = post_form(
            &client,
            &format!("{base}/bom/import"),
            &[
                ("board", "webbuild"),
                ("revision", "A"),
                ("file", bom_path.as_str()),
            ],
        );
        success_body(response, "Imported");
        let response = post_form(
            &client,
            &format!("{base}/build/prepare"),
            &[("board", "webbuild"), ("revision", "A"), ("quantity", "1")],
        );
        success_body(response, "reserved build order");
        let order_id = query_i64(
            &data_dir,
            "SELECT bo.id FROM build_orders bo
             JOIN board_revisions br ON br.id = bo.revision_id
             JOIN boards b ON b.id = br.board_id
             WHERE b.name = 'webbuild' ORDER BY bo.id DESC LIMIT 1",
        );
        let builds = client
            .get(format!("{base}/builds"))
            .send()
            .expect("builds page should load")
            .text()
            .expect("builds page should be text");
        assert!(builds.contains("action=\"/build/status\""));
        assert!(builds.contains("action=\"/build/delete\""));
        let report = client
            .get(format!("{base}/reports/build"))
            .send()
            .expect("build report should load")
            .text()
            .expect("build report should be text");
        assert!(report.contains("<th>Purchase list</th>"), "{report}");
        assert!(report.contains("<td>webbuild</td>"), "{report}");
        assert!(report.contains("<td>purchase_list=0</td>"), "{report}");
        let response = post_form(
            &client,
            &format!("{base}/build/status"),
            &[
                ("order_id", order_id.to_string().as_str()),
                ("status", "cancelled"),
            ],
        );
        success_body(response, "Cancelled build order");
        let response = post_form(
            &client,
            &format!("{base}/build/delete"),
            &[("order_id", order_id.to_string().as_str())],
        );
        success_body(response, "Deleted build order");
        let response = post_form(
            &client,
            &format!("{base}/bom/purchase-status"),
            &[("list_id", "999"), ("status", "waiting")],
        );
        error_body(response, "purchase list not found: 999");

        for (format, expected) in [
            ("json", "Exported PartNest data"),
            ("csv", "Exported component table"),
            ("stock-csv", "Exported stock table"),
        ] {
            let output = data_dir.join(format!("web-export.{format}"));
            let output = output.to_string_lossy().into_owned();
            let response = post_form(
                &client,
                &format!("{base}/export"),
                &[("format", format), ("output", output.as_str())],
            );
            success_body(response, expected);
            let content = fs::read_to_string(&output).expect("export should exist");
            assert!(content.contains("PART-UPLOAD") || content.contains("PART-WEB"));
        }
        let output = data_dir.join("web-export.invalid");
        let output = output.to_string_lossy().into_owned();
        let response = post_form(
            &client,
            &format!("{base}/export"),
            &[("format", "xml"), ("output", output.as_str())],
        );
        error_body(
            response,
            "supported export formats are json, csv and stock-csv",
        );
    }

    const WEB_FARNELL_RESPONSE: &str = r#"{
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

    const WEB_FARNELL_OTHER_RESPONSE: &str = r#"{
        "manufacturerPartNumberSearchReturn": {
            "products": [{
                "manufacturerPartNumber": "OTHER-PART",
                "displayName": "Other regulator",
                "brandName": "Acme"
            }]
        }
    }"#;

    #[allow(clippy::too_many_lines)]
    #[test]
    fn web_and_api_support_distributor_lookup_review_enrichment_and_errors() {
        let data_dir = temporary_directory();
        let distributor_server = FakeDistributorServer::start(|path, _| {
            if path.contains("ERROR") {
                (500, r#"{"error":"upstream unavailable"}"#.to_owned())
            } else if path.contains("LM7805") {
                (200, WEB_FARNELL_RESPONSE.to_owned())
            } else {
                (200, WEB_FARNELL_OTHER_RESPONSE.to_owned())
            }
        });
        let settings = distributors::DistributorSettings {
            digikey: None,
            farnell: Some(farnell::Config {
                api_key: "test-key".to_owned(),
                store_id: "pt.farnell.com".to_owned(),
                api_url: format!("{}/farnell", distributor_server.base_url),
            }),
            mouser: None,
        };
        let base = spawn_web_server_with_distributors(&data_dir, settings);
        let client = client();

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-DIST", "CMP-DIST", "LM7805"),
        );
        success_body(response, "PART-DIST");

        let lookup: Value = client
            .get(format!("{base}/api/v1/distributors/lookup?mpn=LM7805"))
            .send()
            .expect("lookup request should complete")
            .json()
            .expect("lookup response should be JSON");
        assert_eq!(lookup["mpn"], "LM7805");
        assert_eq!(lookup["matched"], true);
        assert_eq!(lookup["proposal"]["distributor"], "Farnell");
        assert_eq!(lookup["proposal"]["mpn"], "LM7805");
        assert_eq!(lookup["proposal"]["manufacturer"], "Texas Instruments");
        assert_eq!(lookup["proposal"]["description"], "Linear regulator");
        assert_eq!(lookup["proposal"]["footprint"], "TO-220-3");
        assert_eq!(
            lookup["proposal"]["datasheet_url"],
            "https://example.com/lm7805.pdf"
        );
        assert_eq!(
            lookup["proposal"]["parameters"].as_array().map(Vec::len),
            Some(2)
        );
        let untouched: String = {
            let connection =
                crate::open_database(&crate::database_path(&data_dir)).expect("database opens");
            connection
                .query_row(
                    "SELECT description FROM parts WHERE part_number = 'PART-DIST'",
                    [],
                    |row| row.get(0),
                )
                .expect("part should exist")
        };
        assert_eq!(untouched, "Test component");

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/enrich"),
            &json!({
                "part": "PART-DIST",
                "mpn": "LM7805",
                "distributor": "Farnell",
                "manufacturer": "Texas Instruments",
                "description": "API reviewed regulator",
                "category": "PMIC",
                "footprint": "TO-220-3",
                "datasheet_url": "https://example.com/reviewed.pdf",
                "product_url": "",
                "reference_description": "Reviewed datasheet",
                "parameters": [
                    {"name": "Package / Case", "value": "TO-220-3"},
                    {"name": "Output Voltage", "value": "5 V"}
                ]
            }),
        );
        success_body(response, "Enriched part PART-DIST from Farnell (LM7805)");

        let connection =
            crate::open_database(&crate::database_path(&data_dir)).expect("database opens");
        let (manufacturer, description, category, footprint): (String, String, String, String) =
            connection
                .query_row(
                    "SELECT m.name, p.description, p.category, p.footprint
                     FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
                     WHERE p.part_number = 'PART-DIST'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .expect("part should be readable");
        assert_eq!(manufacturer, "Texas Instruments");
        assert_eq!(description, "API reviewed regulator");
        assert_eq!(category, "PMIC");
        assert_eq!(footprint, "TO-220-3");
        let parameter_rows: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM part_parameters pp
                 JOIN parts p ON p.id = pp.part_id
                 WHERE p.part_number = 'PART-DIST'",
                [],
                |row| row.get(0),
            )
            .expect("parameters should be counted");
        assert_eq!(parameter_rows, 2);
        let (reference_type, url, reference_description): (String, String, String) = connection
            .query_row(
                "SELECT cr.reference_type, cr.url, cr.description
                 FROM catalog_references cr
                 JOIN part_references pr ON pr.reference_id = cr.id
                 JOIN parts p ON p.id = pr.part_id
                 WHERE p.part_number = 'PART-DIST'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("reference should exist");
        assert_eq!(reference_type, "datasheet");
        assert_eq!(url, "https://example.com/reviewed.pdf");
        assert_eq!(reference_description, "Reviewed datasheet");

        let no_match: Value = client
            .get(format!("{base}/api/v1/distributors/lookup?mpn=NOTFOUND"))
            .send()
            .expect("no-match lookup request should complete")
            .json()
            .expect("no-match response should be JSON");
        assert_eq!(no_match["mpn"], "NOTFOUND");
        assert_eq!(no_match["matched"], false);
        assert!(no_match["proposal"].is_null());
        assert_eq!(no_match["attempts"][0]["status"], "no_match");
        assert_eq!(no_match["attempts"][0]["returned"][0], "OTHER-PART");

        let response = client
            .get(format!("{base}/api/v1/distributors/lookup?mpn=ERROR"))
            .send()
            .expect("error lookup request should complete");
        error_body(response, "Farnell product search failed (500");

        let html = client
            .get(format!("{base}/parts/view?part=PART-DIST"))
            .send()
            .expect("part view should load")
            .text()
            .expect("part view should be text");
        assert!(html.contains("action=\"/parts/lookup\""), "{html}");
        assert!(html.contains("Look up distributors"), "{html}");

        let response = post_form(
            &client,
            &format!("{base}/parts/lookup"),
            &[("part", "PART-DIST"), ("mpn", "LM7805")],
        );
        let review_html = success_body(response, "Review distributor data");
        assert!(
            review_html.contains("action=\"/parts/enrich\""),
            "{review_html}"
        );
        assert!(
            review_html.contains("value=\"Linear regulator\""),
            "{review_html}"
        );
        assert!(review_html.contains("Apply reviewed data"), "{review_html}");

        let parameters = json!([
            {"name": "Package / Case", "value": "TO-220-3"},
            {"name": "Output Voltage", "value": "5 V"}
        ])
        .to_string();
        let response = post_form(
            &client,
            &format!("{base}/parts/enrich"),
            &[
                ("part", "PART-DIST"),
                ("mpn", "LM7805"),
                ("distributor", "Farnell"),
                ("manufacturer", "Texas Instruments"),
                ("description", "UI reviewed regulator"),
                ("category", "PMIC"),
                ("footprint", "TO-220-3"),
                ("datasheet_url", "https://example.com/ui-review.pdf"),
                ("product_url", ""),
                ("reference_description", "UI reviewed datasheet"),
                ("parameters", parameters.as_str()),
            ],
        );
        success_body(response, "Enriched part PART-DIST from Farnell (LM7805)");
        let connection =
            crate::open_database(&crate::database_path(&data_dir)).expect("database opens");
        let (description, url): (String, String) = connection
            .query_row(
                "SELECT p.description, cr.url
                 FROM parts p
                 JOIN part_references pr ON pr.part_id = p.id
                 JOIN catalog_references cr ON cr.id = pr.reference_id
                 WHERE p.part_number = 'PART-DIST'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("updated part should be readable");
        assert_eq!(description, "UI reviewed regulator");
        assert_eq!(url, "https://example.com/ui-review.pdf");

        let response = post_form(
            &client,
            &format!("{base}/parts/lookup"),
            &[("part", "PART-DIST"), ("mpn", "NOTFOUND")],
        );
        let no_match_html = success_body(response, "no exact match for NOTFOUND");
        assert!(no_match_html.contains("nothing applied"), "{no_match_html}");
        assert!(
            !no_match_html.contains("Apply reviewed data"),
            "{no_match_html}"
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT description FROM parts WHERE part_number = 'PART-DIST'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .expect("part should be readable"),
            "UI reviewed regulator"
        );

        let response = post_form(
            &client,
            &format!("{base}/parts/lookup"),
            &[("part", "PART-DIST"), ("mpn", "ERROR")],
        );
        error_body(response, "Farnell product search failed (500");
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn pagination_and_symbol_are_consistent_in_web_and_api() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        for (part, company, mpn, symbol) in [
            ("PART-PAGE-1", "CMP-PAGE-1", "MPN-PAGE-1", "SYM-ALPHA"),
            ("PART-PAGE-2", "CMP-PAGE-2", "MPN-PAGE-2", "SYM-GAMMA"),
            ("PART-PAGE-3", "CMP-PAGE-3", "MPN-PAGE-3", "SYM-GAMMA"),
        ] {
            let mut payload = create_part_payload(part, company, mpn);
            payload["symbol"] = json!(symbol);
            let response = post_json(&client, &format!("{base}/api/v1/parts"), &payload);
            success_body(response, part);
        }

        let by_symbol: Value = client
            .get(format!("{base}/api/v1/parts?search=SYM-ALPHA"))
            .send()
            .expect("symbol search should complete")
            .json()
            .expect("symbol search should be JSON");
        assert_eq!(by_symbol["total"], 1);
        assert_eq!(by_symbol["page"], 1);
        assert_eq!(by_symbol["page_size"], 25);
        assert_eq!(by_symbol["total_pages"], 1);
        assert_eq!(by_symbol["items"][0]["part_number"], "PART-PAGE-1");
        assert_eq!(by_symbol["items"][0]["symbol"], "SYM-ALPHA");

        let first_page: Value = client
            .get(format!("{base}/api/v1/parts?page_size=2"))
            .send()
            .expect("first page should complete")
            .json()
            .expect("first page should be JSON");
        assert_eq!(first_page["page"], 1);
        assert_eq!(first_page["page_size"], 2);
        assert_eq!(first_page["total"], 3);
        assert_eq!(first_page["total_pages"], 2);
        let first_items = first_page["items"]
            .as_array()
            .expect("items should be an array");
        assert_eq!(first_items.len(), 2);
        assert_eq!(first_items[0]["part_number"], "PART-PAGE-1");
        assert_eq!(first_items[1]["part_number"], "PART-PAGE-2");

        let clamped_page: Value = client
            .get(format!("{base}/api/v1/parts?page=99&page_size=2"))
            .send()
            .expect("clamped page should complete")
            .json()
            .expect("clamped page should be JSON");
        assert_eq!(clamped_page["page"], 2);
        assert_eq!(clamped_page["total_pages"], 2);
        let clamped_items = clamped_page["items"]
            .as_array()
            .expect("clamped items should be an array");
        assert_eq!(clamped_items.len(), 1);
        assert_eq!(clamped_items[0]["part_number"], "PART-PAGE-3");

        let clamped_sizes: Value = client
            .get(format!("{base}/api/v1/parts?page=0&page_size=0"))
            .send()
            .expect("size clamp should complete")
            .json()
            .expect("size clamp should be JSON");
        assert_eq!(clamped_sizes["page"], 1);
        assert_eq!(clamped_sizes["page_size"], 1);
        assert_eq!(clamped_sizes["total"], 3);
        assert_eq!(clamped_sizes["total_pages"], 3);
        assert_eq!(clamped_sizes["items"].as_array().map(Vec::len), Some(1));
        let max_sized: Value = client
            .get(format!("{base}/api/v1/parts?page_size=500"))
            .send()
            .expect("maximum page size should complete")
            .json()
            .expect("maximum page size should be JSON");
        assert_eq!(max_sized["page_size"], 100);
        assert_eq!(max_sized["items"].as_array().map(Vec::len), Some(3));

        let parts_html = client
            .get(format!("{base}/parts?search=SYM-&page_size=2"))
            .send()
            .expect("parts page should load")
            .text()
            .expect("parts page should be text");
        assert!(parts_html.contains("Page 1 of 2 (3 items)"));
        assert!(parts_html.contains("href=\"/parts?search=SYM-&amp;page=2&amp;page_size=2\""));
        assert!(parts_html.contains("PART-PAGE-1"));
        assert!(parts_html.contains("PART-PAGE-2"));
        assert!(!parts_html.contains("PART-PAGE-3"));

        let parts_last_html = client
            .get(format!("{base}/parts?search=SYM-&page=99&page_size=2"))
            .send()
            .expect("clamped parts page should load")
            .text()
            .expect("clamped parts page should be text");
        assert!(parts_last_html.contains("Page 2 of 2 (3 items)"));
        assert!(parts_last_html.contains("href=\"/parts?search=SYM-&amp;page=1&amp;page_size=2\""));
        assert!(parts_last_html.contains("PART-PAGE-3"));
        assert!(!parts_last_html.contains("PART-PAGE-1"));

        let part_view = client
            .get(format!("{base}/parts/view?part=PART-PAGE-1"))
            .send()
            .expect("part view should load")
            .text()
            .expect("part view should be text");
        assert!(part_view.contains("value=\"SYM-ALPHA\""));

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts/update"),
            &json!({
                "part": "PART-PAGE-1",
                "company_part_number": "CMP-PAGE-1",
                "manufacturer": "Acme",
                "manufacturer_part_number": "MPN-PAGE-1",
                "description": "Test component",
                "category": "ic",
                "value": "1.5",
                "unit": "each",
                "footprint": "SOT-23",
                "symbol": "SYM-DELTA",
                "currency": "USD"
            }),
        );
        success_body(response, "Updated part PART-PAGE-1");
        let updated: Value = client
            .get(format!("{base}/api/v1/parts?search=SYM-DELTA"))
            .send()
            .expect("updated symbol search should complete")
            .json()
            .expect("updated symbol search should be JSON");
        assert_eq!(updated["total"], 1);
        assert_eq!(updated["items"][0]["part_number"], "PART-PAGE-1");
        assert_eq!(updated["items"][0]["symbol"], "SYM-DELTA");
        let old_symbol: Value = client
            .get(format!("{base}/api/v1/parts?search=SYM-ALPHA"))
            .send()
            .expect("old symbol search should complete")
            .json()
            .expect("old symbol search should be JSON");
        assert_eq!(old_symbol["total"], 0);

        let response = post_form(
            &client,
            &format!("{base}/parts/update"),
            &[
                ("part", "PART-PAGE-2"),
                ("company_part_number", "CMP-PAGE-2"),
                ("manufacturer", "Acme"),
                ("manufacturer_part_number", "MPN-PAGE-2"),
                ("description", "Test component"),
                ("category", "ic"),
                ("value", "1.5"),
                ("unit", "each"),
                ("footprint", "SOT-23"),
                ("symbol", "SYM-OMEGA"),
                ("currency", "USD"),
            ],
        );
        success_body(response, "Updated part PART-PAGE-2");
        let web_updated: Value = client
            .get(format!("{base}/api/v1/parts?search=SYM-OMEGA"))
            .send()
            .expect("web updated symbol search should complete")
            .json()
            .expect("web updated symbol search should be JSON");
        assert_eq!(web_updated["total"], 1);
        assert_eq!(web_updated["items"][0]["part_number"], "PART-PAGE-2");

        for (part, location) in [
            ("PART-PAGE-1", "Drawer 1"),
            ("PART-PAGE-2", "Drawer 2"),
            ("PART-PAGE-3", "Drawer 3"),
        ] {
            let response = post_json(
                &client,
                &format!("{base}/api/v1/stock/in"),
                &json!({ "part": part, "quantity": 1.0, "location": location }),
            );
            success_body(response, "Added");
        }

        let stock_symbol: Value = client
            .get(format!("{base}/api/v1/stock?search=SYM-GAMMA"))
            .send()
            .expect("stock symbol search should complete")
            .json()
            .expect("stock symbol search should be JSON");
        assert_eq!(stock_symbol["total"], 1);
        assert_eq!(stock_symbol["items"][0]["part_number"], "PART-PAGE-3");

        let stock_clamped: Value = client
            .get(format!("{base}/api/v1/stock?page=99&page_size=2"))
            .send()
            .expect("stock clamped page should complete")
            .json()
            .expect("stock clamped page should be JSON");
        assert_eq!(stock_clamped["page"], 2);
        assert_eq!(stock_clamped["total"], 3);
        assert_eq!(stock_clamped["total_pages"], 2);
        let stock_items = stock_clamped["items"]
            .as_array()
            .expect("stock items should be an array");
        assert_eq!(stock_items.len(), 1);
        assert_eq!(stock_items[0]["part_number"], "PART-PAGE-3");
        assert_eq!(stock_items[0]["location"], "Drawer 3");

        let stock_html = client
            .get(format!("{base}/stock?search=PART-PAGE&page_size=2"))
            .send()
            .expect("stock page should load")
            .text()
            .expect("stock page should be text");
        assert!(stock_html.contains("Page 1 of 2 (3 items)"));
        assert!(stock_html.contains("href=\"/stock?search=PART-PAGE&amp;page=2&amp;page_size=2\""));
        assert!(stock_html.contains("<td>PART-PAGE-1</td><td>Drawer 1</td>"));
        assert!(!stock_html.contains("<td>PART-PAGE-3</td>"));
        let stock_last_html = client
            .get(format!("{base}/stock?search=PART-PAGE&page=99&page_size=2"))
            .send()
            .expect("clamped stock page should load")
            .text()
            .expect("clamped stock page should be text");
        assert!(stock_last_html.contains("Page 2 of 2 (3 items)"));
        assert!(stock_last_html.contains("<td>PART-PAGE-3</td><td>Drawer 3</td>"));

        let movements: Value = client
            .get(format!("{base}/api/v1/movements?type=receipt&page_size=2"))
            .send()
            .expect("movements page should complete")
            .json()
            .expect("movements page should be JSON");
        assert_eq!(movements["page"], 1);
        assert_eq!(movements["page_size"], 2);
        assert_eq!(movements["total"], 3);
        assert_eq!(movements["total_pages"], 2);
        assert_eq!(movements["items"].as_array().map(Vec::len), Some(2));

        let movements_clamped: Value = client
            .get(format!(
                "{base}/api/v1/movements?type=receipt&page=99&page_size=2"
            ))
            .send()
            .expect("clamped movements page should complete")
            .json()
            .expect("clamped movements page should be JSON");
        assert_eq!(movements_clamped["page"], 2);
        assert_eq!(movements_clamped["total_pages"], 2);
        let movement_items = movements_clamped["items"]
            .as_array()
            .expect("movement items should be an array");
        assert_eq!(movement_items.len(), 1);
        assert_eq!(movement_items[0]["component"], "PART-PAGE-1");

        let movements_symbol: Value = client
            .get(format!(
                "{base}/api/v1/movements?search=SYM-OMEGA&type=receipt"
            ))
            .send()
            .expect("movements symbol search should complete")
            .json()
            .expect("movements symbol search should be JSON");
        assert_eq!(movements_symbol["total"], 1);
        assert_eq!(movements_symbol["items"][0]["component"], "PART-PAGE-2");

        let movements_html = client
            .get(format!(
                "{base}/movements?search=PART-PAGE&type=receipt&page_size=2"
            ))
            .send()
            .expect("movements page should load")
            .text()
            .expect("movements page should be text");
        assert!(movements_html.contains("Page 1 of 2 (3 items)"));
        assert!(movements_html.contains(
            "href=\"/movements?search=PART-PAGE&amp;type=receipt&amp;page=2&amp;page_size=2\""
        ));
        let movements_last_html = client
            .get(format!(
                "{base}/movements?search=PART-PAGE&type=receipt&page=99&page_size=2"
            ))
            .send()
            .expect("clamped movements page should load")
            .text()
            .expect("clamped movements page should be text");
        assert!(movements_last_html.contains("Page 2 of 2 (3 items)"));
        assert!(movements_last_html.contains(
            "href=\"/movements?search=PART-PAGE&amp;type=receipt&amp;page=1&amp;page_size=2\""
        ));
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn openapi_documents_all_api_routes_with_schemas_and_pagination_parameters() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();
        let openapi: Value = client
            .get(format!("{base}/api/v1/openapi.json"))
            .send()
            .expect("openapi request should complete")
            .json()
            .expect("openapi response should be JSON");
        assert_eq!(openapi["openapi"], "3.0.3");
        assert_eq!(openapi["info"]["title"], "PartNest API");

        let expected_paths = [
            "/api/v1/backup",
            "/api/v1/boards",
            "/api/v1/boards/delete",
            "/api/v1/boards/update",
            "/api/v1/boms/check",
            "/api/v1/boms/contents",
            "/api/v1/boms/import",
            "/api/v1/boms/import-xml",
            "/api/v1/boms/lines/delete",
            "/api/v1/boms/lines/link",
            "/api/v1/boms/lines/update",
            "/api/v1/boms/purchase-lists",
            "/api/v1/boms/report",
            "/api/v1/boms/substitutes",
            "/api/v1/builds/cancel",
            "/api/v1/builds/consume",
            "/api/v1/builds/delete",
            "/api/v1/builds/loss",
            "/api/v1/builds/plan",
            "/api/v1/builds/prepare",
            "/api/v1/builds/report",
            "/api/v1/builds/reserve",
            "/api/v1/builds/status",
            "/api/v1/distributors/lookup",
            "/api/v1/export",
            "/api/v1/health",
            "/api/v1/movements",
            "/api/v1/openapi.json",
            "/api/v1/parts",
            "/api/v1/parts/aliases",
            "/api/v1/parts/aliases/delete",
            "/api/v1/parts/aliases/update",
            "/api/v1/parts/delete",
            "/api/v1/parts/enrich",
            "/api/v1/parts/import",
            "/api/v1/parts/parameters",
            "/api/v1/parts/parameters/delete",
            "/api/v1/parts/parameters/update",
            "/api/v1/parts/references",
            "/api/v1/parts/references/delete",
            "/api/v1/parts/references/update",
            "/api/v1/parts/tags",
            "/api/v1/parts/tags/delete",
            "/api/v1/parts/tags/update",
            "/api/v1/parts/update",
            "/api/v1/purchases/delete",
            "/api/v1/purchases/lines/update",
            "/api/v1/purchases/manual",
            "/api/v1/purchases/receive",
            "/api/v1/purchases/show",
            "/api/v1/purchases/status",
            "/api/v1/reports/stock",
            "/api/v1/restore",
            "/api/v1/stock",
            "/api/v1/stock/balance-delete",
            "/api/v1/stock/history",
            "/api/v1/stock/import",
            "/api/v1/stock/in",
            "/api/v1/stock/lot-delete",
            "/api/v1/stock/move",
            "/api/v1/stock/movement-delete",
            "/api/v1/stock/out",
            "/api/v1/stock/reconcile",
        ];
        let documented_paths = openapi["paths"]
            .as_object()
            .expect("paths should be an object");
        assert_eq!(documented_paths.len(), expected_paths.len());
        let schemas = openapi["components"]["schemas"]
            .as_object()
            .expect("component schemas should be an object");
        for path in expected_paths {
            let operations = documented_paths
                .get(path)
                .unwrap_or_else(|| panic!("missing OpenAPI path {path}"));
            let operations = operations
                .as_object()
                .unwrap_or_else(|| panic!("operations for {path} should be an object"));
            assert!(!operations.is_empty(), "no operation documented for {path}");
            for (method, operation) in operations {
                assert!(
                    operation["summary"].is_string(),
                    "{method} {path} should have a summary"
                );
                assert!(
                    operation["description"].is_string(),
                    "{method} {path} should have a description"
                );
                for status in ["200", "400", "500"] {
                    let response = &operation["responses"][status];
                    assert!(
                        response["description"].is_string(),
                        "{method} {path} {status} should have a description"
                    );
                    let schema = &response["content"]["application/json"]["schema"];
                    let reference = schema["$ref"].as_str().unwrap_or_else(|| {
                        panic!("{method} {path} {status} should reference a schema")
                    });
                    let name = reference
                        .strip_prefix("#/components/schemas/")
                        .unwrap_or_else(|| panic!("unexpected schema reference {reference}"));
                    assert!(
                        schemas.contains_key(name),
                        "{method} {path} {status} references missing schema {name}"
                    );
                }
                if method == "post" {
                    let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
                    let reference = schema["$ref"]
                        .as_str()
                        .unwrap_or_else(|| panic!("post {path} should reference a request schema"));
                    let name = reference
                        .strip_prefix("#/components/schemas/")
                        .unwrap_or_else(|| panic!("unexpected schema reference {reference}"));
                    assert!(
                        schemas.contains_key(name),
                        "post {path} references missing request schema {name}"
                    );
                    assert_eq!(operation["requestBody"]["required"], true);
                }
                if let Some(parameters) = operation.get("parameters") {
                    for parameter in parameters
                        .as_array()
                        .expect("parameters should be an array")
                    {
                        assert!(parameter["name"].is_string());
                        assert_eq!(parameter["in"], "query");
                        assert!(parameter["required"].is_boolean());
                        assert!(parameter["description"].is_string());
                        assert!(parameter["schema"].is_object());
                    }
                }
            }
        }

        for (path, names) in [
            ("/api/v1/parts", vec!["search", "page", "page_size"]),
            ("/api/v1/stock", vec!["search", "page", "page_size"]),
            (
                "/api/v1/movements",
                vec!["search", "type", "page", "page_size"],
            ),
        ] {
            let parameters = openapi["paths"][path]["get"]["parameters"]
                .as_array()
                .expect("list endpoint should have parameters");
            for name in names {
                let parameter = parameters
                    .iter()
                    .find(|parameter| parameter["name"] == name)
                    .unwrap_or_else(|| panic!("{path} should document parameter {name}"));
                if name == "page" {
                    assert_eq!(parameter["schema"]["minimum"], 1);
                    assert_eq!(parameter["schema"]["default"], 1);
                } else if name == "page_size" {
                    assert_eq!(parameter["schema"]["minimum"], 1);
                    assert_eq!(parameter["schema"]["maximum"], 100);
                    assert_eq!(parameter["schema"]["default"], 25);
                }
            }
        }
        let history_parameters = openapi["paths"]["/api/v1/stock/history"]["get"]["parameters"]
            .as_array()
            .expect("history should have parameters");
        assert_eq!(history_parameters[0]["name"], "part");
        assert_eq!(history_parameters[0]["required"], true);

        assert!(schemas["Part"]["properties"].get("symbol").is_some());
        assert!(
            schemas["PartCreateRequest"]["properties"]
                .get("symbol")
                .is_some()
        );
        assert!(
            schemas["PartUpdateRequest"]["properties"]
                .get("symbol")
                .is_some()
        );
        assert!(
            schemas["PartEnrichRequest"]["properties"]
                .get("parameters")
                .is_some()
        );
        let paginated_required = schemas["PaginatedParts"]["required"]
            .as_array()
            .expect("paginated schema should declare required fields");
        for field in ["items", "page", "page_size", "total", "total_pages"] {
            assert!(
                paginated_required.iter().any(|value| value == field),
                "PaginatedParts should require {field}"
            );
        }
        assert!(
            schemas["DistributorLookup"]["properties"]
                .get("attempts")
                .is_some()
        );
        assert!(
            schemas["DistributorAttempt"]["properties"]
                .get("status")
                .is_some()
        );
    }

    #[test]
    fn web_security_requires_token_and_rejects_cross_site_posts() {
        let data_dir = temporary_directory();
        let base = spawn_web_server_with_config(
            &data_dir,
            distributors::DistributorSettings::from_environment(),
            Some("s3cret"),
        );
        let client = client();

        let response = client
            .get(format!("{base}/health"))
            .send()
            .expect("unauthenticated request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
        assert!(
            response
                .headers()
                .get("www-authenticate")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains("Basic"))
        );
        assert_eq!(
            response
                .headers()
                .get("x-frame-options")
                .and_then(|value| value.to_str().ok()),
            Some("DENY")
        );

        let response = client
            .get(format!("{base}/health"))
            .header("Authorization", "Bearer wrong")
            .send()
            .expect("wrong token request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);

        let response = client
            .get(format!("{base}/health"))
            .header("Authorization", "Bearer s3cret")
            .send()
            .expect("bearer request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(
            response.text().expect("health body should be readable"),
            "ok"
        );

        let response = client
            .get(format!("{base}/health"))
            .header("Authorization", "Basic b3BlcmF0b3I6czNjcmV0")
            .send()
            .expect("basic auth request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::OK);

        let payload = create_part_payload("PART-SECURE", "CMP-SECURE", "MPN-SECURE");
        let response = client
            .post(format!("{base}/api/v1/parts"))
            .header("Authorization", "Bearer s3cret")
            .header("Origin", "http://evil.example")
            .json(&payload)
            .send()
            .expect("cross-origin request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
        let body = response.text().expect("rejection body should be readable");
        assert!(body.contains("Cross-site request rejected"), "{body}");

        let response = client
            .post(format!("{base}/api/v1/parts"))
            .header("Authorization", "Bearer s3cret")
            .header("Sec-Fetch-Site", "cross-site")
            .json(&payload)
            .send()
            .expect("cross-site request should complete");
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);

        let response = client
            .post(format!("{base}/api/v1/parts"))
            .header("Authorization", "Bearer s3cret")
            .header("Origin", &base)
            .header("Sec-Fetch-Site", "same-origin")
            .json(&payload)
            .send()
            .expect("same-origin request should complete");
        let body = success_body(response, "PART-SECURE");
        assert!(body.contains("PART-SECURE"), "{body}");

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn web_ui_renders_action_buttons_external_assets_and_security_headers() {
        let data_dir = temporary_directory();
        let base = spawn_web_server(&data_dir);
        let client = client();

        let response = client
            .get(format!("{base}/"))
            .send()
            .expect("home page should load");
        let csp = response
            .headers()
            .get("content-security-policy")
            .and_then(|value| value.to_str().ok())
            .expect("CSP should be present")
            .to_owned();
        assert!(csp.contains("default-src 'self'"), "{csp}");
        assert!(csp.contains("script-src 'self'"), "{csp}");
        assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
        assert_eq!(
            response
                .headers()
                .get("x-content-type-options")
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            response
                .headers()
                .get("referrer-policy")
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        let home = response.text().expect("home body should be readable");
        assert!(home.contains("data-command-bar"), "{home}");
        assert!(home.contains("data-open-dialog=\"global-export-dialog\""));
        assert!(home.contains("id=\"help-dialog\""));
        assert!(home.contains("/assets/app.css"));
        assert!(home.contains("/assets/app.js"));
        assert!(!home.contains("<script>"));
        assert!(!home.contains("style="));

        let css = client
            .get(format!("{base}/assets/app.css"))
            .send()
            .expect("css should load");
        assert_eq!(css.status(), reqwest::StatusCode::OK);
        let css = css.text().expect("css should be readable");
        assert!(css.contains(".command-bar"), "{css}");
        assert!(css.contains("dialog.modal"), "{css}");
        assert!(css.contains(".row-menu-panel"), "{css}");
        assert!(css.contains(".menu-item"), "{css}");

        let js = client
            .get(format!("{base}/assets/app.js"))
            .send()
            .expect("js should load");
        assert_eq!(js.status(), reqwest::StatusCode::OK);
        let js = js.text().expect("js should be readable");
        assert!(js.contains("partnest-last-screen"), "{js}");
        assert!(js.contains("data-command-bar"), "{js}");
        assert!(js.contains("has-row-menu-js"), "{js}");
        assert!(js.contains("positionRowMenu"), "{js}");

        for (route, markers) in [
            (
                "/parts",
                vec![
                    "action=\"/parts/add\"",
                    "action=\"/parts/import\"",
                    "action=\"/parts/import-upload\"",
                    "action=\"/export\"",
                    "class=\"panel\"",
                ],
            ),
            (
                "/stock",
                vec![
                    "action=\"/stock/in\"",
                    "action=\"/stock/out\"",
                    "action=\"/stock/move\"",
                    "action=\"/stock/balance-delete\"",
                    "action=\"/stock/lot-delete\"",
                    "action=\"/stock/import\"",
                    "action=\"/stock/import-upload\"",
                    "action=\"/stock/history\"",
                    "action=\"/stock/reconcile\"",
                    "action=\"/export\"",
                    "href=\"/reports/stock\"",
                ],
            ),
            (
                "/boards",
                vec![
                    "action=\"/boards/add\"",
                    "action=\"/bom/import\"",
                    "action=\"/bom/import-xml\"",
                    "action=\"/bom/import-upload\"",
                    "action=\"/bom/import-xml-upload\"",
                    "action=\"/bom/check\"",
                    "action=\"/reports/bom\"",
                    "action=\"/bom/purchase-list\"",
                    "action=\"/builds\"",
                ],
            ),
            (
                "/builds",
                vec![
                    "action=\"/build/plan\"",
                    "action=\"/build/prepare\"",
                    "action=\"/build/reserve\"",
                    "action=\"/build/consume\"",
                    "action=\"/build/loss\"",
                    "action=\"/build/cancel\"",
                    "action=\"/bom/purchase-list\"",
                    "action=\"/purchase/manual\"",
                    "href=\"/reports/build\"",
                ],
            ),
            (
                "/movements",
                vec!["action=\"/bom/purchase-list\"", "action=\"/movements\""],
            ),
        ] {
            let response = client
                .get(format!("{base}{route}"))
                .send()
                .expect("page should load");
            let status = response.status();
            let body = response.text().expect("page body should be readable");
            assert!(status.is_success(), "{route} returned {status}: {body}");
            assert!(body.contains("data-command-bar"), "{route}: {body}");
            for marker in markers {
                assert!(
                    body.contains(marker),
                    "{route} should include {marker}: {body}"
                );
            }
        }

        let response = post_json(
            &client,
            &format!("{base}/api/v1/parts"),
            &create_part_payload("PART-ACTIONS", "CMP-ACTIONS", "MPN-ACTIONS"),
        );
        success_body(response, "PART-ACTIONS");
        let part_page = client
            .get(format!("{base}/parts/view?part=PART-ACTIONS"))
            .send()
            .expect("part view should load")
            .text()
            .expect("part view should be readable");
        for marker in [
            "action=\"/parts/update\"",
            "action=\"/parts/lookup\"",
            "action=\"/parts/delete\"",
            "action=\"/aliases/add\"",
            "action=\"/parameters/add\"",
            "action=\"/tags/add\"",
            "action=\"/references/add\"",
        ] {
            assert!(
                part_page.contains(marker),
                "part view should include {marker}: {part_page}"
            );
        }

        let response = post_form(
            &client,
            &format!("{base}/stock/in"),
            &[
                ("part", "PART-ACTIONS"),
                ("quantity", "1"),
                ("location", "Drawer A"),
            ],
        );
        let maintenance = success_body(response, "Added");
        assert!(maintenance.contains("data-back-link"), "{maintenance}");

        let response = post_form(
            &client,
            &format!("{base}/aliases/add"),
            &[
                ("part", "PART-ACTIONS"),
                ("value", "MPN-ALIAS"),
                ("kind", "datasheet"),
            ],
        );
        success_body(response, "Added alias");
        let part_page = client
            .get(format!("{base}/parts/view?part=PART-ACTIONS"))
            .send()
            .expect("part view should load")
            .text()
            .expect("part view should be readable");
        assert!(part_page.contains("class=\"row-menu\""), "{part_page}");
        assert!(
            part_page.contains("data-open-dialog=\"alias-edit-"),
            "{part_page}"
        );
        assert!(
            part_page.contains("action=\"/parts/alias/update\""),
            "{part_page}"
        );
        let catalog_page = client
            .get(format!("{base}/parts"))
            .send()
            .expect("parts page should load")
            .text()
            .expect("parts page should be readable");
        assert!(
            catalog_page.contains("class=\"row-menu\""),
            "{catalog_page}"
        );
        assert!(
            catalog_page.contains("/parts/view?part=PART-ACTIONS#component-edit"),
            "{catalog_page}"
        );

        let movements_page = client
            .get(format!("{base}/movements?search=PART-ACTIONS"))
            .send()
            .expect("movements page should load")
            .text()
            .expect("movements page should be readable");
        assert!(
            movements_page.contains("class=\"row-menu\""),
            "{movements_page}"
        );
        assert!(
            movements_page.contains("action=\"/stock/movement-delete\""),
            "{movements_page}"
        );

        let history_page = client
            .get(format!("{base}/stock/history?part=PART-ACTIONS"))
            .send()
            .expect("stock history should load")
            .text()
            .expect("stock history should be readable");
        assert!(history_page.contains("Stock history"), "{history_page}");
        assert!(
            history_page.contains("<td>movement</td><td>receipt</td>"),
            "{history_page}"
        );

        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }
}
