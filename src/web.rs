use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    Form, Router,
    extract::{Multipart, Query, State},
    http::StatusCode,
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

#[derive(Debug, Serialize)]
struct ApiPart {
    part_number: String,
    company_part_number: String,
    manufacturer: String,
    manufacturer_part_number: String,
    description: String,
    category: Option<String>,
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
}

#[derive(Debug, Deserialize)]
struct PurchaseListQuery {
    list_id: i64,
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
struct BuildReserveForm {
    board: String,
    revision: String,
    quantity: f64,
}

#[derive(Debug, Deserialize)]
struct BuildConsumeForm {
    order_id: i64,
    quantity: f64,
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
        .route("/parts/add", post(add_part))
        .route("/export", post(export_data))
        .route("/backup", post(backup_data))
        .route("/restore", post(restore_data))
        .route("/references/add", post(add_reference))
        .route("/aliases/add", post(add_alias))
        .route("/parameters/add", post(add_parameter))
        .route("/tags/add", post(add_tag))
        .route("/stock", get(stock))
        .route("/stock/in", post(stock_in))
        .route("/stock/out", post(stock_out))
        .route("/stock/move", post(stock_move))
        .route("/stock/reconcile", get(reconcile_stock))
        .route("/reports/stock", get(stock_report))
        .route("/reports/build", get(build_report))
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
        .route("/bom/substitute", post(add_substitute))
        .route("/bom/receive", post(receive_purchase))
        .route("/build/plan", get(build_plan))
        .route("/build/reserve", post(build_reserve))
        .route("/build/consume", post(build_consume))
        .route("/build/loss", post(build_loss))
        .route("/build/cancel", post(build_cancel))
        .with_state(state)
}

async fn health() -> &'static str {
    "ok"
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
                    p.manufacturer_part_number, p.description, p.category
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

async fn index(State(state): State<Arc<AppState>>) -> Html<String> {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Html(page(
        &state,
        if pt { "Painel" } else { "Dashboard" },
        &format!(
            "<p>{}</p>
             <nav><a href=\"/parts\">{}</a> · <a href=\"/stock\">{}</a> · <a href=\"/reports/stock\">{}</a> · <a href=\"/boards\">{}</a></nav>
             <h2>{}</h2>
             <form method=\"post\" action=\"/parts/add\">
               <label>Part number <input name=\"part_number\" required></label>
               <label>Company part number <input name=\"company_part_number\" required></label>
               <label>Manufacturer <input name=\"manufacturer\" required></label>
               <label>Manufacturer part number <input name=\"manufacturer_part_number\" required></label>
               <label>Description <input name=\"description\" required></label>
               <label>Category <input name=\"category\"></label>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/export\">
               <input type=\"hidden\" name=\"format\" value=\"json\">
               <input name=\"output\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/backup\">
               <input name=\"output\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/restore\">
               <input name=\"input\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>",
            if pt {
                "Banco de dados local e modo offline ativo."
            } else {
                "Local database and offline mode are active."
            },
            if pt { "Componentes" } else { "Parts" },
            if pt { "Estoque" } else { "Stock" },
            if pt { "Relatórios" } else { "Reports" },
            if pt { "Placas e BOMs" } else { "Boards and BOMs" },
            if pt { "Adicionar componente" } else { "Add component" },
            if pt { "Salvar" } else { "Save" },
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
            "Backup",
            if pt { "Restaurar backup" } else { "Restore backup" },
            if pt {
                "Caminho do backup de entrada"
            } else {
                "Backup input path"
            },
            if pt { "Restaurar" } else { "Restore" },
        ),
    ))
}

#[allow(clippy::too_many_lines)]
async fn parts(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let rows = catalog::list_parts(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt { "Componentes" } else { "Parts" },
        &format!(
            "<p><a href=\"/\">{}</a></p><pre>{}</pre>
             <h2>{}</h2>
             <form method=\"post\" action=\"/references/add\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"reference_type\" placeholder=\"Type\" required>
               <input name=\"title\" placeholder=\"Title\" required>
               <input name=\"url\" placeholder=\"URL\">
               <input name=\"local_path\" placeholder=\"Local file path\">
               <input name=\"description\" placeholder=\"Description\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/aliases/add\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"value\" placeholder=\"Alias\" required>
               <input name=\"kind\" placeholder=\"Kind\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/parameters/add\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"name\" placeholder=\"Parameter\" required>
               <input name=\"value\" placeholder=\"Value\" required>
               <input name=\"unit\" placeholder=\"Unit\">
               <input name=\"tolerance\" type=\"number\" step=\"any\" placeholder=\"Tolerance\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/tags/add\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"tag\" placeholder=\"Tag\" required>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Início" } else { "Home" },
            escape_html(&rows),
            if pt {
                "Adicionar referência"
            } else {
                "Add reference"
            },
            if pt {
                "Salvar referência"
            } else {
                "Save reference"
            },
            if pt { "Adicionar alias" } else { "Add alias" },
            if pt { "Salvar alias" } else { "Save alias" },
            if pt {
                "Adicionar parâmetro"
            } else {
                "Add parameter"
            },
            if pt {
                "Salvar parâmetro"
            } else {
                "Save parameter"
            },
            if pt { "Adicionar tag" } else { "Add tag" },
            if pt { "Salvar tag" } else { "Save tag" },
        ),
    )))
}

async fn add_part(State(state): State<Arc<AppState>>, Form(form): Form<PartForm>) -> ResultHtml {
    let connection = connection(&state)?;
    catalog::add_part(
        &connection,
        &catalog::PartInput {
            part_number: form.part_number,
            company_part_number: form.company_part_number,
            manufacturer: form.manufacturer,
            manufacturer_part_number: form.manufacturer_part_number,
            description: form.description,
            category: form.category,
            value: None,
            unit: None,
            footprint: None,
            symbol: None,
        },
    )?;
    Ok(Html(page(
        &state,
        "PartNest",
        "<p>Component saved.</p><p><a href=\"/parts\">Back to parts</a></p>",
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
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt { "Estoque" } else { "Stock" },
        &format!(
            "<p><a href=\"/\">{}</a></p>
             <form method=\"get\" action=\"/stock\">
               <input name=\"search\" placeholder=\"{}\">
               <button type=\"submit\">{}</button>
             </form>
             <pre>{}</pre>
             <form method=\"get\" action=\"/stock/reconcile\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/stock/in\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"Quantity\" required>
               <input name=\"location\" placeholder=\"Location\" required>
               <input name=\"lot\" placeholder=\"Lot\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/stock/out\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"Quantity\" required>
               <input name=\"location\" placeholder=\"Location\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/stock/move\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"Quantity\" required>
               <input name=\"from\" placeholder=\"From location\" required>
               <input name=\"to\" placeholder=\"To location\" required>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Início" } else { "Home" },
            if pt { "Pesquisar" } else { "Search" },
            if pt { "Pesquisar" } else { "Search" },
            escape_html(&rows),
            if pt { "Conferir saldos" } else { "Reconcile balances" },
            if pt { "Entrada de estoque" } else { "Stock receipt" },
            if pt { "Receber" } else { "Receive" },
            if pt { "Saída de estoque" } else { "Stock issue" },
            if pt { "Retirar" } else { "Issue" },
            if pt { "Transferência de estoque" } else { "Stock transfer" },
            if pt { "Transferir" } else { "Transfer" },
        ),
    )))
}

async fn stock_report(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let report = inventory::report(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Relatório de estoque"
        } else {
            "Stock report"
        },
        &format!(
            "            <p><a href=\"/\">{}</a> · <a href=\"/stock\">{}</a> · <a href=\"/reports/build\">{}</a></p><pre>{}</pre>",
            if pt { "Início" } else { "Home" },
            if pt { "Estoque" } else { "Stock" },
            if pt { "Montagens" } else { "Builds" },
            escape_html(&report)
        ),
    )))
}

async fn build_report(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let report = build::report(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Relatório de montagem"
        } else {
            "Build report"
        },
        &format!(
            "<p><a href=\"/\">{}</a> · <a href=\"/reports/stock\">{}</a></p><pre>{}</pre>",
            if pt { "Início" } else { "Home" },
            if pt { "Estoque" } else { "Stock" },
            escape_html(&report)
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

#[allow(clippy::too_many_lines)]
async fn boards(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let rows = bom::list_boards(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Placas e BOMs"
        } else {
            "Boards and BOMs"
        },
        &format!(
            "<p><a href=\"/\">{}</a></p>
             <pre>{}</pre>
             <h2>{}</h2>
             <form method=\"post\" action=\"/boards/add\">
               <input name=\"name\" placeholder=\"{}\" required>
               <input name=\"description\" placeholder=\"{}\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/bom/import-upload\" enctype=\"multipart/form-data\">
               <input name=\"board\" placeholder=\"{}\" required>
               <input name=\"revision\" placeholder=\"{}\" required>
               <input name=\"file\" type=\"file\" accept=\".csv\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/bom/import-xml-upload\" enctype=\"multipart/form-data\">
               <input name=\"board\" placeholder=\"{}\" required>
               <input name=\"revision\" placeholder=\"{}\" required>
               <input name=\"file\" type=\"file\" accept=\".xml\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"get\" action=\"/bom/check\">
               <input name=\"board\" placeholder=\"{}\" required>
               <input name=\"revision\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/bom/receive\">
               <input name=\"list_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <input name=\"part\" placeholder=\"{}\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\" required>
               <input name=\"location\" placeholder=\"{}\" required>
               <input name=\"lot\" placeholder=\"{}\">
               <input name=\"unit_cost\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"get\" action=\"/bom/purchase-list\">
               <input name=\"list_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/bom/substitute\">
               <input name=\"line_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <input name=\"part\" placeholder=\"{}\" required>
               <input name=\"note\" placeholder=\"{}\">
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"get\" action=\"/build/plan\">
               <input name=\"board\" placeholder=\"{}\" required>
               <input name=\"revision\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/build/reserve\">
               <input name=\"board\" placeholder=\"{}\" required>
               <input name=\"revision\" placeholder=\"{}\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/build/consume\">
               <input name=\"order_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/build/loss\">
               <input name=\"order_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <input name=\"part\" placeholder=\"{}\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"{}\" required>
               <input name=\"reason\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>
             <h2>{}</h2>
             <form method=\"post\" action=\"/build/cancel\">
               <input name=\"order_id\" type=\"number\" min=\"1\" placeholder=\"{}\" required>
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Início" } else { "Home" },
            escape_html(&rows),
            if pt { "Adicionar placa" } else { "Add board" },
            if pt { "Nome da placa" } else { "Board name" },
            if pt { "Descrição" } else { "Description" },
            if pt { "Salvar" } else { "Save" },
            if pt {
                "Importar BOM KiCad"
            } else {
                "Import KiCad BOM"
            },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            if pt { "Importar" } else { "Import" },
            if pt { "Importar BOM XML do KiCad" } else { "Import KiCad XML BOM" },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            if pt { "Importar XML" } else { "Import XML" },
            if pt {
                "Verificar disponibilidade"
            } else {
                "Check availability"
            },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            if pt { "Verificar" } else { "Check" },
            if pt { "Receber compra" } else { "Receive purchase" },
            if pt { "ID da lista" } else { "List ID" },
            if pt { "Componente" } else { "Part" },
            if pt { "Quantidade" } else { "Quantity" },
            if pt { "Local" } else { "Location" },
            if pt { "Lote (opcional)" } else { "Lot (optional)" },
            if pt { "Custo unitário (opcional)" } else { "Unit cost (optional)" },
            if pt { "Receber" } else { "Receive" },
            if pt { "Consultar lista de compras" } else { "Show purchase list" },
            if pt { "ID da lista" } else { "List ID" },
            if pt { "Consultar" } else { "Show" },
            if pt { "Adicionar substituto aprovado" } else { "Add approved substitute" },
            if pt { "ID da linha da BOM" } else { "BOM line ID" },
            if pt { "Componente substituto" } else { "Substitute part" },
            if pt { "Observação (opcional)" } else { "Note (optional)" },
            if pt { "Adicionar" } else { "Add" },
            if pt { "Planejar montagem" } else { "Plan build" },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            if pt { "Verificar" } else { "Check" },
            if pt { "Reservar estoque" } else { "Reserve stock" },
            if pt { "Placa" } else { "Board" },
            if pt { "Revisão" } else { "Revision" },
            if pt { "Quantidade" } else { "Quantity" },
            if pt { "Reservar" } else { "Reserve" },
            if pt { "Consumir montagem" } else { "Consume build" },
            if pt { "ID da ordem" } else { "Order ID" },
            if pt { "Quantidade de placas" } else { "Board quantity" },
            if pt { "Consumir" } else { "Consume" },
            if pt { "Registrar perda" } else { "Register loss" },
            if pt { "ID da ordem" } else { "Order ID" },
            if pt { "Componente" } else { "Part" },
            if pt { "Quantidade" } else { "Quantity" },
            if pt { "Motivo" } else { "Reason" },
            if pt { "Registrar" } else { "Register" },
            if pt { "Cancelar montagem" } else { "Cancel build" },
            if pt { "ID da ordem" } else { "Order ID" },
            if pt { "Cancelar" } else { "Cancel" },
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
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::create_purchase_list(&connection, &form.board, &form.revision)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">Back to boards</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn show_purchase_list(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PurchaseListQuery>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = bom::show_purchase_list(&connection, query.list_id)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt {
            "Lista de compras"
        } else {
            "Purchase list"
        },
        &format!(
            "<p><a href=\"/boards\">{}</a></p><pre>{}</pre>",
            if pt {
                "Voltar para placas"
            } else {
                "Back to boards"
            },
            escape_html(&result)
        ),
    )))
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
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::consume(
        &connection,
        &build::BuildConsumeInput {
            order_id: form.order_id,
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
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">Back to boards</a></p>",
            escape_html(&result)
        ),
    )))
}

async fn build_cancel(
    State(state): State<Arc<AppState>>,
    Form(form): Form<BuildCancelForm>,
) -> ResultHtml {
    let connection = connection(&state)?;
    let result = build::cancel(&connection, form.order_id)?;
    Ok(Html(page(
        &state,
        "PartNest",
        &format!(
            "<p>{}</p><p><a href=\"/boards\">Back to boards</a></p>",
            escape_html(&result)
        ),
    )))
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

fn page(state: &AppState, title: &str, body: &str) -> String {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    format!(
        "<!doctype html><html lang=\"{}\"><head>
         <meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
         <title>{} · PartNest</title>
         <style>
         :root {{ color-scheme: light; font-family: system-ui, sans-serif; color: #263238; background: #f5f8fa; }}
         body {{ max-width: 1000px; margin: 0 auto; padding: 2rem; }}
         main {{ background: white; border: 1px solid #dce5e9; border-radius: 12px; padding: 2rem; box-shadow: 0 4px 18px #26323812; }}
         nav, form {{ display: flex; flex-wrap: wrap; gap: .75rem; align-items: center; }}
         label {{ display: grid; gap: .25rem; }}
         input, button {{ border: 1px solid #b8c8cf; border-radius: 6px; padding: .55rem .7rem; font: inherit; }}
         button {{ color: white; background: #176b78; cursor: pointer; }}
         a {{ color: #176b78; }}
         pre {{ overflow: auto; padding: 1rem; background: #eef4f6; border-radius: 8px; }}
         </style></head><body><main>
         <header><strong>PartNest</strong> · {}</header>
         <h1>{}</h1>{}
         </main></body></html>",
        if pt { "pt-BR" } else { "en" },
        escape_html(title),
         "offline",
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
    use super::escape_html;

    #[test]
    fn escapes_html_text() {
        assert_eq!(
            escape_html("<script>alert(\"x\")</script>"),
            "&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;"
        );
    }
}
