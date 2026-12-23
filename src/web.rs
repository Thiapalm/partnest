use std::{fmt::Write as _, net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    Form, Router,
    extract::{Multipart, Query, State},
    http::{StatusCode, header},
    response::Redirect,
    response::{Html, IntoResponse, Json, Response},
    routing::{get, post},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::Builder;

use crate::{
    AppError, Language, Result, apply_migrations, bom, build, catalog, database_path, inventory,
    open_database,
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
}

#[derive(Debug, Deserialize)]
struct StockInForm {
    part: String,
    quantity: f64,
    location: String,
    lot: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StockOutForm {
    part: String,
    quantity: f64,
    location: String,
}

#[derive(Debug, Deserialize)]
struct StockMoveForm {
    part: String,
    quantity: f64,
    from: String,
    to: String,
}

#[derive(Debug, Deserialize)]
struct StockQuery {
    search: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PartViewQuery {
    part: String,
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
    let address = format!("{bind}:{port}");
    let socket_address: SocketAddr = address
        .parse()
        .map_err(|error| AppError::Operation(format!("invalid bind address: {error}")))?;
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
        let state = Arc::new(AppState { data_dir, language });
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

fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(asset_css))
        .route("/assets/app.js", get(asset_js))
        .route("/health", get(health))
        .route("/api/v1/health", get(api_health))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/api/v1/parts", get(api_parts))
        .route("/api/v1/stock", get(api_stock))
        .route("/api/v1/stock/in", post(api_stock_in))
        .route("/api/v1/stock/out", post(api_stock_out))
        .route("/api/v1/stock/move", post(api_stock_move))
        .route("/api/v1/reports/stock", get(api_stock_report))
        .route("/api/v1/boms/check", get(api_bom_check))
        .route("/api/v1/boms/report", get(api_bom_report))
        .route("/api/v1/boms/purchase-lists", post(api_purchase_list))
        .route("/api/v1/builds/reserve", post(api_build_reserve))
        .route("/api/v1/builds/consume", post(api_build_consume))
        .route("/api/v1/builds/loss", post(api_build_loss))
        .route("/api/v1/builds/cancel", post(api_build_cancel))
        .route("/parts", get(parts))
        .route("/parts/view", get(part_view))
        .route("/parts/add", post(add_part))
        .route("/parts/update", post(update_part))
        .route("/parts/alias/update", post(update_alias))
        .route("/parts/parameter/update", post(update_parameter))
        .route("/parts/tag/update", post(update_tag))
        .route("/parts/reference/update", post(update_reference))
        .route("/export", post(export_data))
        .route("/backup", post(backup_data))
        .route("/restore", post(restore_data))
        .route("/references/add", post(add_reference))
        .route("/aliases/add", post(add_alias))
        .route("/parameters/add", post(add_parameter))
        .route("/tags/add", post(add_tag))
        .route("/stock", get(stock))
        .route("/movements", get(movements))
        .route("/stock/in", post(stock_in))
        .route("/stock/out", post(stock_out))
        .route("/stock/move", post(stock_move))
        .route("/stock/reconcile", get(reconcile_stock))
        .route("/reports/stock", get(stock_report))
        .route("/reports/build", get(build_report))
        .route("/builds", get(builds))
        .route("/boards", get(boards))
        .route("/boards/add", post(add_board))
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
        .route("/bom/receive", post(receive_purchase))
        .route("/build/plan", get(build_plan))
        .route("/build/prepare", post(build_prepare))
        .route("/build/reserve", post(build_reserve))
        .route("/build/consume", post(build_consume))
        .route("/build/loss", post(build_loss))
        .route("/build/cancel", post(build_cancel))
        .route("/purchase/manual", post(manual_purchase))
        .with_state(state)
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

#[allow(clippy::too_many_lines)]
async fn openapi() -> Json<Value> {
    Json(json!({
        "openapi": "3.0.3",
        "info": {
            "title": "PartNest API",
            "version": "1.0.0",
            "description": "Local offline-first API for electronic component inventory"
        },
        "paths": {
            "/api/v1/health": {
                "get": {
                    "responses": { "200": { "description": "Service health" } }
                }
            },
            "/api/v1/parts": {
                "get": {
                    "parameters": [{
                        "name": "search",
                        "in": "query",
                        "required": false,
                        "schema": { "type": "string" }
                    }],
                    "responses": { "200": { "description": "Catalog components" } }
                }
            },
            "/api/v1/stock": {
                "get": {
                    "parameters": [{
                        "name": "search",
                        "in": "query",
                        "required": false,
                        "schema": { "type": "string" }
                    }],
                    "responses": { "200": { "description": "Stock balances" } }
                }
            },
            "/api/v1/stock/in": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Stock received" } }
                }
            },
            "/api/v1/stock/out": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Stock issued" } }
                }
            },
            "/api/v1/stock/move": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Stock transferred" } }
                }
            },
            "/api/v1/reports/stock": {
                "get": {
                    "responses": { "200": { "description": "Stock valuation report" } }
                }
            },
            "/api/v1/boms/check": {
                "get": {
                    "responses": { "200": { "description": "BOM availability" } }
                }
            },
            "/api/v1/boms/report": {
                "get": {
                    "responses": { "200": { "description": "BOM cost report" } }
                }
            },
            "/api/v1/boms/purchase-lists": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Purchase list created" } }
                }
            },
            "/api/v1/builds/reserve": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Build stock reserved" } }
                }
            },
            "/api/v1/builds/consume": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Build stock consumed" } }
                }
            },
            "/api/v1/builds/loss": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Build loss registered" } }
                }
            },
            "/api/v1/builds/cancel": {
                "post": {
                    "requestBody": { "required": true },
                    "responses": { "200": { "description": "Build cancelled" } }
                }
            }
        }
    }))
}

async fn api_parts(
    State(state): State<Arc<AppState>>,
    Query(query): Query<StockQuery>,
) -> Result<Json<Vec<ApiPart>>> {
    let connection = connection(&state)?;
    let pattern = query.search.map(|value| format!("%{value}%"));
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description, p.category,
                    p.value, p.unit, p.footprint, p.currency
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE (?1 IS NULL OR p.part_number LIKE ?1
                    OR p.company_part_number LIKE ?1
                    OR p.manufacturer_part_number LIKE ?1
                    OR p.description LIKE ?1)
             ORDER BY p.part_number",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern], |row| {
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
                currency: row.get(9)?,
            })
        })
        .map_err(operation_error)?;
    rows.map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()
        .map(Json)
}

async fn api_stock(
    State(state): State<Arc<AppState>>,
    Query(query): Query<StockQuery>,
) -> Result<Json<Vec<ApiStockRow>>> {
    let connection = connection(&state)?;
    let pattern = query.search.map(|value| format!("%{value}%"));
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, l.name, b.quantity_on_hand,
                    b.quantity_reserved, b.quantity_available
             FROM stock_balances b
             JOIN parts p ON p.id = b.part_id
             JOIN locations l ON l.id = b.location_id
             WHERE (?1 IS NULL OR p.part_number LIKE ?1
                    OR p.company_part_number LIKE ?1
                    OR p.manufacturer_part_number LIKE ?1)
             ORDER BY p.part_number, l.name",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern], |row| {
            Ok(ApiStockRow {
                part_number: row.get(0)?,
                location: row.get(1)?,
                quantity_on_hand: row.get(2)?,
                quantity_reserved: row.get(3)?,
                quantity_available: row.get(4)?,
            })
        })
        .map_err(operation_error)?;
    rows.map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()
        .map(Json)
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

fn parts_table(connection: &rusqlite::Connection, pt: bool) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description,
                    p.value, p.unit, p.footprint, p.currency
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             ORDER BY p.part_number",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
            ))
        })
        .map_err(operation_error)?;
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
        if pt { "Moeda" } else { "Currency" },
        if pt { "Ações" } else { "Actions" },
    ] {
        let _ = write!(html, "<th>{header}</th>");
    }
    html.push_str("</tr></thead><tbody>");
    let mut count = 0;
    for row in rows {
        let (part, company, manufacturer, mpn, description, value, unit, footprint, currency) =
            row.map_err(operation_error)?;
        count += 1;
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} {}</td><td>{}</td><td>{}</td>\
             <td><a class=\"button secondary\" href=\"/parts/view?part={}\">{}</a>\
             <a class=\"button secondary\" href=\"/parts/view?part={}#component-edit\">{}</a></td></tr>",
            escape_html(&part),
            escape_html(&company),
            escape_html(&manufacturer),
            escape_html(&mpn),
            escape_html(&description),
            escape_html(value.as_deref().unwrap_or("")),
            escape_html(unit.as_deref().unwrap_or("")),
            escape_html(footprint.as_deref().unwrap_or("")),
            escape_html(&currency),
            escape_html(&part),
            if pt { "Abrir" } else { "Open" },
            escape_html(&part),
            if pt { "Editar" } else { "Edit" }
        );
    }
    if count == 0 {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhum componente cadastrado."
            } else {
                "No components found."
            }
        ));
    }
    html.push_str("</tbody></table></div>");
    Ok(html)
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
    let overview = format!(
        "<div class=\"table-wrap\"><table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td><a class=\"button secondary\" href=\"/parts\">{}</a></td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td><a class=\"button secondary\" href=\"/stock\">{}</a></td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td><a class=\"button secondary\" href=\"/boards\">{}</a></td></tr>\
         <tr><td>{}</td><td><span class=\"badge\">{}</span></td><td>{}</td><td><a class=\"button secondary\" href=\"/reports/build\">{}</a></td></tr>\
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
        if pt { "Abrir" } else { "Open" },
        if pt { "Estoque" } else { "Stock" },
        if pt {
            "Itens disponíveis"
        } else {
            "Available items"
        },
        metrics.1,
        if pt { "Abrir" } else { "Open" },
        if pt { "Compras" } else { "Purchasing" },
        if pt { "Listas abertas" } else { "Open lists" },
        metrics.2,
        if pt { "Abrir" } else { "Open" },
        if pt { "Montagens" } else { "Builds" },
        if pt { "Ordens ativas" } else { "Active orders" },
        metrics.3,
        if pt { "Abrir" } else { "Open" },
    );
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
               <input type=\"hidden\" name=\"format\" value=\"json\">
               <label>{}<input name=\"output\" required></label>
               <button type=\"submit\">{}</button>
             </form></section>
             <section class=\"card\"><h2>{}</h2><form method=\"post\" action=\"/backup\">
               <label>{}<input name=\"output\" required></label>
               <button class=\"confirm-button\" type=\"submit\">{}</button>
             </form></section>
             <section class=\"card\"><h2>{}</h2><form method=\"post\" action=\"/restore\">
               <label>{}<input name=\"input\" required></label>
               <button type=\"submit\">{}</button>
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
            if pt {
                "Caminho do arquivo JSON"
            } else {
                "JSON output path"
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
async fn parts(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let table = parts_table(&connection, pt)?;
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
    Ok(Html(page(
        &state,
        if pt { "Componentes" } else { "Parts" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p></div>
             {}
             {}
             <p class=\"muted\">{}</p>",
            if pt {
                "Catálogo de componentes"
            } else {
                "Component catalog"
            },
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
                    p.value, p.unit, p.footprint, p.currency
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
                    row.get::<_, String>(9)?,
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
        if pt { "Moeda" } else { "Currency" },
        escape_html(&currency),
        if pt {
            "Salvar componente"
        } else {
            "Save component"
        },
    );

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
        let _ = write!(
            aliases,
            "<tr><td><form class=\"inline-form\" method=\"post\" action=\"/parts/alias/update\">
             <input type=\"hidden\" name=\"id\" value=\"{id}\"><input type=\"hidden\" name=\"part\" value=\"{}\">
             <input name=\"value\" value=\"{}\" required></td><td><input name=\"kind\" value=\"{}\" required>
             <button type=\"submit\">{}</button></form></td></tr>",
            escape_html(&part_number),
            escape_html(&value),
            escape_html(&kind),
            if pt { "Salvar" } else { "Save" }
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
        let _ = write!(
            parameters,
            "<tr><td><form class=\"inline-form\" method=\"post\" action=\"/parts/parameter/update\">
             <input type=\"hidden\" name=\"id\" value=\"{id}\"><input type=\"hidden\" name=\"part\" value=\"{}\">
             <input name=\"name\" value=\"{}\" required></td><td><input name=\"value\" value=\"{}\" required></td>
             <td><input name=\"unit\" value=\"{}\"></td><td><input name=\"tolerance\" value=\"{}\">
             <button type=\"submit\">{}</button></form></td></tr>",
            escape_html(&part_number),
            escape_html(&name),
            escape_html(&value),
            escape_html(unit.as_deref().unwrap_or("")),
            escape_html(tolerance.as_deref().unwrap_or("")),
            if pt { "Salvar" } else { "Save" }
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
    for row in statement
        .query_map([&part_number], |row| row.get::<_, String>(0))
        .map_err(operation_error)?
    {
        let tag = row.map_err(operation_error)?;
        let _ = write!(
            tags,
            "<tr><td><form class=\"inline-form\" method=\"post\" action=\"/parts/tag/update\">
             <input type=\"hidden\" name=\"part\" value=\"{}\"><input type=\"hidden\" name=\"old_tag\" value=\"{}\">
             <input name=\"tag\" value=\"{}\" required><button type=\"submit\">{}</button>
             </form></td></tr>",
            escape_html(&part_number),
            escape_html(&tag),
            escape_html(&tag),
            if pt { "Salvar" } else { "Save" }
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
        let _ = write!(
            references,
            "<tr><td colspan=\"2\"><form class=\"inline-form\" method=\"post\" action=\"/parts/reference/update\">
             <input type=\"hidden\" name=\"id\" value=\"{id}\"><input type=\"hidden\" name=\"part\" value=\"{}\">
             <input name=\"reference_type\" value=\"{}\" required><input name=\"title\" value=\"{}\" required>
             <input name=\"url\" value=\"{}\" placeholder=\"URL\"><input name=\"local_path\" value=\"{}\" placeholder=\"Path\">
             <input name=\"description\" value=\"{}\"><button type=\"submit\">{}</button>
             </form></td></tr>",
            escape_html(&part_number),
            escape_html(&reference_type),
            escape_html(&title),
            escape_html(url.as_deref().unwrap_or("")),
            escape_html(local_path.as_deref().unwrap_or("")),
            escape_html(reference_description.as_deref().unwrap_or("")),
            if pt { "Salvar" } else { "Save" }
        );
    }

    let empty = if pt {
        "Nenhum registro."
    } else {
        "No records."
    };
    let _ = write!(
        body,
        "<section class=\"grid\">
         <section class=\"card\"><h3>Aliases</h3><table><thead><tr><th>Alias</th><th>{}</th></tr></thead><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>{}</h3><table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>Tags</h3><table><tbody>{}</tbody></table></section>
         <section class=\"card\"><h3>{}</h3><table><tbody>{}</tbody></table></section>
         </section>",
        if pt { "Tipo" } else { "Kind" },
        if aliases.is_empty() { empty } else { &aliases },
        if pt { "Parâmetros" } else { "Parameters" },
        if pt { "Nome" } else { "Name" },
        if pt { "Valor" } else { "Value" },
        if pt { "Unidade" } else { "Unit" },
        if pt { "Tolerância" } else { "Tolerance" },
        if parameters.is_empty() { empty } else { &parameters },
        if tags.is_empty() { empty } else { &tags },
        if pt { "Referências" } else { "References" },
        if references.is_empty() { empty } else { &references },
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

async fn add_part(State(state): State<Arc<AppState>>, Form(form): Form<PartForm>) -> ResultHtml {
    let connection = connection(&state)?;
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
    catalog::add_part_bundle(
        &connection,
        &catalog::PartBundleInput {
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
                symbol: None,
            },
            currency: form
                .currency
                .filter(|value| !value.trim().is_empty())
                .map(|value| value.to_uppercase()),
            alias,
            reference,
            parameter,
            tag: form.tag.filter(|value| !value.trim().is_empty()),
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Component saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
    )))
}

async fn update_part(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PartUpdateForm>,
) -> ResultHtml {
    let mut connection = connection(&state)?;
    let transaction = connection.transaction().map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO manufacturers (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
            [&form.manufacturer],
        )
        .map_err(operation_error)?;
    let manufacturer_id: i64 = transaction
        .query_row(
            "SELECT id FROM manufacturers WHERE name = ?1",
            [&form.manufacturer],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "UPDATE parts SET company_part_number = ?1, manufacturer_id = ?2,
                    manufacturer_part_number = ?3, description = ?4, category = ?5,
                    value = ?6, unit = ?7, footprint = ?8, currency = ?9,
                    updated_at = CURRENT_TIMESTAMP
             WHERE part_number = ?10",
            params![
                form.company_part_number,
                manufacturer_id,
                form.manufacturer_part_number,
                form.description,
                form.category,
                form.value,
                form.unit,
                form.footprint,
                form.currency.as_deref().unwrap_or("BRL").to_uppercase(),
                form.part
            ],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts/view?part={}\">{}</a></p>",
            if matches!(state.language, Language::PortugueseBrazil) {
                "Componente atualizado."
            } else {
                "Component updated."
            },
            escape_html(&form.part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar ao componente"
            } else {
                "Back to component"
            }
        ),
    )))
}

async fn update_alias(
    State(state): State<Arc<AppState>>,
    Form(form): Form<AliasUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    connection
        .execute(
            "UPDATE part_aliases SET value = ?1, kind = ?2 WHERE id = ?3
             AND part_id = (SELECT id FROM parts WHERE part_number = ?4)",
            params![form.value, form.kind, form.id, form.part],
        )
        .map_err(operation_error)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts/view?part={}\">{} </a></p>",
            if matches!(state.language, Language::PortugueseBrazil) {
                "Alias atualizado."
            } else {
                "Alias updated."
            },
            escape_html(&form.part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    )))
}

async fn update_parameter(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ParameterUpdateForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    connection
        .execute(
            "UPDATE part_parameters SET name = ?1, value = ?2, unit = ?3, tolerance = ?4
             WHERE id = ?5 AND part_id = (SELECT id FROM parts WHERE part_number = ?6)",
            params![
                form.name,
                form.value,
                form.unit,
                form.tolerance,
                form.id,
                form.part
            ],
        )
        .map_err(operation_error)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts/view?part={}\">{}</a></p>",
            if matches!(state.language, Language::PortugueseBrazil) {
                "Parâmetro atualizado."
            } else {
                "Parameter updated."
            },
            escape_html(&form.part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    )))
}

async fn update_tag(
    State(state): State<Arc<AppState>>,
    Form(form): Form<TagUpdateForm>,
) -> ResultHtml {
    let mut connection = connection(&state)?;
    let transaction = connection.transaction().map_err(operation_error)?;
    let part_id: i64 = transaction
        .query_row(
            "SELECT id FROM parts WHERE part_number = ?1",
            [&form.part],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM part_tags WHERE part_id = ?1 AND tag = ?2",
            params![part_id, form.old_tag],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO part_tags (part_id, tag) VALUES (?1, ?2)",
            params![part_id, form.tag],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts/view?part={}\">{}</a></p>",
            if matches!(state.language, Language::PortugueseBrazil) {
                "Tag atualizada."
            } else {
                "Tag updated."
            },
            escape_html(&form.part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    )))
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
    let connection = connection(&state)?;
    connection
        .execute(
            "UPDATE catalog_references
             SET reference_type = ?1, title = ?2, url = ?3, local_path = ?4, description = ?5
             WHERE id = ?6 AND EXISTS (
               SELECT 1 FROM part_references pr
               JOIN parts p ON p.id = pr.part_id
               WHERE pr.reference_id = ?6 AND p.part_number = ?7
             )",
            params![
                form.reference_type,
                form.title,
                url,
                local_path,
                form.description,
                form.id,
                form.part
            ],
        )
        .map_err(operation_error)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/parts/view?part={}\">{}</a></p>",
            if matches!(state.language, Language::PortugueseBrazil) {
                "Referência atualizada."
            } else {
                "Reference updated."
            },
            escape_html(&form.part),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar"
            } else {
                "Back"
            }
        ),
    )))
}

async fn export_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ExportForm>,
) -> ResultHtml {
    if form.format != "json" {
        return Err(AppError::InvalidArguments(
            "only JSON export is currently supported".to_owned(),
        ));
    }
    let output = std::path::PathBuf::from(form.output);
    let result = crate::transfer::export_json(&state.data_dir, &output)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/\">Back to dashboard</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn backup_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BackupForm>,
) -> ResultHtml {
    let result = crate::transfer::backup(&state.data_dir, &PathBuf::from(form.output))?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/\">Back to dashboard</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn restore_data(
    State(state): State<Arc<AppState>>,
    Form(form): Form<RestoreForm>,
) -> ResultHtml {
    let result = crate::transfer::restore(&state.data_dir, &PathBuf::from(form.input))?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/\">Back to dashboard</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn add_reference(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ReferenceForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    catalog::add_reference(
        &connection,
        &catalog::ReferenceInput {
            part_identifier: form.part,
            reference_type: form.reference_type,
            title: form.title,
            url: form.url.filter(|value| !value.is_empty()),
            local_path: form.local_path.filter(|value| !value.is_empty()),
            description: form.description.filter(|value| !value.is_empty()),
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Reference saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
    )))
}

async fn add_alias(State(state): State<Arc<AppState>>, Form(form): Form<AliasForm>) -> ResultHtml {
    let connection = connection(&state)?;
    catalog::add_alias(
        &connection,
        &catalog::AliasInput {
            part_identifier: form.part,
            value: form.value,
            kind: form.kind.unwrap_or_else(|| "other".to_owned()),
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Alias saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
    )))
}

async fn add_parameter(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ParameterForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    catalog::add_parameter(
        &connection,
        &catalog::ParameterInput {
            part_identifier: form.part,
            name: form.name,
            value: form.value,
            unit: form.unit.filter(|value| !value.is_empty()),
            tolerance: form.tolerance,
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Parameter saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
    )))
}

async fn add_tag(State(state): State<Arc<AppState>>, Form(form): Form<TagForm>) -> ResultHtml {
    let connection = connection(&state)?;
    catalog::add_tag(&connection, &form.part, &form.tag)?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Tag saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
    )))
}

async fn stock(State(state): State<Arc<AppState>>, Query(query): Query<StockQuery>) -> ResultHtml {
    let connection = connection(&state)?;
    let rows = inventory::stock(&connection, query.search.as_deref())?;
    let table = text_table(
        &rows,
        &["Component", "Location", "On hand", "Reserved", "Available"],
        if matches!(state.language, Language::PortugueseBrazil) {
            "Nenhum saldo encontrado para este filtro."
        } else {
            "No stock found for this filter."
        },
    );
    let parts = part_options(&connection)?;
    let locations = location_options(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt { "Estoque" } else { "Stock" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><form class=\"inline\" method=\"get\" action=\"/stock\">
               <input name=\"search\" placeholder=\"{}\" value=\"{}\"><button type=\"submit\">{}</button>
             </form></div>
             <div class=\"toolbar\"><div>{}</div>
               <form class=\"inline\" method=\"get\" action=\"/stock/reconcile\"><button type=\"submit\">{}</button></form>
             </div>
             <div class=\"grid\">
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/stock/in\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}<label>{}<input name=\"lot\"></label>
               <button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/stock/out\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}<button type=\"submit\">{}</button>
             </form></details>
             <details class=\"panel\"><summary>{}</summary><form method=\"post\" action=\"/stock/move\">
               {}<label>{}<input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" required></label>
               {}{}<button type=\"submit\">{}</button>
             </form></details></div>",
            if pt { "Movimentação e saldos" } else { "Stock movement and balances" },
            if pt { "Pesquisar componente..." } else { "Search component..." },
            escape_html(query.search.as_deref().unwrap_or("")),
            if pt { "Pesquisar" } else { "Search" },
            table,
            if pt { "Conferir saldos" } else { "Reconcile balances" },
            if pt { "Entrada de estoque" } else { "Stock receipt" },
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field("location", if pt { "Local" } else { "Location" }, &locations, true),
            if pt { "Lote (opcional)" } else { "Lot (optional)" },
            if pt { "Receber" } else { "Receive" },
            if pt { "Saída de estoque" } else { "Stock issue" },
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field("location", if pt { "Local" } else { "Location" }, &locations, true),
            if pt { "Retirar" } else { "Issue" },
            if pt { "Transferência de estoque" } else { "Stock transfer" },
            select_field("part", if pt { "Componente" } else { "Component" }, &parts, true),
            if pt { "Quantidade" } else { "Quantity" },
            select_field(
                "from",
                if pt { "Origem" } else { "From" },
                &locations,
                true,
            ),
            select_field(
                "to",
                if pt { "Destino" } else { "To" },
                &locations,
                true,
            ),
            if pt { "Transferir" } else { "Transfer" },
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

fn movements_table(connection: &rusqlite::Connection, pt: bool) -> Result<String> {
    let raw = inventory::movement_feed(connection)?;
    if raw.starts_with("No movements") {
        return Ok(format!(
            "<div class=\"empty\">{}</div>",
            if pt {
                "Nenhuma movimentação encontrada."
            } else {
                "No movements found."
            }
        ));
    }
    let mut html = String::from(
        "<div class=\"table-wrap\"><table><thead><tr>\
         <th>Tipo</th><th>Componente</th><th>Quantidade</th><th>Origem</th>\
         <th>Destino</th><th>Status</th><th>Data</th><th>Ações</th>\
         </tr></thead><tbody>",
    );
    if !pt {
        html = html
            .replace("<th>Tipo</th>", "<th>Type</th>")
            .replace("<th>Componente</th>", "<th>Component</th>")
            .replace("<th>Quantidade</th>", "<th>Quantity</th>")
            .replace("<th>Origem</th>", "<th>Source</th>")
            .replace("<th>Destino</th>", "<th>Destination</th>")
            .replace("<th>Data</th>", "<th>Date</th>")
            .replace("<th>Ações</th>", "<th>Actions</th>");
    }
    for line in raw.lines() {
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 9 {
            continue;
        }
        let event_id = fields[0];
        let event_type = fields[1];
        let purchase_id = fields[8];
        let mut actions = String::new();
        if event_type == "purchase" && purchase_id != "-" {
            let _ = write!(
                actions,
                "<a class=\"button secondary\" href=\"/bom/purchase-list?list_id={}\">{}</a>\
                 <form class=\"inline-form\" method=\"post\" action=\"/bom/purchase-status\">\
                 <input type=\"hidden\" name=\"list_id\" value=\"{}\">\
                 <select name=\"status\" aria-label=\"status\">\
                 <option value=\"waiting\" {}>{}</option>\
                 <option value=\"executed\" {}>{}</option></select>\
                 <button type=\"submit\">Status</button></form>",
                escape_html(purchase_id),
                if pt { "Visualizar" } else { "View" },
                escape_html(purchase_id),
                if fields[6] == "waiting" {
                    "selected"
                } else {
                    ""
                },
                if pt { "Pendente" } else { "Waiting" },
                if fields[6] == "executed" {
                    "selected"
                } else {
                    ""
                },
                if pt { "Executada" } else { "Executed" }
            );
            if fields[6] == "waiting" {
                let _ = write!(
                    actions,
                    "<form class=\"inline-form\" method=\"post\" action=\"/bom/purchase-delete\">\
                     <input type=\"hidden\" name=\"list_id\" value=\"{}\">\
                     <button class=\"danger\" type=\"submit\">{}</button></form>",
                    escape_html(purchase_id),
                    if pt { "Excluir" } else { "Delete" }
                );
            }
        } else {
            actions.push_str("<span class=\"muted\">—</span>");
        }
        let _ = write!(
            html,
            "<tr data-event-id=\"{}\"><td><span class=\"badge\">{}</span></td>\
             <td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape_html(event_id),
            escape_html(movement_type_label(event_type, pt)),
            escape_html(fields[2]),
            escape_html(fields[3]),
            escape_html(fields[4]),
            escape_html(fields[5]),
            escape_html(fields[6]),
            escape_html(fields[7]),
            actions
        );
    }
    html.push_str("</tbody></table></div>");
    Ok(html)
}

async fn movements(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let table = movements_table(&connection, pt)?;
    Ok(Html(page(
        &state,
        if pt { "Movimentação" } else { "Movements" },
        &format!(
            "<div class=\"toolbar\"><p>{}</p><a class=\"button\" href=\"/stock\">{}</a></div>{}
             <p class=\"muted\">{}</p>",
            if pt {
                "Compras, chegadas e movimentações de estoque em uma única tabela."
            } else {
                "Purchases, receipts, and stock movements in one table."
            },
            if pt {
                "Adicionar movimento"
            } else {
                "Add movement"
            },
            table,
            if pt {
                "Ordens executadas e movimentos de estoque são preservados para auditoria."
            } else {
                "Executed orders and stock movements are preserved for audit."
            }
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
    let table = report_table(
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
    inventory::stock_in(
        &connection,
        &inventory::StockInInput {
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            lot: form.lot,
            unit_cost: None,
            source: "web".to_owned(),
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Stock received.</p><p><a href=\"/stock\">Back to stock</a></p>",
    )))
}

async fn stock_out(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockOutForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    inventory::stock_out(
        &connection,
        &inventory::StockOutInput {
            part_identifier: form.part,
            quantity: form.quantity,
            location: form.location,
            reason: "web".to_owned(),
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Stock issued.</p><p><a href=\"/stock\">Back to stock</a></p>",
    )))
}

async fn stock_move(
    State(state): State<Arc<AppState>>,
    Form(form): Form<StockMoveForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    inventory::stock_move(
        &connection,
        &inventory::StockMoveInput {
            part_identifier: form.part,
            quantity: form.quantity,
            from: form.from,
            to: form.to,
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Stock moved.</p><p><a href=\"/stock\">Back to stock</a></p>",
    )))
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

async fn boards(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let rows = bom::list_boards(&connection)?;
    let table = text_table(
        &rows,
        &["Board", "Revision"],
        if matches!(state.language, Language::PortugueseBrazil) {
            "Nenhuma placa cadastrada."
        } else {
            "No boards found."
        },
    );
    let boards = board_options(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let board_select = select_field("board", if pt { "Placa" } else { "Board" }, &boards, true);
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
             </form></details></div>",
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
    bom::create_board(
        &connection,
        &bom::BoardInput {
            name: form.name,
            description: form.description,
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Board saved.</p><p><a href=\"/boards\">Back to boards</a></p>",
    )))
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
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">Back to boards</a></p>",
            escape_html(&result)
        ),
    )))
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
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">{}</a></p>",
            escape_html(&result),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar para placas"
            } else {
                "Back to boards"
            }
        ),
    )))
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
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">{}</a></p>",
            escape_html(&message),
            if pt {
                "Voltar para placas"
            } else {
                "Back to boards"
            }
        ),
    )))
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
) -> ResultResponse {
    let connection = connection(&state)?;
    let result = bom::create_purchase_list_for_quantity(
        &connection,
        &form.board,
        &form.revision,
        form.quantity.unwrap_or(1.0),
    )?;
    let _ = (state, result);
    Ok(Redirect::to("/builds").into_response())
}

#[allow(clippy::too_many_lines)]
async fn show_purchase_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PurchaseListQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    let locations = location_options(&connection)?;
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
                    pl.missing_quantity, pl.received_quantity
             FROM purchase_lines pl
             LEFT JOIN parts p ON p.id = pl.part_id
             WHERE pl.purchase_list_id = ?1
             ORDER BY pl.id",
        )
        .map_err(operation_error)?;
    let mut rows_html = String::new();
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
            ))
        })
        .map_err(operation_error)?
    {
        let (line_id, component, company_part, substitute, required, available, missing, received) =
            row.map_err(operation_error)?;
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.0}</td><td>{:.0}</td><td>{:.0}</td><td>{:.0}</td>
             <td><form class=\"inline-form\" method=\"post\" action=\"/bom/purchase-line/update\">
               <input type=\"hidden\" name=\"list_id\" value=\"{}\">
               <input type=\"hidden\" name=\"line_id\" value=\"{}\">
               <input name=\"required_quantity\" type=\"number\" step=\"any\" min=\"{}\" value=\"{}\" required {}>
               <button type=\"submit\" {}>{}</button>
             </form>
             <form class=\"inline-form purchase-actions\" method=\"post\" action=\"/bom/receive\">
               <input type=\"hidden\" name=\"list_id\" value=\"{}\">
               <input type=\"hidden\" name=\"part\" value=\"{}\">
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" max=\"{}\" value=\"{}\" required>
               <select name=\"location\" required><option value=\"\">—</option>{}</select>
               <input name=\"lot\" placeholder=\"{}\">
               <input name=\"unit_cost\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\">
               <button type=\"submit\" {}>{}</button>
             </form></td></tr>",
            escape_html(&component),
            escape_html(&company_part),
            escape_html(&substitute),
            required,
            available,
            missing,
            received,
            query.list_id,
            line_id,
            received,
            required,
            if status == "waiting" { "" } else { "disabled" },
            if status == "waiting" { "" } else { "disabled" },
            if pt { "Salvar" } else { "Save" },
            query.list_id,
            escape_html(&component),
            missing,
            missing,
            locations,
            if pt { "Lote" } else { "Lot" },
            if pt { "Custo unitário" } else { "Unit cost" },
            if missing <= f64::EPSILON { "disabled" } else { "" },
            if pt { "Receber" } else { "Receive" }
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
             <th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th>
             </tr></thead><tbody>{}</tbody></table></div>",
            if pt { "Componente" } else { "Component" },
            if pt { "Código interno" } else { "Company part" },
            if pt { "Substituto" } else { "Substitute" },
            if pt { "Necessário" } else { "Required" },
            if pt { "Disponível" } else { "Available" },
            if pt { "Faltante" } else { "Missing" },
            if pt { "Recebido" } else { "Received" },
            if pt {
                "Editar / receber"
            } else {
                "Edit / receive"
            },
            rows_html
        )
    };
    Ok(Html(page(
        &state,
        if pt {
            "Lista de compras"
        } else {
            "Purchase list"
        },
        &format!(
            "<div class=\"toolbar\"><p><a href=\"/movements\">{}</a></p><span class=\"badge\">{}</span></div>{}",
            if pt {
                "Voltar para movimentação"
            } else {
                "Back to movements"
            },
            escape_html(&status),
            table
        ),
    )))
}

async fn update_purchase_line(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseLineUpdateForm>,
) -> ResultResponse {
    let connection = connection(&state)?;
    bom::update_purchase_line(
        &connection,
        form.list_id,
        form.line_id,
        form.required_quantity,
    )?;
    Ok(Redirect::to(&format!("/bom/purchase-list?list_id={}", form.list_id)).into_response())
}

async fn update_purchase_status(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseStatusForm>,
) -> ResultResponse {
    let connection = connection(&state)?;
    bom::update_purchase_status(&connection, form.list_id, &form.status)?;
    Ok(Redirect::to("/movements").into_response())
}

async fn delete_purchase_list(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseDeleteForm>,
) -> ResultResponse {
    let connection = connection(&state)?;
    bom::delete_purchase_list(&connection, form.list_id)?;
    Ok(Redirect::to("/movements").into_response())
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
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">{}</a></p>",
            escape_html(&result),
            if matches!(state.language, Language::PortugueseBrazil) {
                "Voltar para placas"
            } else {
                "Back to boards"
            }
        ),
    )))
}

async fn receive_purchase(
    State(state): State<Arc<AppState>>,
    Form(form): Form<PurchaseReceiveForm>,
) -> ResultResponse {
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
    let _ = (state, result);
    Ok(Redirect::to("/builds").into_response())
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
        let purchase_action = purchase_list_id.map_or_else(
            || "—".to_owned(),
            |list_id| {
                format!(
                    "<form class=\"inline-form\" method=\"get\" action=\"/bom/purchase-list\">
                       <select name=\"list_id\" aria-label=\"{}\">
                         <option value=\"{list_id}\">#{list_id}</option>
                       </select>
                       <button type=\"submit\">{}</button>
                     </form>",
                    if pt {
                        "Lista de compras"
                    } else {
                        "Purchase list"
                    },
                    if pt { "Abrir compra" } else { "Open purchase" }
                )
            },
        );
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td><span class=\"badge\">{}</span></td>
             <td>{:.0}</td>             <td>{:.0}</td><td>{}</td><td>{}</td></tr>",
            id,
            escape_html(&board),
            escape_html(&revision),
            escape_html(&status),
            planned,
            consumed,
            escape_html(&created_at),
            purchase_action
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
         <th>ID</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th>
         </tr></thead><tbody>{}</tbody></table></div>",
        if pt { "Placa" } else { "Board" },
        if pt { "Revisão" } else { "Revision" },
        "Status",
        if pt { "Planejado" } else { "Planned" },
        if pt { "Executado" } else { "Executed" },
        if pt { "Criado em" } else { "Created" },
        if pt { "Compra" } else { "Purchase" },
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
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td><span class=\"badge\">{}</span></td>\
             <td>{}</td><td><a class=\"button secondary\" href=\"/bom/purchase-list?list_id={}\">{}</a></td></tr>",
            id,
            escape_html(&board),
            escape_html(&revision),
            escape_html(&status),
            escape_html(&created_at),
            id,
            if pt { "Abrir lista" } else { "Open list" }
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
         <th>ID</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th>
         </tr></thead><tbody>{}</tbody></table></div>",
        if pt { "Placa" } else { "Board" },
        if pt { "Revisão" } else { "Revision" },
        "Status",
        if pt { "Criada em" } else { "Created" },
        if pt { "Ações" } else { "Actions" },
        rows_html
    ))
}

fn bom_contents_table(
    connection: &rusqlite::Connection,
    board: Option<&str>,
    revision: Option<&str>,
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
            "SELECT bl.reference, bl.identifier, COALESCE(p.part_number, ''),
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
    for row in statement
        .query_map(params![board, revision], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, bool>(7)?,
                row.get::<_, f64>(8)?,
            ))
        })
        .map_err(operation_error)?
    {
        let (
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
        let _ = write!(
            rows_html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.0}</td><td>{}</td><td>{:.0}</td></tr>",
            escape_html(&reference),
            escape_html(&identifier),
            escape_html(&part),
            escape_html(&company_part),
            escape_html(&substitute),
            escape_html(&description),
            quantity,
            if dnp { "DNP" } else { "—" },
            loss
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
         <th>Ref</th><th>Identifier</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>DNP</th><th>{}</th>
         </tr></thead><tbody>{}</tbody></table></div>",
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
             </form></details></div>",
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
) -> ResultResponse {
    inventory::validate_quantity(form.quantity)?;
    let connection = connection(&state)?;
    let available = build::available_quantity(&connection, &form.board, &form.revision)?;
    let message = if available + f64::EPSILON >= form.quantity {
        build::reserve(
            &connection,
            &build::BuildReserveInput {
                board: form.board,
                revision: form.revision,
                quantity: form.quantity,
            },
        )?
    } else {
        let order_id = build::create_planned_order_id(
            &connection,
            &form.board,
            &form.revision,
            form.quantity,
        )?;
        let purchase_message = bom::create_purchase_list_for_order(
            &connection,
            &form.board,
            &form.revision,
            form.quantity,
            Some(order_id),
        )?;
        format!("planned order {order_id}; {purchase_message}")
    };
    let _ = (state, message);
    Ok(Redirect::to("/builds").into_response())
}

async fn manual_purchase(
    State(state): State<Arc<AppState>>,
    Form(form): Form<ManualPurchaseForm>,
) -> ResultResponse {
    let connection = connection(&state)?;
    let message = bom::create_manual_purchase_list(
        &connection,
        &form.part,
        form.quantity,
        form.reason
            .as_deref()
            .filter(|value| !value.trim().is_empty()),
    )?;
    let _ = (state, message);
    Ok(Redirect::to("/builds").into_response())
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
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">Back to boards</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn build_consume(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildConsumeForm>,
) -> ResultResponse {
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
    let _ = (state, result);
    Ok(Redirect::to("/builds").into_response())
}

async fn build_loss(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildLossForm>,
) -> ResultResponse {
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
    let _ = (state, result);
    Ok(Redirect::to("/builds").into_response())
}

async fn build_cancel(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildCancelForm>,
) -> ResultResponse {
    let connection = connection(&state)?;
    let result = build::cancel(&connection, form.order_id)?;
    let _ = (state, result);
    Ok(Redirect::to("/builds").into_response())
}

type ResultHtml = Result<Html<String>>;
type ResultResponse = Result<Response>;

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
fn page(state: &AppState, title: &str, body: &str) -> String {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    format!(
         "<!doctype html><html lang=\"{}\"><head>
          <meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
          <title>{} · PartNest</title>
          <style>
          :root {{
            color-scheme: light;
            --bg: #f4f7fb; --surface: #ffffff; --surface-alt: #eef3f8;
            --text: #172033; --muted: #64748b; --border: #dbe3ee;
            --primary: #365cf5; --primary-strong: #2443c7; --accent: #16a394;
            --shadow: 0 18px 50px rgba(30, 45, 80, .10);
          }}
          :root[data-theme=\"dark\"] {{
            color-scheme: dark;
            --bg: #101522; --surface: #182131; --surface-alt: #202c40;
            --text: #edf3ff; --muted: #9eabc0; --border: #334159;
            --primary: #91a5ff; --primary-strong: #bdc8ff; --accent: #57d7c4;
            --shadow: 0 18px 50px rgba(0, 0, 0, .28);
          }}
          * {{ box-sizing: border-box; }}
          body {{ margin: 0; min-height: 100vh; background: var(--bg); color: var(--text);
                  font: 13px/1.45 Inter, ui-sans-serif, system-ui, -apple-system, sans-serif; }}
          .shell {{ max-width: 1440px; margin: 0 auto; padding: 22px; }}
          .topbar {{ display: flex; justify-content: space-between; gap: 20px; align-items: center;
                     margin-bottom: 22px; }}
          .brand {{ display: flex; align-items: center; gap: 12px; color: var(--text); text-decoration: none; }}
          .brand-mark {{ display: grid; place-items: center; width: 42px; height: 42px; border-radius: 13px;
                         color: white; background: linear-gradient(135deg, var(--primary), var(--accent));
                         font-weight: 800; box-shadow: var(--shadow); }}
          .brand strong {{ display: block; font-size: 1.15rem; letter-spacing: -.02em; }}
          .brand small {{ display: block; color: var(--muted); }}
          .theme-tabs {{ display: inline-flex; gap: 4px; padding: 4px; border: 1px solid var(--border);
                         border-radius: 12px; background: var(--surface); }}
          .theme-tab {{ border: 0; background: transparent; color: var(--muted); padding: 7px 11px;
                        border-radius: 8px; cursor: pointer; }}
          .theme-tab.active {{ color: var(--text); background: var(--surface-alt); font-weight: 700; }}
          .app-layout {{ display: grid; grid-template-columns: 220px minmax(0, 1fr); gap: 18px; }}
          .sidebar {{ align-self: start; position: sticky; top: 22px; padding: 12px; border: 1px solid var(--border);
                      border-radius: 16px; background: var(--surface); box-shadow: var(--shadow); }}
          .sidebar-section {{ margin: 12px 8px 6px; color: var(--muted); font-size: .7rem;
                              font-weight: 800; letter-spacing: .12em; text-transform: uppercase; }}
          .sidebar a {{ display: flex; gap: 10px; align-items: center; padding: 10px 11px; margin: 3px 0;
                        border-radius: 10px; color: var(--muted); text-decoration: none; font-weight: 650; }}
          .sidebar a:hover, .sidebar a.active {{ color: var(--primary-strong); background: var(--surface-alt); }}
          .sidebar .status {{ margin-top: 20px; padding: 11px; border: 1px solid var(--border);
                              border-radius: 11px; color: var(--muted); font-size: .78rem; }}
          main {{ min-width: 0; padding: 22px; border: 1px solid var(--border); border-radius: 16px;
                  background: var(--surface); box-shadow: var(--shadow); }}
          h1 {{ margin: 0 0 6px; font-size: clamp(1.35rem, 2.4vw, 1.85rem); letter-spacing: -.035em; }}
          h2 {{ margin: 22px 0 10px; font-size: 1rem; letter-spacing: -.015em; }}
          p {{ color: var(--muted); }}
          a {{ color: var(--primary-strong); }}
          .eyebrow {{ margin: 0 0 4px; color: var(--primary-strong); font-size: .78rem;
                      font-weight: 800; letter-spacing: .1em; text-transform: uppercase; }}
          .grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 12px; }}
          .card {{ padding: 14px; border: 1px solid var(--border); border-radius: 12px;
                   background: var(--surface); }}
          .card h2 {{ margin-top: 0; }}
          details.panel {{ margin: 14px 0; border: 1px solid var(--border); border-radius: 12px;
                           background: var(--surface-alt); }}
          details.panel summary {{ padding: 13px 15px; color: var(--text); cursor: pointer;
                                   font-weight: 750; list-style: none; }}
          details.panel summary::-webkit-details-marker {{ display: none; }}
          details.panel summary::before {{ content: '+ '; color: var(--primary-strong); }}
          details.panel[open] summary::before {{ content: '− '; }}
          details.panel form {{ padding: 0 15px 15px; }}
          .page-actions {{ display: flex; flex-wrap: wrap; gap: 8px; align-items: center;
                           margin: 0 0 16px; padding: 10px; border: 1px solid var(--border);
                           border-radius: 12px; background: var(--surface-alt); }}
          .action-label {{ color: var(--muted); font-size: .72rem; font-weight: 800;
                           letter-spacing: .08em; text-transform: uppercase; margin-right: 4px; }}
          .page-actions button {{ min-width: 0; padding: 7px 11px; }}
          dialog.modal {{ width: min(760px, calc(100vw - 28px)); max-height: min(860px, calc(100vh - 28px));
                          padding: 0; border: 1px solid var(--border); border-radius: 16px;
                          color: var(--text); background: var(--surface); box-shadow: var(--shadow); }}
          dialog.modal::backdrop {{ background: rgba(15, 23, 42, .56); backdrop-filter: blur(3px); }}
          .modal-header {{ display: flex; align-items: center; justify-content: space-between;
                           gap: 16px; padding: 15px 18px; border-bottom: 1px solid var(--border); }}
          .modal-header h2 {{ margin: 0; font-size: 1rem; }}
          .modal-close {{ min-width: 34px; width: 34px; height: 34px; padding: 0;
                          border: 1px solid var(--border); color: var(--muted); background: var(--surface-alt); }}
          dialog.modal form {{ padding: 18px; max-height: calc(100vh - 110px); overflow: auto; }}
          dialog.modal form button[type=submit] {{ grid-column: 1 / -1; justify-self: start; }}
          .confirm-button {{ position: sticky; bottom: 0; z-index: 1; min-width: 180px;
                             box-shadow: 0 -8px 16px color-mix(in srgb, var(--surface) 85%, transparent); }}
          form {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
                 gap: 10px; align-items: end; }}
          form.inline {{ display: flex; flex-wrap: wrap; align-items: center; }}
          label {{ display: grid; gap: 5px; color: var(--muted); font-size: .78rem; font-weight: 650; }}
          input, select, button {{ width: 100%; border: 1px solid var(--border); border-radius: 10px;
                                   padding: 8px 10px; color: var(--text); background: var(--surface);
                                   font: inherit; }}
          input:focus, select:focus {{ outline: 3px solid color-mix(in srgb, var(--primary) 22%, transparent);
                                       border-color: var(--primary); }}
          button {{ width: auto; min-width: 88px; color: white; background: var(--primary);
                    border-color: var(--primary); cursor: pointer; font-weight: 750; }}
          button:hover {{ background: var(--primary-strong); }}
          .danger {{ color: white; background: #c2414b; border-color: #c2414b; }}
          .danger:hover {{ background: #9f2833; }}
          .button {{ display: inline-flex; align-items: center; justify-content: center; width: auto;
                     min-width: 84px; padding: 7px 10px; border: 1px solid var(--primary);
                     border-radius: 10px; color: white; background: var(--primary);
                     text-decoration: none; font-size: .78rem; font-weight: 750; }}
          .button.secondary {{ color: var(--text); border-color: var(--border); background: var(--surface); }}
          .button.secondary:hover {{ background: var(--surface-alt); }}
          .muted {{ color: var(--muted); }}
          pre {{ overflow: auto; max-height: 480px; padding: 16px; border: 1px solid var(--border); border-radius: 13px;
                 color: var(--text); background: var(--surface-alt); white-space: pre-wrap; }}
          .table-wrap {{ overflow-x: auto; border: 1px solid var(--border); border-radius: 12px; }}
          table {{ width: 100%; border-collapse: collapse; table-layout: auto; font-variant-numeric: tabular-nums; }}
          th, td {{ padding: 8px 10px; border-bottom: 1px solid var(--border); text-align: left; white-space: nowrap; }}
          th {{ color: var(--muted); background: var(--surface-alt); font-size: .68rem; letter-spacing: .06em; text-transform: uppercase; }}
          th:last-child, td:last-child {{ text-align: right; }}
          td:last-child .button {{ margin-left: 5px; }}
          tr:last-child td {{ border-bottom: 0; }}
          tr:hover td {{ background: color-mix(in srgb, var(--primary) 5%, transparent); }}
          .badge {{ display: inline-flex; align-items: center; padding: 3px 8px; border-radius: 999px;
                    background: color-mix(in srgb, var(--accent) 15%, transparent); color: var(--accent);
                    font-size: .75rem; font-weight: 800; }}
          .empty {{ padding: 28px; border: 1px dashed var(--border); border-radius: 13px; color: var(--muted);
                    text-align: center; }}
          .toolbar {{ display: flex; justify-content: space-between; flex-wrap: wrap; gap: 9px;
                      align-items: center; margin-bottom: 18px; }}
          .toolbar p {{ margin: 0; }}
          .table-wrap table {{ min-width: 680px; }}
          .table-wrap td:nth-child(n+3), .table-wrap th:nth-child(n+3) {{ font-variant-numeric: tabular-nums; }}
          .table-wrap td:last-child, .table-wrap th:last-child {{ width: 1%; white-space: nowrap; }}
          .inline-form {{ display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }}
          .inline-form input {{ width: auto; min-width: 110px; }}
          .purchase-actions {{ display: grid; grid-template-columns: repeat(4, minmax(100px, 1fr)) auto;
                               align-items: center; }}
          .purchase-actions input, .purchase-actions select {{ width: 100%; min-width: 0; }}
          @media (max-width: 800px) {{ .app-layout {{ grid-template-columns: 1fr; }}
                                       .sidebar {{ position: static; display: flex; flex-wrap: wrap; gap: 4px; }}
                                       .sidebar-section, .sidebar .status {{ width: 100%; }}
                                       .sidebar a {{ flex: 1 1 140px; }} }}
          @media (max-width: 650px) {{ .shell {{ padding: 13px; }} main {{ padding: 18px; }}
                                       .topbar {{ align-items: flex-start; flex-direction: column; }} }}
          </style><link rel=\"stylesheet\" href=\"/assets/app.css\"></head><body>
          <div class=\"shell\">
            <header class=\"topbar\">
              <a class=\"brand\" href=\"/\"><span class=\"brand-mark\">P</span><span><strong>PartNest</strong><small>{}</small></span></a>
              <div class=\"theme-tabs\" role=\"tablist\" aria-label=\"Theme\">
                <button class=\"theme-tab\" type=\"button\" data-theme-tab=\"light\">☀ {}</button>
                <button class=\"theme-tab\" type=\"button\" data-theme-tab=\"dark\">☾ {}</button>
              </div>
            </header>
            <div class=\"app-layout\">
              <aside class=\"sidebar\">
                <div class=\"sidebar-section\">{}</div>
                <a href=\"/\">⌂ <span>{}</span></a>
                <div class=\"sidebar-section\">{}</div>
                <a href=\"/parts\">◈ <span>{}</span></a>
                <a href=\"/stock\">▣ <span>{}</span></a>
                <a href=\"/movements\">⇄ <span>{}</span></a>
                <div class=\"sidebar-section\">{}</div>
                <a href=\"/boards\">▤ <span>{}</span></a>
                <a href=\"/builds\">⚙ <span>{}</span></a>
                <div class=\"sidebar-section\">{}</div>
                <a href=\"/reports/stock\">◒ <span>{}</span></a>
                <a href=\"/reports/build\">◴ <span>{}</span></a>
                <div class=\"status\">● {}</div>
              </aside>
              <main><p class=\"eyebrow\">{}</p><h1>{}</h1>{}</main>
            </div>
          </div>
          <script>
            (() => {{
              const root = document.documentElement;
              const tabs = [...document.querySelectorAll('[data-theme-tab]')];
              const apply = theme => {{
                root.dataset.theme = theme;
                localStorage.setItem('partnest-theme', theme);
                tabs.forEach(tab => tab.classList.toggle('active', tab.dataset.themeTab === theme));
              }};
              tabs.forEach(tab => tab.addEventListener('click', () => apply(tab.dataset.themeTab)));
              apply(localStorage.getItem('partnest-theme') || 'light');
              document.querySelectorAll('.sidebar a').forEach(link => {{
                link.classList.toggle('active', link.pathname === window.location.pathname);
              }});
              const main = document.querySelector('main');
              const panels = [...document.querySelectorAll('details.panel')];
              if (main && panels.length) {{
                const actions = document.createElement('div');
                actions.className = 'page-actions';
                const label = document.createElement('span');
                label.className = 'action-label';
                label.textContent = document.documentElement.lang === 'pt-BR' ? 'Ações' : 'Actions';
                actions.append(label);
                main.insertBefore(actions, main.firstElementChild);
                panels.forEach((panel, index) => {{
                  const summary = panel.querySelector('summary');
                  const form = panel.querySelector('form');
                  if (!summary || !form) return;
                  const modal = document.createElement('dialog');
                  modal.className = 'modal';
                  modal.id = `modal-${{panel.id || index}}`;
                  const header = document.createElement('div');
                  header.className = 'modal-header';
                  const title = document.createElement('h2');
                  title.textContent = summary.textContent.trim();
                  const close = document.createElement('button');
                  close.className = 'modal-close';
                  close.type = 'button';
                  close.setAttribute('aria-label', 'Close');
                  close.textContent = '×';
                  close.addEventListener('click', () => modal.close());
                  header.append(title, close);
                  modal.append(header, form);
                  document.body.append(modal);
                  const open = document.createElement('button');
                  open.type = 'button';
                  open.className = 'button secondary';
                  open.textContent = summary.textContent.trim();
                  open.addEventListener('click', () => modal.showModal());
                  actions.append(open);
                  panel.remove();
                  if (window.location.hash === `#${{panel.id}}`) modal.showModal();
                }});
              }}
            }})();
          </script><script src=\"/assets/app.js\"></script></body></html>",
        if pt { "pt-BR" } else { "en" },
        escape_html(title),
         if pt { "offline · banco local" } else { "offline · local database" },
         if pt { "Claro" } else { "Light" },
         if pt { "Escuro" } else { "Dark" },
         if pt { "Navegação" } else { "Navigation" },
         if pt { "Painel" } else { "Dashboard" },
         if pt { "Inventário" } else { "Inventory" },
         if pt { "Componentes" } else { "Parts" },
         if pt { "Estoque" } else { "Stock" },
         if pt { "Movimentação" } else { "Movements" },
         if pt { "Engenharia" } else { "Engineering" },
         if pt { "Placas e BOMs" } else { "Boards and BOMs" },
         if pt { "Montagens" } else { "Builds" },
         if pt { "Relatórios" } else { "Reports" },
         if pt { "Estoque" } else { "Stock" },
         if pt { "Montagens" } else { "Builds" },
         if pt { "Offline · banco local" } else { "Offline · local database" },
         "PartNest workspace",
         escape_html(title),
        body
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
}
