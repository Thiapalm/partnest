use std::{
    env,
    fmt::Write as FmtWrite,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    extract::{Query, State},
    response::Html,
    routing::get,
};
use axum_server::tls_rustls::RustlsConfig;
use rand::RngCore;
use rcgen::generate_simple_self_signed;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::oneshot;
use url::form_urlencoded;

use crate::{AppError, Result};

const PRODUCTION_API: &str = "https://api.digikey.com";
const REDIRECT_URI: &str = "https://localhost:8443/callback";
const CALLBACK_PATH: &str = "/callback";

#[derive(Debug, Clone)]
pub(crate) struct Config {
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) api_base: String,
}

impl Config {
    pub(crate) fn from_environment() -> Option<Self> {
        let client_id = non_empty_env("DIGIKEY_CLIENT_ID")?;
        let client_secret = non_empty_env("DIGIKEY_CLIENT_SECRET")?;
        let api_base =
            non_empty_env("DIGIKEY_API_BASE_URL").unwrap_or_else(|| PRODUCTION_API.to_owned());
        Some(Self {
            client_id,
            client_secret,
            api_base,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Product {
    #[serde(alias = "ManufacturerPartNumber")]
    pub(crate) manufacturer_product_number: Option<String>,
    #[serde(rename = "ProductDescription", alias = "Description")]
    pub(crate) description: Option<ProductDescription>,
    pub(crate) detailed_description: Option<String>,
    pub(crate) manufacturer: Option<Manufacturer>,
    pub(crate) category: Option<Category>,
    pub(crate) parameters: Option<Vec<Parameter>>,
    pub(crate) datasheet_url: Option<String>,
    #[serde(rename = "ProductUrl")]
    pub(crate) url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum ProductDescription {
    Text(String),
    Object {
        #[serde(rename = "ProductDescription")]
        text: Option<String>,
    },
}

impl ProductDescription {
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text.as_str()),
            Self::Object { text } => text.as_deref(),
        }
    }
}

impl Product {
    pub(crate) fn matches_mpn(&self, mpn: &str) -> bool {
        self.manufacturer_product_number
            .as_deref()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case(mpn.trim()))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Manufacturer {
    pub(crate) name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Category {
    pub(crate) name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Parameter {
    pub(crate) parameter_text: Option<String>,
    pub(crate) value_text: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct KeywordResponse {
    products: Option<Vec<Product>>,
    exact_matches: Option<Vec<Product>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug)]
struct CallbackState {
    expected_state: String,
    sender: Mutex<Option<oneshot::Sender<Result<String>>>>,
}

pub(crate) fn search(keyword: &str, data_dir: &Path, config: &Config) -> Result<Vec<Product>> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let Config {
        client_id,
        client_secret,
        api_base,
    } = config;
    let http = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(network_error)?;
    let token_path = data_dir.join(token_file_name(api_base));
    let token = load_token(&token_path)?;
    let token = match token {
        Some(token) if token.expires_at > unix_now().saturating_add(60) => token,
        Some(token) if token.refresh_token.is_some() => {
            let refreshed = refresh_token(&http, api_base, client_id, client_secret, &token)?;
            save_token(&token_path, &refreshed)?;
            refreshed
        }
        _ => {
            let authenticated = authorize(&http, api_base, client_id, client_secret)?;
            save_token(&token_path, &authenticated)?;
            authenticated
        }
    };

    let response = http
        .post(format!("{api_base}/products/v4/search/keyword"))
        .bearer_auth(token.access_token)
        .header("X-DIGIKEY-Client-Id", client_id)
        .header("X-DIGIKEY-Locale-Site", "US")
        .header("X-DIGIKEY-Locale-Language", "en")
        .header("X-DIGIKEY-Locale-Currency", "USD")
        .header("X-DIGIKEY-Locale-ShipToCountry", "US")
        .json(&serde_json::json!({
            "Keywords": keyword,
            "Limit": 10,
            "Offset": 0
        }))
        .send()
        .map_err(network_error)?;
    let response: KeywordResponse = response_json(response, "product search")?;

    Ok(response
        .exact_matches
        .filter(|matches| !matches.is_empty())
        .or(response.products)
        .unwrap_or_default())
}

fn authorize(
    http: &reqwest::blocking::Client,
    api_base: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<StoredToken> {
    let mut state_bytes = [0_u8; 32];
    rand::rng().fill_bytes(&mut state_bytes);
    let mut state = String::with_capacity(state_bytes.len() * 2);
    for byte in state_bytes {
        let _ = write!(&mut state, "{byte:02x}");
    }
    let mut url = form_urlencoded::Serializer::new(format!("{api_base}/v1/oauth2/authorize?"));
    url.append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("state", &state);
    let (runtime, callback) = start_callback_server(state)?;
    open_browser(&url.finish())?;
    let code = runtime.block_on(callback).map_err(|error| {
        AppError::Operation(format!("Digi-Key callback server stopped: {error}"))
    })??;

    let response = http
        .post(format!("{api_base}/v1/oauth2/token"))
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT_URI),
        ])
        .send()
        .map_err(network_error)?;
    token_from_response(response, "authorization")
}

fn refresh_token(
    http: &reqwest::blocking::Client,
    api_base: &str,
    client_id: &str,
    client_secret: &str,
    token: &StoredToken,
) -> Result<StoredToken> {
    let refresh_token = token.refresh_token.as_deref().ok_or_else(|| {
        AppError::Operation("Digi-Key token has no refresh token; authorization is required".into())
    })?;
    let response = http
        .post(format!("{api_base}/v1/oauth2/token"))
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .send()
        .map_err(network_error)?;
    let mut refreshed = token_from_response(response, "token refresh")?;
    if refreshed.refresh_token.is_none() {
        refreshed.refresh_token.clone_from(&token.refresh_token);
    }
    Ok(refreshed)
}

fn token_from_response(
    response: reqwest::blocking::Response,
    operation: &str,
) -> Result<StoredToken> {
    let response: TokenResponse = response_json(response, operation)?;
    Ok(StoredToken {
        access_token: response.access_token,
        refresh_token: response.refresh_token,
        expires_at: unix_now().saturating_add(response.expires_in.unwrap_or(300)),
    })
}

fn start_callback_server(
    expected_state: String,
) -> Result<(tokio::runtime::Runtime, oneshot::Receiver<Result<String>>)> {
    let (sender, receiver) = oneshot::channel();
    let callback_state = Arc::new(CallbackState {
        expected_state,
        sender: Mutex::new(Some(sender)),
    });
    let certificate =
        generate_simple_self_signed(vec!["localhost".to_owned()]).map_err(|error| {
            AppError::Operation(format!("could not create local HTTPS certificate: {error}"))
        })?;
    let certificate_pem = certificate.cert.pem();
    let private_key_pem = certificate.key_pair.serialize_pem();
    let listeners = ["127.0.0.1:8443", "[::1]:8443"]
        .into_iter()
        .map(|address| {
            let listener = std::net::TcpListener::bind(address).map_err(|error| {
                AppError::Operation(format!(
                    "could not bind OAuth callback at {address}: {error}"
                ))
            })?;
            listener.set_nonblocking(true).map_err(|error| {
                AppError::Operation(format!(
                    "could not configure OAuth callback at {address}: {error}"
                ))
            })?;
            Ok(listener)
        })
        .collect::<Result<Vec<_>>>()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| AppError::Operation(format!("could not create OAuth runtime: {error}")))?;
    let router = Router::new()
        .route(CALLBACK_PATH, get(oauth_callback))
        .with_state(Arc::clone(&callback_state));
    let config = runtime
        .block_on(RustlsConfig::from_pem(
            certificate_pem.into_bytes(),
            private_key_pem.into_bytes(),
        ))
        .map_err(|error| {
            AppError::Operation(format!("could not configure local HTTPS: {error}"))
        })?;
    for listener in listeners {
        let router = router.clone();
        let config = config.clone();
        let callback_state = Arc::clone(&callback_state);
        runtime.spawn(async move {
            if let Err(error) = axum_server::from_tcp_rustls(listener, config)
                .serve(router.into_make_service())
                .await
                && let Ok(mut sender) = callback_state.sender.lock()
                && let Some(sender) = sender.take()
            {
                let _ = sender.send(Err(AppError::Operation(format!(
                    "Digi-Key OAuth callback server failed: {error}"
                ))));
            }
        });
    }
    Ok((runtime, receiver))
}

async fn oauth_callback(
    State(state): State<Arc<CallbackState>>,
    Query(query): Query<CallbackQuery>,
) -> Html<&'static str> {
    let result = if let Some(error) = query.error {
        Err(AppError::Operation(format!(
            "Digi-Key authorization failed: {}",
            query.error_description.unwrap_or(error)
        )))
    } else if query.state.as_deref() != Some(&state.expected_state) {
        Err(AppError::Operation(
            "Digi-Key authorization failed: invalid OAuth state".to_owned(),
        ))
    } else {
        query.code.ok_or_else(|| {
            AppError::Operation("Digi-Key authorization callback did not contain a code".to_owned())
        })
    };
    if let Ok(mut sender) = state.sender.lock()
        && let Some(sender) = sender.take()
    {
        let _ = sender.send(result);
    }
    Html(
        "<html><body><h1>PartNest authorization received</h1><p>You can close this window.</p></body></html>",
    )
}

fn open_browser(url: &str) -> Result<()> {
    let command = if cfg!(target_os = "windows") {
        ("cmd", vec!["/C", "start", "", url])
    } else if cfg!(target_os = "macos") {
        ("open", vec![url])
    } else {
        ("xdg-open", vec![url])
    };
    Command::new(command.0)
        .args(command.1)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            AppError::Operation(format!(
                "could not open Digi-Key authorization URL: {error}"
            ))
        })?;
    Ok(())
}

fn load_token(path: &Path) -> Result<Option<StoredToken>> {
    match fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents)
            .map(Some)
            .map_err(|error| AppError::Operation(format!("invalid Digi-Key token file: {error}"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AppError::Operation(format!(
            "could not read Digi-Key token file: {error}"
        ))),
    }
}

fn save_token(path: &Path, token: &StoredToken) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| {
        AppError::Operation(format!("could not create token directory: {error}"))
    })?;
    let temporary = PathBuf::from(format!("{}.tmp", path.display()));
    let mut file = File::create(&temporary)
        .map_err(|error| AppError::Operation(format!("could not create token file: {error}")))?;
    serde_json::to_writer(&mut file, token)
        .map_err(|error| AppError::Operation(format!("could not write token file: {error}")))?;
    file.write_all(b"\n")
        .map_err(|error| AppError::Operation(format!("could not finish token file: {error}")))?;
    file.sync_all()
        .map_err(|error| AppError::Operation(format!("could not sync token file: {error}")))?;
    fs::rename(&temporary, path)
        .map_err(|error| AppError::Operation(format!("could not save token file: {error}")))?;
    restrict_permissions(path)?;
    Ok(())
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| AppError::Operation(format!("could not protect token file: {error}")))
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn token_file_name(api_base: &str) -> &'static str {
    if api_base == PRODUCTION_API {
        "digikey-oauth-production.json"
    } else {
        "digikey-oauth-sandbox.json"
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

fn network_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(format!("Digi-Key request failed: {error}"))
}

fn response_json<T: DeserializeOwned>(
    response: reqwest::blocking::Response,
    operation: &str,
) -> Result<T> {
    let status = response.status();
    let body = response.text().map_err(network_error)?;
    if !status.is_success() {
        return Err(AppError::Operation(format!(
            "Digi-Key {operation} failed ({status}): {body}"
        )));
    }
    serde_json::from_str(&body)
        .map_err(|error| AppError::Operation(format!("Digi-Key returned invalid JSON: {error}")))
}
