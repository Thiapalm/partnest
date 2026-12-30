use std::{fmt::Write as _, path::Path};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{AppError, Result, catalog, digikey, farnell, mouser};

#[derive(Debug, Clone, Default)]
pub(crate) struct DistributorSettings {
    pub(crate) digikey: Option<digikey::Config>,
    pub(crate) farnell: Option<farnell::Config>,
    pub(crate) mouser: Option<mouser::Config>,
}

impl DistributorSettings {
    pub(crate) fn from_environment() -> Self {
        Self {
            digikey: digikey::Config::from_environment(),
            farnell: farnell::Config::from_environment(),
            mouser: mouser::Config::from_environment(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DistributorParameter {
    pub(crate) name: String,
    pub(crate) value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct DistributorProposal {
    pub(crate) distributor: String,
    pub(crate) mpn: String,
    pub(crate) manufacturer: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) footprint: Option<String>,
    pub(crate) datasheet_url: Option<String>,
    pub(crate) product_url: Option<String>,
    pub(crate) reference_description: Option<String>,
    pub(crate) parameters: Vec<DistributorParameter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DistributorAttemptStatus {
    Matched,
    NoMatch,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct DistributorAttempt {
    pub(crate) distributor: String,
    pub(crate) status: DistributorAttemptStatus,
    pub(crate) returned: Vec<String>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct DistributorLookup {
    pub(crate) mpn: String,
    pub(crate) matched: bool,
    pub(crate) proposal: Option<DistributorProposal>,
    pub(crate) attempts: Vec<DistributorAttempt>,
}

impl DistributorLookup {
    pub(crate) fn no_match_message(&self) -> String {
        let details = self
            .attempts
            .iter()
            .map(|attempt| match attempt.status {
                DistributorAttemptStatus::Matched => {
                    format!("{}: matched {}", attempt.distributor, self.mpn)
                }
                DistributorAttemptStatus::NoMatch => attempt.returned.first().map_or_else(
                    || format!("{}: no exact match for {}", attempt.distributor, self.mpn),
                    |returned| {
                        format!(
                            "{}: no exact match for {}; API returned {returned}",
                            attempt.distributor, self.mpn
                        )
                    },
                ),
                DistributorAttemptStatus::Error => format!(
                    "{}: {}",
                    attempt.distributor,
                    attempt.message.as_deref().unwrap_or("lookup failed")
                ),
            })
            .collect::<Vec<_>>()
            .join("; ");
        if details.is_empty() {
            format!("no exact match for {}; nothing applied", self.mpn)
        } else {
            format!("{details}; nothing applied")
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(crate) fn lookup(
    mpn: &str,
    data_dir: &Path,
    settings: &DistributorSettings,
) -> Result<DistributorLookup> {
    let searched = mpn.trim();
    if searched.is_empty() {
        return Err(AppError::InvalidArguments("MPN is required".to_owned()));
    }
    let configured = usize::from(settings.digikey.is_some())
        + usize::from(settings.farnell.is_some())
        + usize::from(settings.mouser.is_some());
    if configured == 0 {
        return Err(AppError::Operation(
            "no distributor is configured: set DIGIKEY_CLIENT_ID and DIGIKEY_CLIENT_SECRET, FARNELL_API_KEY, or MOUSER_API_KEY"
                .to_owned(),
        ));
    }

    let mut attempts = Vec::new();
    if let Some(config) = &settings.digikey {
        match digikey::search(searched, data_dir, config) {
            Ok(products) => {
                if let Some(product) = products
                    .iter()
                    .find(|product| product.matches_mpn(searched))
                {
                    let proposal = proposal_from_digikey(product, searched);
                    attempts.push(matched_attempt("Digi-Key", &proposal.mpn));
                    return Ok(DistributorLookup {
                        mpn: searched.to_owned(),
                        matched: true,
                        proposal: Some(proposal),
                        attempts,
                    });
                }
                let returned = returned_mpns(
                    products
                        .iter()
                        .filter_map(|product| product.manufacturer_product_number.as_deref()),
                );
                attempts.push(no_match_attempt("Digi-Key", searched, returned));
            }
            Err(error) => attempts.push(error_attempt("Digi-Key", &error)),
        }
    }
    if let Some(config) = &settings.farnell {
        match farnell::search(searched, config) {
            Ok(products) => {
                if let Some(product) = products
                    .iter()
                    .find(|product| product.matches_mpn(searched))
                {
                    let proposal = proposal_from_farnell(product, searched);
                    attempts.push(matched_attempt("Farnell", &proposal.mpn));
                    return Ok(DistributorLookup {
                        mpn: searched.to_owned(),
                        matched: true,
                        proposal: Some(proposal),
                        attempts,
                    });
                }
                let returned = returned_mpns(products.iter().filter_map(farnell::Product::mpn));
                attempts.push(no_match_attempt("Farnell", searched, returned));
            }
            Err(error) => attempts.push(error_attempt("Farnell", &error)),
        }
    }
    if let Some(config) = &settings.mouser {
        match mouser::search(searched, config) {
            Ok(products) => {
                if let Some(product) = products
                    .iter()
                    .find(|product| product.matches_mpn(searched))
                {
                    let proposal = proposal_from_mouser(product, searched);
                    attempts.push(matched_attempt("Mouser", &proposal.mpn));
                    return Ok(DistributorLookup {
                        mpn: searched.to_owned(),
                        matched: true,
                        proposal: Some(proposal),
                        attempts,
                    });
                }
                let returned = returned_mpns(
                    products
                        .iter()
                        .filter_map(|product| product.manufacturer_part_number.as_deref()),
                );
                attempts.push(no_match_attempt("Mouser", searched, returned));
            }
            Err(error) => attempts.push(error_attempt("Mouser", &error)),
        }
    }

    if attempts
        .iter()
        .all(|attempt| attempt.status == DistributorAttemptStatus::Error)
    {
        let message = attempts
            .iter()
            .filter_map(|attempt| attempt.message.as_deref())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(AppError::Operation(format!(
            "distributor lookup failed: {message}"
        )));
    }
    Ok(DistributorLookup {
        mpn: searched.to_owned(),
        matched: false,
        proposal: None,
        attempts,
    })
}

pub(crate) fn enrich_part(
    connection: &Connection,
    data_dir: &Path,
    identifier: &str,
    settings: &DistributorSettings,
) -> Result<String> {
    let target = catalog::part_lookup_target(connection, identifier)?;
    let mpn = target.manufacturer_part_number.trim();
    if mpn.is_empty() {
        return Err(AppError::Operation(format!(
            "part {} has no manufacturer part number",
            target.part_number
        )));
    }
    let lookup = lookup(mpn, data_dir, settings)?;
    let Some(proposal) = lookup.proposal.as_ref() else {
        return Err(AppError::Operation(lookup.no_match_message()));
    };
    apply_proposal(connection, &target.part_number, proposal)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn proposal_from_enrich_fields(
    mpn: Option<String>,
    distributor: Option<String>,
    manufacturer: Option<String>,
    description: Option<String>,
    category: Option<String>,
    footprint: Option<String>,
    datasheet_url: Option<String>,
    product_url: Option<String>,
    reference_description: Option<String>,
    parameters: Vec<DistributorParameter>,
) -> DistributorProposal {
    DistributorProposal {
        distributor: trimmed_text(distributor).unwrap_or_default(),
        mpn: trimmed_text(mpn).unwrap_or_default(),
        manufacturer: trimmed_text(manufacturer),
        description: trimmed_text(description),
        category: trimmed_text(category),
        footprint: trimmed_text(footprint),
        datasheet_url: trimmed_text(datasheet_url),
        product_url: trimmed_text(product_url),
        reference_description: trimmed_text(reference_description),
        parameters,
    }
}

fn trimmed_text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub(crate) fn apply_proposal(
    connection: &Connection,
    part_identifier: &str,
    proposal: &DistributorProposal,
) -> Result<String> {
    let part_id = catalog::find_part_id(connection, part_identifier)?;
    let (part_number, current_mpn): (String, String) = connection
        .query_row(
            "SELECT part_number, manufacturer_part_number FROM parts WHERE id = ?1",
            params![part_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|error| AppError::Operation(error.to_string()))?;
    let manufacturer = trimmed(proposal.manufacturer.as_deref());
    let description = trimmed(proposal.description.as_deref());
    let category = trimmed(proposal.category.as_deref());
    let footprint = trimmed(proposal.footprint.as_deref());
    if manufacturer.is_some() || description.is_some() || category.is_some() || footprint.is_some()
    {
        catalog::update_part(
            connection,
            &catalog::PartUpdateInput {
                identifier: part_number.clone(),
                part_number: None,
                company_part_number: None,
                manufacturer,
                manufacturer_part_number: None,
                description,
                category,
                value: None,
                unit: None,
                footprint,
                symbol: None,
                currency: None,
            },
        )?;
    }
    for parameter in &proposal.parameters {
        upsert_parameter(connection, &part_number, parameter)?;
    }
    apply_reference(connection, &part_number, &current_mpn, proposal)?;
    let source = trimmed(Some(&proposal.distributor)).unwrap_or_else(|| "distributor".to_owned());
    let matched_mpn = trimmed(Some(&proposal.mpn)).unwrap_or(current_mpn);
    Ok(format!(
        "Enriched part {part_number} from {source} ({matched_mpn})"
    ))
}

pub(crate) fn format_lookup(lookup: &DistributorLookup) -> String {
    let mut output = String::new();
    if let Some(proposal) = &lookup.proposal {
        let _ = writeln!(output, "matched=yes");
        let _ = writeln!(output, "distributor={}", proposal.distributor);
        let _ = writeln!(output, "mpn={}", proposal.mpn);
        let _ = writeln!(
            output,
            "manufacturer={}",
            proposal.manufacturer.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "description={}",
            proposal.description.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "category={}",
            proposal.category.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "footprint={}",
            proposal.footprint.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "datasheet_url={}",
            proposal.datasheet_url.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "product_url={}",
            proposal.product_url.as_deref().unwrap_or("")
        );
        let _ = writeln!(
            output,
            "reference_description={}",
            proposal.reference_description.as_deref().unwrap_or("")
        );
        output.push_str("parameters\n");
        if proposal.parameters.is_empty() {
            output.push('-');
        } else {
            let lines = proposal
                .parameters
                .iter()
                .map(|parameter| format!("{}={}", parameter.name, parameter.value))
                .collect::<Vec<_>>();
            output.push_str(&lines.join("\n"));
        }
    } else {
        let _ = writeln!(output, "matched=no");
        let _ = writeln!(output, "mpn={}", lookup.mpn);
        output.push_str(&lookup.no_match_message());
        for (index, attempt) in lookup.attempts.iter().enumerate() {
            let _ = writeln!(
                output,
                "\nattempt.{index}.distributor={}",
                attempt.distributor
            );
            let status = match attempt.status {
                DistributorAttemptStatus::Matched => "matched",
                DistributorAttemptStatus::NoMatch => "no_match",
                DistributorAttemptStatus::Error => "error",
            };
            let _ = writeln!(output, "attempt.{index}.status={status}");
            if !attempt.returned.is_empty() {
                let _ = writeln!(
                    output,
                    "attempt.{index}.returned={}",
                    attempt.returned.join(",")
                );
            }
            if let Some(message) = attempt.message.as_deref() {
                let _ = writeln!(output, "attempt.{index}.message={message}");
            }
        }
    }
    output.trim_end().to_owned()
}

fn proposal_from_digikey(product: &digikey::Product, searched: &str) -> DistributorProposal {
    let parameters = product
        .parameters
        .as_ref()
        .into_iter()
        .flatten()
        .filter_map(|parameter| {
            Some(DistributorParameter {
                name: trimmed(parameter.parameter_text.as_deref())?,
                value: trimmed(parameter.value_text.as_deref())?,
            })
        })
        .collect();
    let footprint = product
        .parameters
        .as_ref()
        .and_then(|parameters| {
            parameters.iter().find(|parameter| {
                parameter
                    .parameter_text
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case("Package / Case"))
            })
        })
        .and_then(|parameter| trimmed(parameter.value_text.as_deref()));
    DistributorProposal {
        distributor: "Digi-Key".to_owned(),
        mpn: trimmed(product.manufacturer_product_number.as_deref())
            .unwrap_or_else(|| searched.to_owned()),
        manufacturer: trimmed(
            product
                .manufacturer
                .as_ref()
                .and_then(|manufacturer| manufacturer.name.as_deref()),
        ),
        description: trimmed(
            product
                .description
                .as_ref()
                .and_then(digikey::ProductDescription::text),
        ),
        category: trimmed(
            product
                .category
                .as_ref()
                .and_then(|category| category.name.as_deref()),
        ),
        footprint,
        datasheet_url: trimmed(product.datasheet_url.as_deref()),
        product_url: trimmed(product.url.as_deref()),
        reference_description: trimmed(product.detailed_description.as_deref()),
        parameters,
    }
}

fn proposal_from_farnell(product: &farnell::Product, searched: &str) -> DistributorProposal {
    let parameters = product
        .attributes
        .as_ref()
        .into_iter()
        .flatten()
        .filter_map(|attribute| {
            Some(DistributorParameter {
                name: trimmed(Some(&attribute.attribute_label))?,
                value: trimmed(Some(&attribute.attribute_value))?,
            })
        })
        .collect();
    let datasheet = product
        .datasheets
        .as_ref()
        .and_then(|datasheets| datasheets.first());
    DistributorProposal {
        distributor: "Farnell".to_owned(),
        mpn: trimmed(product.mpn()).unwrap_or_else(|| searched.to_owned()),
        manufacturer: trimmed(product.brand_name.as_deref()),
        description: trimmed(product.display_name.as_deref()),
        category: None,
        footprint: trimmed(product.footprint()),
        datasheet_url: datasheet.and_then(|datasheet| trimmed(Some(&datasheet.url))),
        product_url: None,
        reference_description: datasheet
            .and_then(|datasheet| trimmed(datasheet.description.as_deref())),
        parameters,
    }
}

fn proposal_from_mouser(product: &mouser::Product, searched: &str) -> DistributorProposal {
    let parameters = product
        .attributes
        .as_ref()
        .into_iter()
        .flatten()
        .filter_map(|attribute| {
            Some(DistributorParameter {
                name: trimmed(attribute.attribute_name.as_deref())?,
                value: trimmed(attribute.attribute_value.as_deref())?,
            })
        })
        .collect();
    DistributorProposal {
        distributor: "Mouser".to_owned(),
        mpn: trimmed(product.manufacturer_part_number.as_deref())
            .unwrap_or_else(|| searched.to_owned()),
        manufacturer: trimmed(product.manufacturer.as_deref()),
        description: trimmed(product.description.as_deref()),
        category: trimmed(product.category.as_deref()),
        footprint: trimmed(product.footprint()),
        datasheet_url: trimmed(product.data_sheet_url.as_deref()),
        product_url: trimmed(product.detail_url.as_deref()),
        reference_description: None,
        parameters,
    }
}

fn matched_attempt(distributor: &str, mpn: &str) -> DistributorAttempt {
    DistributorAttempt {
        distributor: distributor.to_owned(),
        status: DistributorAttemptStatus::Matched,
        returned: vec![mpn.to_owned()],
        message: None,
    }
}

fn no_match_attempt(distributor: &str, mpn: &str, returned: Vec<String>) -> DistributorAttempt {
    DistributorAttempt {
        distributor: distributor.to_owned(),
        status: DistributorAttemptStatus::NoMatch,
        returned,
        message: Some(format!("no exact match for {mpn}")),
    }
}

fn error_attempt(distributor: &str, error: &AppError) -> DistributorAttempt {
    DistributorAttempt {
        distributor: distributor.to_owned(),
        status: DistributorAttemptStatus::Error,
        returned: Vec::new(),
        message: Some(error.to_string()),
    }
}

fn returned_mpns<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut returned = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || returned
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
            || returned.len() >= 5
        {
            continue;
        }
        returned.push(value.to_owned());
    }
    returned
}

fn upsert_parameter(
    connection: &Connection,
    part_identifier: &str,
    parameter: &DistributorParameter,
) -> Result<()> {
    let name = parameter.name.trim();
    let value = parameter.value.trim();
    if name.is_empty() || value.is_empty() {
        return Ok(());
    }
    let part_id = catalog::find_part_id(connection, part_identifier)?;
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
            connection,
            &catalog::ParameterUpdateInput {
                id,
                part_identifier: part_identifier.to_owned(),
                name: name.to_owned(),
                value: value.to_owned(),
                unit: (!unit.is_empty()).then_some(unit),
                tolerance: (!tolerance.is_empty()).then_some(tolerance),
            },
        )?;
    } else {
        catalog::add_parameter(
            connection,
            &catalog::ParameterInput {
                part_identifier: part_identifier.to_owned(),
                name: name.to_owned(),
                value: value.to_owned(),
                unit: None,
                tolerance: None,
            },
        )?;
    }
    Ok(())
}

fn apply_reference(
    connection: &Connection,
    part_identifier: &str,
    current_mpn: &str,
    proposal: &DistributorProposal,
) -> Result<()> {
    let matched_mpn = trimmed(Some(&proposal.mpn)).unwrap_or_else(|| current_mpn.to_owned());
    let (reference_type, url, generated_title) =
        if let Some(url) = trimmed(proposal.datasheet_url.as_deref()) {
            ("datasheet", url, format!("{matched_mpn} datasheet"))
        } else if let Some(url) = trimmed(proposal.product_url.as_deref()) {
            ("product", url, format!("{matched_mpn} product page"))
        } else {
            return Ok(());
        };
    let part_id = catalog::find_part_id(connection, part_identifier)?;
    let existing = connection
        .query_row(
            "SELECT cr.id, cr.title, cr.local_path, cr.description
             FROM catalog_references cr
             JOIN part_references pr ON pr.reference_id = cr.id
             WHERE pr.part_id = ?1
               AND LOWER(TRIM(cr.reference_type)) = ?2
             ORDER BY cr.id
             LIMIT 1",
            params![part_id, reference_type],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|error| AppError::Operation(error.to_string()))?;
    if let Some((id, existing_title, local_path, description)) = existing {
        let title = if existing_title.trim().is_empty() {
            generated_title
        } else {
            existing_title
        };
        let description = trimmed(description.as_deref())
            .or_else(|| trimmed(proposal.reference_description.as_deref()));
        catalog::update_reference(
            connection,
            &catalog::ReferenceUpdateInput {
                id,
                part_identifier: part_identifier.to_owned(),
                reference_type: reference_type.to_owned(),
                title,
                url: Some(url),
                local_path: trimmed(local_path.as_deref()),
                description,
            },
        )?;
    } else {
        catalog::add_reference(
            connection,
            &catalog::ReferenceInput {
                part_identifier: part_identifier.to_owned(),
                reference_type: reference_type.to_owned(),
                title: generated_title,
                url: Some(url),
                local_path: None,
                description: trimmed(proposal.reference_description.as_deref()),
            },
        )?;
    }
    Ok(())
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::Arc,
        thread,
    };

    pub(crate) struct FakeDistributorServer {
        pub(crate) base_url: String,
    }

    impl FakeDistributorServer {
        pub(crate) fn start<F>(handler: F) -> Self
        where
            F: Fn(&str, &str) -> (u16, String) + Send + Sync + 'static,
        {
            let listener =
                TcpListener::bind(("127.0.0.1", 0)).expect("fake distributor listener should bind");
            let address = listener
                .local_addr()
                .expect("fake distributor address should exist");
            let handler = Arc::new(handler);
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else {
                        continue;
                    };
                    let Some((path, body)) = read_request(&mut stream) else {
                        continue;
                    };
                    let (status, response_body) = handler(&path, &body);
                    let reason = if status == 200 { "OK" } else { "Error" };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                        response_body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
            });
            Self {
                base_url: format!("http://{address}"),
            }
        }
    }

    fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 1024];
        loop {
            let read = stream.read(&mut chunk).ok()?;
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            let Some(position) = find_bytes(&buffer, b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&buffer[..position]).into_owned();
            let content_length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let body_start = position + 4;
            while buffer.len() < body_start + content_length {
                let read = stream.read(&mut chunk).ok()?;
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            let path = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_owned();
            let body_end = (body_start + content_length).min(buffer.len());
            let body = String::from_utf8_lossy(&buffer[body_start..body_end]).into_owned();
            return Some((path, body));
        }
        None
    }

    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };

    use rusqlite::{Connection, params};

    use super::{
        DistributorParameter, DistributorProposal, DistributorSettings, apply_proposal,
        format_lookup, lookup,
    };
    use crate::{
        catalog, digikey, distributors::test_support::FakeDistributorServer, farnell, mouser,
    };

    const DIGIKEY_RESPONSE: &str = r#"{
        "ExactMatches": [{
            "ManufacturerProductNumber": "LM7805",
            "Description": {"ProductDescription": "Linear regulator"},
            "DetailedDescription": "Detailed regulator",
            "Manufacturer": {"Name": "Texas Instruments"},
            "Category": {"Name": "PMIC"},
            "Parameters": [
                {"ParameterText": "Package / Case", "ValueText": "TO-220-3"},
                {"ParameterText": "Output Voltage", "ValueText": "5 V"}
            ],
            "DatasheetUrl": "https://example.com/lm7805.pdf",
            "ProductUrl": "https://example.com/product"
        }]
    }"#;

    const FARNELL_RESPONSE: &str = r#"{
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

    const FARNELL_OTHER_RESPONSE: &str = r#"{
        "manufacturerPartNumberSearchReturn": {
            "products": [{
                "manufacturerPartNumber": "OTHER-PART",
                "displayName": "Other regulator",
                "brandName": "Acme"
            }]
        }
    }"#;

    const MOUSER_RESPONSE: &str = r#"{
        "SearchResults": {
            "Parts": [{
                "ManufacturerPartNumber": "LM7805",
                "Manufacturer": "Texas Instruments",
                "Description": "Mouser regulator",
                "Category": "PMIC",
                "DataSheetUrl": "https://example.com/mouser.pdf",
                "ProductDetailUrl": "https://example.com/mouser-product",
                "ProductAttributes": [
                    {"AttributeName": "Package / Case", "AttributeValue": "TO-220"},
                    {"AttributeName": "Output Voltage", "AttributeValue": "5 V"}
                ]
            }]
        }
    }"#;

    fn temporary_directory() -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be valid")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("partnest-distributor-test-{suffix}"));
        fs::create_dir_all(&directory).expect("temporary directory should be created");
        directory
    }

    fn farnell_settings(api_url: String) -> DistributorSettings {
        DistributorSettings {
            digikey: None,
            farnell: Some(farnell::Config {
                api_key: "test-key".to_owned(),
                store_id: "pt.farnell.com".to_owned(),
                api_url,
            }),
            mouser: None,
        }
    }

    fn write_digikey_token(data_dir: &Path) {
        fs::write(
            data_dir.join("digikey-oauth-sandbox.json"),
            r#"{"access_token":"test-token","refresh_token":null,"expires_at":18446744073709551615}"#,
        )
        .expect("Digi-Key token should be written");
    }

    #[test]
    fn looks_up_digikey_with_exact_match() {
        let data_dir = temporary_directory();
        write_digikey_token(&data_dir);
        let server = FakeDistributorServer::start(|path, _| {
            assert!(path.starts_with("/products/v4/search/keyword"));
            (200, DIGIKEY_RESPONSE.to_owned())
        });
        let settings = DistributorSettings {
            digikey: Some(digikey::Config {
                client_id: "client".to_owned(),
                client_secret: "secret".to_owned(),
                api_base: server.base_url.clone(),
            }),
            farnell: None,
            mouser: None,
        };

        let result =
            lookup("LM7805", &data_dir, &settings).expect("Digi-Key lookup should succeed");

        assert!(result.matched);
        let proposal = result.proposal.expect("proposal should be present");
        assert_eq!(proposal.distributor, "Digi-Key");
        assert_eq!(proposal.mpn, "LM7805");
        assert_eq!(proposal.manufacturer.as_deref(), Some("Texas Instruments"));
        assert_eq!(proposal.description.as_deref(), Some("Linear regulator"));
        assert_eq!(proposal.category.as_deref(), Some("PMIC"));
        assert_eq!(proposal.footprint.as_deref(), Some("TO-220-3"));
        assert_eq!(
            proposal.datasheet_url.as_deref(),
            Some("https://example.com/lm7805.pdf")
        );
        assert_eq!(
            proposal.reference_description.as_deref(),
            Some("Detailed regulator")
        );
        assert_eq!(proposal.parameters.len(), 2);
        assert_eq!(result.attempts.len(), 1);
        assert_eq!(
            result.attempts[0].status,
            super::DistributorAttemptStatus::Matched
        );
        fs::remove_dir_all(data_dir).expect("temporary directory should be removed");
    }

    #[test]
    fn looks_up_farnell_with_exact_match() {
        let data_dir = temporary_directory();
        let server = FakeDistributorServer::start(|path, _| {
            assert!(path.contains("manuPartNum%3ALM7805") || path.contains("manuPartNum:LM7805"));
            (200, FARNELL_RESPONSE.to_owned())
        });
        let settings = farnell_settings(format!("{}/catalog/products", server.base_url));

        let result = lookup("LM7805", &data_dir, &settings).expect("Farnell lookup should succeed");

        assert!(result.matched);
        let proposal = result.proposal.expect("proposal should be present");
        assert_eq!(proposal.distributor, "Farnell");
        assert_eq!(proposal.mpn, "LM7805");
        assert_eq!(proposal.manufacturer.as_deref(), Some("Texas Instruments"));
        assert_eq!(proposal.description.as_deref(), Some("Linear regulator"));
        assert_eq!(proposal.footprint.as_deref(), Some("TO-220-3"));
        assert_eq!(
            proposal.datasheet_url.as_deref(),
            Some("https://example.com/lm7805.pdf")
        );
        assert_eq!(proposal.parameters.len(), 2);
    }

    #[test]
    fn skips_provider_errors_and_falls_back_to_mouser() {
        let data_dir = temporary_directory();
        let server = FakeDistributorServer::start(|path, _| {
            if path.starts_with("/farnell") {
                (500, r#"{"error":"upstream failure"}"#.to_owned())
            } else {
                (200, MOUSER_RESPONSE.to_owned())
            }
        });
        let settings = DistributorSettings {
            digikey: None,
            farnell: Some(farnell::Config {
                api_key: "test-key".to_owned(),
                store_id: "pt.farnell.com".to_owned(),
                api_url: format!("{}/farnell", server.base_url),
            }),
            mouser: Some(mouser::Config {
                api_key: "test-key".to_owned(),
                api_url: format!("{}/mouser", server.base_url),
            }),
        };

        let result =
            lookup("LM7805", &data_dir, &settings).expect("fallback lookup should succeed");

        assert!(result.matched);
        let proposal = result.proposal.expect("proposal should be present");
        assert_eq!(proposal.distributor, "Mouser");
        assert_eq!(proposal.manufacturer.as_deref(), Some("Texas Instruments"));
        assert_eq!(proposal.description.as_deref(), Some("Mouser regulator"));
        assert_eq!(proposal.category.as_deref(), Some("PMIC"));
        assert_eq!(proposal.footprint.as_deref(), Some("TO-220"));
        assert_eq!(proposal.parameters.len(), 2);
        assert_eq!(result.attempts.len(), 2);
        assert_eq!(
            result.attempts[0].status,
            super::DistributorAttemptStatus::Error
        );
        assert_eq!(
            result.attempts[1].status,
            super::DistributorAttemptStatus::Matched
        );
    }

    #[test]
    fn reports_no_match_without_applying_anything() {
        let data_dir = temporary_directory();
        let server = FakeDistributorServer::start(|_, _| (200, FARNELL_OTHER_RESPONSE.to_owned()));
        let settings = farnell_settings(format!("{}/catalog/products", server.base_url));

        let result =
            lookup("LM7805", &data_dir, &settings).expect("no-match lookup should succeed");

        assert!(!result.matched);
        assert!(result.proposal.is_none());
        assert_eq!(result.attempts.len(), 1);
        assert_eq!(
            result.attempts[0].status,
            super::DistributorAttemptStatus::NoMatch
        );
        assert_eq!(result.attempts[0].returned, vec!["OTHER-PART".to_owned()]);
        let message = result.no_match_message();
        assert!(message.contains("Farnell: no exact match for LM7805; API returned OTHER-PART"));
        assert!(message.contains("nothing applied"));
        let formatted = format_lookup(&result);
        assert!(formatted.contains("matched=no"));
        assert!(formatted.contains("attempt.0.returned=OTHER-PART"));
    }

    #[test]
    fn returns_error_when_all_configured_providers_fail() {
        let data_dir = temporary_directory();
        let server = FakeDistributorServer::start(|_, _| (500, "{\"error\":\"down\"}".to_owned()));
        let settings = farnell_settings(format!("{}/catalog/products", server.base_url));

        let error = lookup("LM7805", &data_dir, &settings)
            .expect_err("lookup should report provider errors");

        let message = error.to_string();
        assert!(message.contains("distributor lookup failed"));
        assert!(message.contains("Farnell product search failed (500"));
    }

    #[test]
    fn rejects_empty_mpn_and_missing_configuration() {
        let data_dir = temporary_directory();
        let settings = DistributorSettings::default();

        let error = lookup("   ", &data_dir, &settings).expect_err("empty MPN should be rejected");
        assert!(error.to_string().contains("MPN is required"));
        let error =
            lookup("LM7805", &data_dir, &settings).expect_err("missing configuration should fail");
        let message = error.to_string();
        assert!(message.contains("no distributor is configured"));
        assert!(message.contains("DIGIKEY_CLIENT_ID"));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn applies_proposal_preserving_existing_parameter_metadata_and_reference_path() {
        let connection = Connection::open_in_memory().expect("database should open");
        catalog::apply_migration(&connection).expect("catalog schema should exist");
        catalog::add_part(
            &connection,
            &catalog::PartInput {
                part_number: "PART-0001".to_owned(),
                company_part_number: "CMP-0001".to_owned(),
                manufacturer: "Old manufacturer".to_owned(),
                manufacturer_part_number: "LM7805".to_owned(),
                description: "Old description".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: Some("OLD".to_owned()),
                symbol: None,
            },
        )
        .expect("part should be created");
        catalog::add_parameter(
            &connection,
            &catalog::ParameterInput {
                part_identifier: "PART-0001".to_owned(),
                name: "Package".to_owned(),
                value: "OLD".to_owned(),
                unit: Some("each".to_owned()),
                tolerance: Some("1%".to_owned()),
            },
        )
        .expect("parameter should be created");
        catalog::add_reference(
            &connection,
            &catalog::ReferenceInput {
                part_identifier: "PART-0001".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "Existing datasheet".to_owned(),
                url: Some("https://example.com/old.pdf".to_owned()),
                local_path: Some("/local/datasheet.pdf".to_owned()),
                description: None,
            },
        )
        .expect("reference should be created");

        let message = apply_proposal(
            &connection,
            "PART-0001",
            &DistributorProposal {
                distributor: "TestDist".to_owned(),
                mpn: "LM7805".to_owned(),
                manufacturer: Some("Texas Instruments".to_owned()),
                description: Some("New description".to_owned()),
                category: Some("PMIC".to_owned()),
                footprint: Some("TO-220".to_owned()),
                datasheet_url: Some("https://example.com/new.pdf".to_owned()),
                product_url: None,
                reference_description: Some("New datasheet description".to_owned()),
                parameters: vec![
                    DistributorParameter {
                        name: "Package".to_owned(),
                        value: "NEW".to_owned(),
                    },
                    DistributorParameter {
                        name: "Output Voltage".to_owned(),
                        value: "5 V".to_owned(),
                    },
                ],
            },
        )
        .expect("proposal should apply");

        assert_eq!(message, "Enriched part PART-0001 from TestDist (LM7805)");
        let (manufacturer, description, mpn, footprint): (String, String, String, String) =
            connection
                .query_row(
                    "SELECT m.name, p.description, p.manufacturer_part_number,
                            COALESCE(p.footprint, '')
                     FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
                     WHERE p.part_number = 'PART-0001'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .expect("part should be readable");
        assert_eq!(manufacturer, "Texas Instruments");
        assert_eq!(description, "New description");
        assert_eq!(mpn, "LM7805");
        assert_eq!(footprint, "TO-220");
        let (unit, tolerance): (String, String) = connection
            .query_row(
                "SELECT COALESCE(unit, ''), COALESCE(tolerance, '')
                 FROM part_parameters
                 WHERE name = 'Package' AND value = 'NEW'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("updated parameter should exist");
        assert_eq!(unit, "each");
        assert_eq!(tolerance, "1%");
        let parameter_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM part_parameters
                 WHERE name IN ('Package', 'Output Voltage')",
                [],
                |row| row.get(0),
            )
            .expect("parameters should be counted");
        assert_eq!(parameter_count, 2);
        let (title, url, local_path, description): (String, String, String, String) = connection
            .query_row(
                "SELECT title, COALESCE(url, ''), COALESCE(local_path, ''),
                        COALESCE(description, '')
                 FROM catalog_references",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("reference should exist");
        assert_eq!(title, "Existing datasheet");
        assert_eq!(url, "https://example.com/new.pdf");
        assert_eq!(local_path, "/local/datasheet.pdf");
        assert_eq!(description, "New datasheet description");
        let reference_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM catalog_references", [], |row| {
                row.get(0)
            })
            .expect("references should be counted");
        assert_eq!(reference_count, 1);
    }

    #[test]
    fn format_lookup_renders_matched_proposal() {
        let result = super::DistributorLookup {
            mpn: "LM7805".to_owned(),
            matched: true,
            proposal: Some(DistributorProposal {
                distributor: "Farnell".to_owned(),
                mpn: "LM7805".to_owned(),
                manufacturer: Some("Texas Instruments".to_owned()),
                description: Some("Linear regulator".to_owned()),
                category: None,
                footprint: Some("TO-220".to_owned()),
                datasheet_url: Some("https://example.com/lm7805.pdf".to_owned()),
                product_url: None,
                reference_description: None,
                parameters: vec![DistributorParameter {
                    name: "Output Voltage".to_owned(),
                    value: "5 V".to_owned(),
                }],
            }),
            attempts: Vec::new(),
        };
        let formatted = format_lookup(&result);
        assert!(formatted.contains("matched=yes"));
        assert!(formatted.contains("distributor=Farnell"));
        assert!(formatted.contains("manufacturer=Texas Instruments"));
        assert!(formatted.contains("parameters\nOutput Voltage=5 V"));
    }

    #[test]
    fn applies_proposal_to_parameter_selection_without_row_dependency() {
        let connection = Connection::open_in_memory().expect("database should open");
        catalog::apply_migration(&connection).expect("catalog schema should exist");
        catalog::add_part(
            &connection,
            &catalog::PartInput {
                part_number: "PART-0002".to_owned(),
                company_part_number: "CMP-0002".to_owned(),
                manufacturer: "Acme".to_owned(),
                manufacturer_part_number: "LM317".to_owned(),
                description: "Old".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("part should be created");
        let message = apply_proposal(
            &connection,
            "CMP-0002",
            &DistributorProposal {
                distributor: "Farnell".to_owned(),
                mpn: "LM317".to_owned(),
                manufacturer: None,
                description: Some("Adjusted regulator".to_owned()),
                category: Some("regulator".to_owned()),
                footprint: None,
                datasheet_url: None,
                product_url: Some("https://example.com/product".to_owned()),
                reference_description: None,
                parameters: Vec::new(),
            },
        )
        .expect("proposal should apply through company identifier");
        assert_eq!(message, "Enriched part PART-0002 from Farnell (LM317)");
        let reference_type: String = connection
            .query_row("SELECT reference_type FROM catalog_references", [], |row| {
                row.get(0)
            })
            .expect("product reference should exist");
        assert_eq!(reference_type, "product");
        let old_description: String = connection
            .query_row(
                "SELECT description FROM parts WHERE id = ?1",
                params!["1"],
                |row| row.get(0),
            )
            .expect("part should be readable");
        assert_eq!(old_description, "Adjusted regulator");
    }
}
