use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{AppError, Result};

const API_URL: &str = "https://api.mouser.com/api/v1/search/partnumber";

#[derive(Debug, Clone)]
pub(crate) struct Config {
    pub(crate) api_key: String,
    pub(crate) api_url: String,
}

impl Config {
    pub(crate) fn from_environment() -> Option<Self> {
        let api_key = std::env::var("MOUSER_API_KEY")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())?;
        Some(Self {
            api_key,
            api_url: API_URL.to_owned(),
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
struct SearchRequest {
    search_by_part_request: SearchByPartRequest,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchByPartRequest {
    mouser_part_number: String,
    part_search_options: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SearchResponse {
    errors: Option<Vec<ApiError>>,
    search_results: Option<SearchResults>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SearchResults {
    parts: Option<Vec<Product>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApiError {
    code: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Product {
    pub(crate) manufacturer_part_number: Option<String>,
    pub(crate) manufacturer: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) data_sheet_url: Option<String>,
    #[serde(rename = "ProductDetailUrl")]
    pub(crate) detail_url: Option<String>,
    #[serde(rename = "ProductAttributes")]
    pub(crate) attributes: Option<Vec<ProductAttribute>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ProductAttribute {
    pub(crate) attribute_name: Option<String>,
    pub(crate) attribute_value: Option<String>,
}

impl Product {
    pub(crate) fn matches_mpn(&self, mpn: &str) -> bool {
        let Some(value) = self.manufacturer_part_number.as_deref() else {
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
            let name = attribute.attribute_name.as_deref()?;
            name.to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
                .then_some(attribute.attribute_value.as_deref().unwrap_or_default())
        })
    }

    pub(crate) fn footprint(&self) -> Option<&str> {
        self.attribute("package").or_else(|| self.attribute("case"))
    }
}

pub(crate) fn search(keyword: &str, config: &Config) -> Result<Vec<Product>> {
    let request = SearchRequest {
        search_by_part_request: SearchByPartRequest {
            mouser_part_number: keyword.to_owned(),
            part_search_options: "Exact".to_owned(),
        },
    };
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(network_error)?
        .post(&config.api_url)
        .query(&[("apiKey", config.api_key.clone())])
        .json(&request)
        .send()
        .map_err(network_error)?;
    let status = response.status();
    let body = response.text().map_err(network_error)?;
    if !status.is_success() {
        return Err(AppError::Operation(format!(
            "Mouser product search failed ({status}): {body}"
        )));
    }
    let response: SearchResponse = serde_json::from_str(&body)
        .map_err(|error| AppError::Operation(format!("Mouser returned invalid JSON: {error}")))?;
    if let Some(errors) = response.errors.filter(|errors| !errors.is_empty()) {
        let message = errors
            .into_iter()
            .map(|error| match (error.code, error.message) {
                (Some(code), Some(message)) => format!("{code}: {message}"),
                (None, Some(message)) => message,
                (Some(code), None) => code,
                (None, None) => "unknown error".to_owned(),
            })
            .collect::<Vec<_>>()
            .join("; ");
        return Err(AppError::Operation(format!(
            "Mouser product search failed: {message}"
        )));
    }
    Ok(response
        .search_results
        .and_then(|results| results.parts)
        .unwrap_or_default())
}

fn network_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(format!("Mouser request failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{Product, SearchResponse};

    #[test]
    fn parses_product_response() {
        let response: SearchResponse = serde_json::from_str(
            r#"{
                "SearchResults": {
                    "NumberOfResult": 1,
                    "Parts": [{
                        "ManufacturerPartNumber": "BSS84LT1G",
                        "Manufacturer": "onsemi",
                        "Description": "P-channel MOSFET",
                        "DataSheetUrl": "https://example.com/bss84.pdf",
                        "ProductAttributes": [{
                            "AttributeName": "Package / Case",
                            "AttributeValue": "SOT-23"
                        }]
                    }]
                }
            }"#,
        )
        .expect("Mouser response should parse");
        let product = response
            .search_results
            .and_then(|results| results.parts)
            .and_then(|mut products| products.pop())
            .expect("product should be present");
        assert!(product.matches_mpn("BSS84LT1G"));
        assert_eq!(product.footprint(), Some("SOT-23"));
    }

    #[test]
    fn accepts_empty_product_response() {
        let response: SearchResponse =
            serde_json::from_str(r#"{"SearchResults":{"NumberOfResult":0}}"#)
                .expect("empty Mouser response should parse");
        assert!(
            response
                .search_results
                .and_then(|results| results.parts)
                .is_none()
        );
    }

    #[test]
    fn rejects_other_mpn() {
        let product: Product = serde_json::from_str(
            r#"{"ManufacturerPartNumber":"BSS84LT1G","ProductAttributes":[]}"#,
        )
        .expect("product should parse");
        assert!(!product.matches_mpn("BSS84"));
    }
}
