use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    Form, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use tokio::runtime::Builder;

use crate::{
    AppError, Language, Result, apply_migrations, catalog, database_path, inventory, open_database,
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
        .route("/parts", get(parts))
        .route("/parts/add", post(add_part))
        .route("/stock", get(stock))
        .route("/stock/in", post(stock_in))
        .route("/stock/out", post(stock_out))
        .route("/stock/move", post(stock_move))
        .with_state(state)
}

async fn health() -> &'static str {
    "ok"
}

async fn index(State(state): State<Arc<AppState>>) -> Html<String> {
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Html(page(
        &state,
        if pt { "Painel" } else { "Dashboard" },
        &format!(
            "<p>{}</p>
             <nav><a href=\"/parts\">{}</a> · <a href=\"/stock\">{}</a></nav>
             <h2>{}</h2>
             <form method=\"post\" action=\"/parts/add\">
               <label>Part number <input name=\"part_number\" required></label>
               <label>Company part number <input name=\"company_part_number\" required></label>
               <label>Manufacturer <input name=\"manufacturer\" required></label>
               <label>Manufacturer part number <input name=\"manufacturer_part_number\" required></label>
               <label>Description <input name=\"description\" required></label>
               <label>Category <input name=\"category\"></label>
               <button type=\"submit\">{}</button>
             </form>",
            if pt {
                "Banco de dados local e modo offline ativo."
            } else {
                "Local database and offline mode are active."
            },
            if pt { "Componentes" } else { "Parts" },
            if pt { "Estoque" } else { "Stock" },
            if pt { "Adicionar componente" } else { "Add component" },
            if pt { "Salvar" } else { "Save" }
        ),
    ))
}

async fn parts(State(state): State<Arc<AppState>>) -> ResultHtml {
    let connection = connection(&state)?;
    let rows = catalog::list_parts(&connection)?;
    let pt = matches!(state.language, Language::PortugueseBrazil);
    Ok(Html(page(
        &state,
        if pt { "Componentes" } else { "Parts" },
        &format!(
            "<p><a href=\"/\">{}</a></p><pre>{}</pre>",
            if pt { "Início" } else { "Home" },
            escape_html(&rows)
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
             <h2>{}</h2>
             <form method=\"post\" action=\"/stock/in\">
               <input name=\"part\" placeholder=\"Part number\" required>
               <input name=\"quantity\" type=\"number\" step=\"any\" min=\"0\" placeholder=\"Quantity\" required>
               <input name=\"location\" placeholder=\"Location\" required>
               <input name=\"lot\" placeholder=\"Lot\">
               <button type=\"submit\">{}</button>
             </form>",
            if pt { "Início" } else { "Home" },
            if pt { "Pesquisar" } else { "Search" },
            if pt { "Pesquisar" } else { "Search" },
            escape_html(&rows),
            if pt { "Entrada de estoque" } else { "Stock receipt" },
            if pt { "Receber" } else { "Receive" }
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

type ResultHtml = Result<Html<String>>;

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
