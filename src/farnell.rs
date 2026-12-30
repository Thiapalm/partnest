use std::time::Duration;

use serde::Deserialize;

use crate::{AppError, Result};

const API_URL: &str = "https://api.element14.com/catalog/products";

#[derive(Debug, Clone)]
pub(crate) struct Config {
    pub(crate) api_key: String,
    pub(crate) store_id: String,
    pub(crate) api_url: String,
}

impl Config {
    pub(crate) fn from_environment() -> Option<Self> {
        let api_key = std::env::var("FARNELL_API_KEY")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())?;
        let store_id = std::env::var("FARNELL_STORE_ID")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "pt.farnell.com".to_owned());
        Some(Self {
            api_key,
            store_id,
            api_url: API_URL.to_owned(),
        })
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchResponse {
    #[serde(rename = "manufacturerPartNumberSearchReturn")]
    pub(crate) result: SearchResult,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchResult {
    pub(crate) products: Option<Vec<Product>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Product {
    pub(crate) manufacturer_part_number: Option<String>,
    pub(crate) translated_manufacturer_part_number: Option<String>,
    pub(crate) display_name: Option<String>,
    pub(crate) brand_name: Option<String>,
    pub(crate) datasheets: Option<Vec<Datasheet>>,
    pub(crate) attributes: Option<Vec<Attribute>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Datasheet {
    pub(crate) description: Option<String>,
    pub(crate) url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attribute {
    pub(crate) attribute_label: String,
    pub(crate) attribute_value: String,
}

impl Product {
    pub(crate) fn mpn(&self) -> Option<&str> {
        self.manufacturer_part_number
            .as_deref()
            .or(self.translated_manufacturer_part_number.as_deref())
    }

    pub(crate) fn matches_mpn(&self, mpn: &str) -> bool {
        let Some(value) = self.mpn() else {
            return false;
        };
        let value = value.trim().to_ascii_lowercase();
        let mpn = mpn.trim().to_ascii_lowercase();
        value == mpn
            || value
                .strip_prefix(&format!("{mpn}-"))
                .is_some_and(|suffix| !suffix.is_empty())
            || value
                .strip_prefix(&format!("{mpn},"))
                .is_some_and(|suffix| !suffix.is_empty())
    }

    pub(crate) fn attribute(&self, needle: &str) -> Option<&str> {
        self.attributes.as_ref()?.iter().find_map(|attribute| {
            attribute
                .attribute_label
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
                .then_some(attribute.attribute_value.as_str())
        })
    }

    pub(crate) fn footprint(&self) -> Option<&str> {
        self.attribute("package").or_else(|| self.attribute("case"))
    }
}

pub(crate) fn search(keyword: &str, config: &Config) -> Result<Vec<Product>> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(network_error)?
        .get(&config.api_url)
        .query(&[
            ("term", format!("manuPartNum:{keyword}")),
            ("storeInfo.id", config.store_id.clone()),
            ("callInfo.apiKey", config.api_key.clone()),
            ("callInfo.responseDataFormat", "JSON".to_owned()),
            ("resultsSettings.responseGroup", "large".to_owned()),
        ])
        .send()
        .map_err(network_error)?;
    let response: SearchResponse = response_json(response, "product search")?;
    Ok(response.result.products.unwrap_or_default())
}

fn network_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(format!("Farnell request failed: {error}"))
}

fn response_json<T: serde::de::DeserializeOwned>(
    response: reqwest::blocking::Response,
    operation: &str,
) -> Result<T> {
    let status = response.status();
    let body = response.text().map_err(network_error)?;
    if !status.is_success() {
        return Err(AppError::Operation(format!(
            "Farnell {operation} failed ({status}): {body}"
        )));
    }
    serde_json::from_str(&body)
        .map_err(|error| AppError::Operation(format!("Farnell returned invalid JSON: {error}")))
}

#[cfg(test)]
mod tests {
    use super::SearchResponse;

    #[test]
    fn accepts_empty_search_response_without_products() {
        let response: SearchResponse =
            serde_json::from_str(r#"{"manufacturerPartNumberSearchReturn":{"numberOfResults":0}}"#)
                .expect("empty Farnell response should be accepted");
        assert!(response.result.products.is_none());
    }

    #[test]
    fn accepts_null_products_in_empty_search_response() {
        let response: SearchResponse = serde_json::from_str(
            r#"{"manufacturerPartNumberSearchReturn":{"numberOfResults":0,"products":null}}"#,
        )
        .expect("null Farnell products should be accepted");
        assert!(response.result.products.is_none());
    }
}
