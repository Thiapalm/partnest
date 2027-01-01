use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    path::{Path, PathBuf},
};

use csv::StringRecord;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{AppError, Result};

type ReferenceBundle = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
type ParameterBundle = (String, String, Option<String>, Option<String>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartInput {
    pub(crate) part_number: String,
    pub(crate) company_part_number: String,
    pub(crate) manufacturer: String,
    pub(crate) manufacturer_part_number: String,
    pub(crate) description: String,
    pub(crate) category: Option<String>,
    pub(crate) value: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) footprint: Option<String>,
    pub(crate) symbol: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartImportInput {
    pub(crate) file: PathBuf,
}

pub(crate) fn update_alias(connection: &Connection, input: &AliasUpdateInput) -> Result<String> {
    let part_id = find_part_id(connection, &input.part_identifier)?;
    let updated = connection
        .execute(
            "UPDATE part_aliases SET value = ltrim(?1), kind = ltrim(?2)
             WHERE id = ?3 AND part_id = ?4",
            params![input.value, input.kind, input.id, part_id],
        )
        .map_err(operation_error)?;
    if updated == 0 {
        return Err(AppError::Operation(format!(
            "alias not found: {}",
            input.id
        )));
    }
    Ok(format!("Updated alias {}", input.id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartBundleInput {
    pub(crate) part: PartInput,
    pub(crate) currency: Option<String>,
    pub(crate) alias: Option<(String, String)>,
    pub(crate) reference: Option<ReferenceBundle>,
    pub(crate) parameter: Option<ParameterBundle>,
    pub(crate) tag: Option<String>,
}

pub(crate) fn update_parameter(
    connection: &Connection,
    input: &ParameterUpdateInput,
) -> Result<String> {
    let part_id = find_part_id(connection, &input.part_identifier)?;
    let updated = connection
        .execute(
            "UPDATE part_parameters
             SET name = ltrim(?1), value = ltrim(?2), unit = ltrim(?3),
                 tolerance = ltrim(?4)
             WHERE id = ?5 AND part_id = ?6",
            params![
                input.name,
                input.value,
                input.unit,
                input.tolerance,
                input.id,
                part_id
            ],
        )
        .map_err(operation_error)?;
    if updated == 0 {
        return Err(AppError::Operation(format!(
            "parameter not found: {}",
            input.id
        )));
    }
    Ok(format!("Updated parameter {}", input.id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartLookupTarget {
    pub(crate) part_number: String,
    pub(crate) manufacturer_part_number: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartUpdateInput {
    pub(crate) identifier: String,
    pub(crate) part_number: Option<String>,
    pub(crate) company_part_number: Option<String>,
    pub(crate) manufacturer: Option<String>,
    pub(crate) manufacturer_part_number: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) value: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) footprint: Option<String>,
    pub(crate) symbol: Option<String>,
    pub(crate) currency: Option<String>,
}

pub(crate) fn update_tag(
    connection: &Connection,
    part_identifier: &str,
    old_tag: &str,
    tag: &str,
) -> Result<String> {
    let part_id = find_part_id(connection, part_identifier)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM part_tags WHERE part_id = ?1 AND tag = ?2",
            params![part_id, old_tag],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO part_tags (part_id, tag) VALUES (?1, ltrim(?2))",
            params![part_id, tag],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Updated tag for {part_identifier}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SearchField {
    Text,
    PartNumber,
    CompanyPartNumber,
    ManufacturerPartNumber,
    Tag,
    Parameter { name: String, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SearchQuery {
    pub(crate) field: SearchField,
    pub(crate) value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReferenceInput {
    pub(crate) part_identifier: String,
    pub(crate) reference_type: String,
    pub(crate) title: String,
    pub(crate) url: Option<String>,
    pub(crate) local_path: Option<String>,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReferenceUpdateInput {
    pub(crate) id: i64,
    pub(crate) part_identifier: String,
    pub(crate) reference_type: String,
    pub(crate) title: String,
    pub(crate) url: Option<String>,
    pub(crate) local_path: Option<String>,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasInput {
    pub(crate) part_identifier: String,
    pub(crate) value: String,
    pub(crate) kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParameterInput {
    pub(crate) part_identifier: String,
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) unit: Option<String>,
    pub(crate) tolerance: Option<String>,
}

pub(crate) fn apply_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            CREATE TABLE IF NOT EXISTS manufacturers (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS parts (
                id INTEGER PRIMARY KEY,
                part_number TEXT NOT NULL UNIQUE,
                company_part_number TEXT NOT NULL UNIQUE,
                manufacturer_id INTEGER NOT NULL REFERENCES manufacturers(id),
                manufacturer_part_number TEXT NOT NULL,
                description TEXT NOT NULL,
                category TEXT,
                value TEXT,
                unit TEXT,
                currency TEXT NOT NULL DEFAULT 'BRL',
                footprint TEXT,
                symbol TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                UNIQUE (manufacturer_id, manufacturer_part_number)
            );

            CREATE TABLE IF NOT EXISTS part_aliases (
                id INTEGER PRIMARY KEY,
                part_id INTEGER NOT NULL REFERENCES parts(id) ON DELETE CASCADE,
                value TEXT NOT NULL,
                kind TEXT NOT NULL,
                UNIQUE (part_id, value, kind)
            );

            CREATE TABLE IF NOT EXISTS part_tags (
                part_id INTEGER NOT NULL REFERENCES parts(id) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                PRIMARY KEY (part_id, tag)
            );

            CREATE TABLE IF NOT EXISTS part_parameters (
                id INTEGER PRIMARY KEY,
                part_id INTEGER NOT NULL REFERENCES parts(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                value TEXT NOT NULL,
                unit TEXT,
                tolerance TEXT,
                UNIQUE (part_id, name)
            );

            CREATE TABLE IF NOT EXISTS catalog_references (
                id INTEGER PRIMARY KEY,
                reference_type TEXT NOT NULL,
                title TEXT NOT NULL,
                url TEXT,
                local_path TEXT,
                description TEXT,
                source TEXT,
                accessed_at TEXT,
                status TEXT NOT NULL DEFAULT 'available',
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                CHECK (url IS NOT NULL OR local_path IS NOT NULL)
            );

            CREATE TABLE IF NOT EXISTS part_references (
                part_id INTEGER NOT NULL REFERENCES parts(id) ON DELETE CASCADE,
                reference_id INTEGER NOT NULL REFERENCES catalog_references(id) ON DELETE CASCADE,
                PRIMARY KEY (part_id, reference_id)
            );

            CREATE INDEX IF NOT EXISTS idx_parts_description ON parts(description);
            CREATE INDEX IF NOT EXISTS idx_parts_mpn ON parts(manufacturer_part_number);
            CREATE INDEX IF NOT EXISTS idx_part_aliases_value ON part_aliases(value);
            CREATE INDEX IF NOT EXISTS idx_part_parameters_name_value
                ON part_parameters(name, value);
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn apply_currency_migration(connection: &Connection) -> Result<()> {
    let has_currency: bool = connection
        .query_row(
            "SELECT EXISTS(
               SELECT 1 FROM pragma_table_info('parts') WHERE name = 'currency'
             )",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if has_currency {
        return Ok(());
    }
    connection
        .execute(
            "ALTER TABLE parts ADD COLUMN currency TEXT NOT NULL DEFAULT 'BRL'",
            [],
        )
        .map(|_| ())
        .map_err(operation_error)
}

pub(crate) fn apply_footprint_migration(connection: &Connection) -> Result<()> {
    let has_footprint: bool = connection
        .query_row(
            "SELECT EXISTS(
               SELECT 1 FROM pragma_table_info('parts') WHERE name = 'footprint'
             )",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if has_footprint {
        return Ok(());
    }
    connection
        .execute("ALTER TABLE parts ADD COLUMN footprint TEXT", [])
        .map(|_| ())
        .map_err(operation_error)
}

pub(crate) fn apply_text_normalization_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            UPDATE manufacturers SET name = ltrim(name);
            UPDATE parts SET
                part_number = ltrim(part_number),
                company_part_number = ltrim(company_part_number),
                manufacturer_part_number = ltrim(manufacturer_part_number),
                description = ltrim(description),
                category = ltrim(category),
                value = ltrim(value),
                unit = ltrim(unit),
                footprint = ltrim(footprint),
                symbol = ltrim(symbol),
                currency = ltrim(currency);
            UPDATE part_aliases SET value = ltrim(value), kind = ltrim(kind);
            UPDATE part_tags SET tag = ltrim(tag);
            UPDATE part_parameters SET
                name = ltrim(name),
                value = ltrim(value),
                unit = ltrim(unit),
                tolerance = ltrim(tolerance);
            UPDATE catalog_references SET
                reference_type = ltrim(reference_type),
                title = ltrim(title),
                url = ltrim(url),
                local_path = ltrim(local_path),
                description = ltrim(description);
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn add_part(connection: &Connection, input: &PartInput) -> Result<String> {
    add_part_bundle(
        connection,
        &PartBundleInput {
            part: input.clone(),
            alias: None,
            currency: None,
            reference: None,
            parameter: None,
            tag: None,
        },
    )
}

pub(crate) fn add_part_bundle(connection: &Connection, input: &PartBundleInput) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let result = add_part_bundle_transaction(&transaction, input)?;
    transaction.commit().map_err(operation_error)?;
    Ok(result)
}

fn add_part_bundle_transaction(
    transaction: &rusqlite::Transaction<'_>,
    input: &PartBundleInput,
) -> Result<String> {
    ensure_unique_part_numbers(
        transaction,
        &input.part.part_number,
        &input.part.company_part_number,
        None,
    )?;
    transaction
        .execute(
            "INSERT INTO manufacturers (name) VALUES (ltrim(?1))
             ON CONFLICT(name) DO NOTHING",
            params![input.part.manufacturer],
        )
        .map_err(operation_error)?;
    let manufacturer_id: i64 = transaction
        .query_row(
            "SELECT id FROM manufacturers WHERE name = ?1",
            params![input.part.manufacturer],
            |row| row.get(0),
        )
        .map_err(operation_error)?;

    transaction
        .execute(
            "INSERT INTO parts (
                part_number, company_part_number, manufacturer_id,
                manufacturer_part_number, description, category, value, unit,
                currency, footprint, symbol
             ) VALUES (ltrim(?1), ltrim(?2), ?3, ltrim(?4), ltrim(?5),
                       ltrim(?6), ltrim(?7), ltrim(?8), COALESCE(ltrim(?9), 'BRL'),
                       ltrim(?10), ltrim(?11))",
            params![
                input.part.part_number,
                input.part.company_part_number,
                manufacturer_id,
                input.part.manufacturer_part_number,
                input.part.description,
                input.part.category,
                input.part.value,
                input.part.unit,
                input.currency,
                input.part.footprint,
                input.part.symbol
            ],
        )
        .map_err(catalog_constraint_error)?;
    let part_id = transaction.last_insert_rowid();
    if let Some((value, kind)) = &input.alias {
        transaction
            .execute(
                "INSERT INTO part_aliases (part_id, value, kind) VALUES (?1, ?2, ?3)",
                params![part_id, value, kind],
            )
            .map_err(catalog_constraint_error)?;
    }
    if let Some((reference_type, title, url, local_path, description)) = &input.reference {
        let reference_id = transaction
            .query_row(
                "INSERT INTO catalog_references
                    (reference_type, title, url, local_path, description)
                 VALUES (ltrim(?1), ltrim(?2), ltrim(?3), ltrim(?4), ltrim(?5))
                 RETURNING id",
                params![reference_type, title, url, local_path, description],
                |row| row.get::<_, i64>(0),
            )
            .map_err(operation_error)?;
        transaction
            .execute(
                "INSERT INTO part_references (part_id, reference_id) VALUES (?1, ?2)",
                params![part_id, reference_id],
            )
            .map_err(operation_error)?;
    }
    if let Some((name, value, unit, tolerance)) = &input.parameter {
        transaction
            .execute(
                "INSERT INTO part_parameters (part_id, name, value, unit, tolerance)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![part_id, name, value, unit, tolerance],
            )
            .map_err(catalog_constraint_error)?;
    }
    if let Some(tag) = &input.tag {
        transaction
            .execute(
                "INSERT INTO part_tags (part_id, tag) VALUES (?1, ?2)",
                params![part_id, tag],
            )
            .map_err(catalog_constraint_error)?;
    }
    Ok(format!(
        "Created part {} ({})",
        input.part.part_number, input.part.company_part_number
    ))
}

pub(crate) fn import_parts(connection: &Connection, input: &PartImportInput) -> Result<String> {
    let rows = parse_parts_csv(&input.file)?;
    if rows.is_empty() {
        return Err(AppError::Operation(
            "component import contains no rows".to_owned(),
        ));
    }

    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    for (line, row) in rows.iter().enumerate() {
        add_part_bundle_transaction(&transaction, row).map_err(|error| {
            AppError::Operation(format!("component CSV line {}: {error}", line + 2))
        })?;
    }
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Imported {} component(s) from {}",
        rows.len(),
        input.file.display()
    ))
}

fn parse_parts_csv(file: &Path) -> Result<Vec<PartBundleInput>> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(File::open(file).map_err(operation_error)?);
    let headers = reader.headers().map_err(operation_error)?.clone();
    let header_map = PartHeaderMap::new(&headers);
    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(operation_error)?;
        rows.push(part_bundle_from_record(&header_map, &record, index + 2)?);
    }
    Ok(rows)
}

struct PartHeaderMap {
    columns: HashMap<String, usize>,
}

impl PartHeaderMap {
    fn new(headers: &StringRecord) -> Self {
        Self {
            columns: headers
                .iter()
                .enumerate()
                .map(|(index, value)| (normalize_import_header(value), index))
                .collect(),
        }
    }

    fn value<'a>(&self, record: &'a StringRecord, names: &[&str]) -> Option<&'a str> {
        names
            .iter()
            .map(|name| normalize_import_header(name))
            .find_map(|name| {
                self.columns
                    .get(&name)
                    .and_then(|index| record.get(*index))
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
    }
}

fn normalize_import_header(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

fn required_import_field(
    headers: &PartHeaderMap,
    record: &StringRecord,
    names: &[&str],
    field: &str,
    line: usize,
) -> Result<String> {
    headers
        .value(record, names)
        .map(str::to_owned)
        .ok_or_else(|| AppError::Operation(format!("component CSV line {line} is missing {field}")))
}

fn part_bundle_from_record(
    headers: &PartHeaderMap,
    record: &StringRecord,
    line: usize,
) -> Result<PartBundleInput> {
    let datasheet = headers.value(record, &["datasheet"]);
    Ok(PartBundleInput {
        part: PartInput {
            part_number: required_import_field(
                headers,
                record,
                &["part_number", "part"],
                "part_number",
                line,
            )?,
            company_part_number: required_import_field(
                headers,
                record,
                &["company_part_number", "company_part"],
                "company_part_number",
                line,
            )?,
            manufacturer: required_import_field(
                headers,
                record,
                &["manufacturer", "maker"],
                "manufacturer",
                line,
            )?,
            manufacturer_part_number: required_import_field(
                headers,
                record,
                &["manufacturer_part_number", "mpn"],
                "manufacturer_part_number",
                line,
            )?,
            description: required_import_field(
                headers,
                record,
                &["description", "desc"],
                "description",
                line,
            )?,
            category: headers.value(record, &["category"]).map(str::to_owned),
            value: headers.value(record, &["value"]).map(str::to_owned),
            unit: headers.value(record, &["unit"]).map(str::to_owned),
            footprint: headers.value(record, &["footprint"]).map(str::to_owned),
            symbol: headers.value(record, &["symbol"]).map(str::to_owned),
        },
        currency: None,
        alias: None,
        reference: datasheet.map(|url| {
            (
                "datasheet".to_owned(),
                "Datasheet".to_owned(),
                Some(url.to_owned()),
                None,
                None,
            )
        }),
        parameter: None,
        tag: None,
    })
}

#[allow(clippy::too_many_lines)]
pub(crate) fn update_part(connection: &Connection, input: &PartUpdateInput) -> Result<String> {
    if input.part_number.is_none()
        && input.company_part_number.is_none()
        && input.manufacturer.is_none()
        && input.manufacturer_part_number.is_none()
        && input.description.is_none()
        && input.category.is_none()
        && input.value.is_none()
        && input.unit.is_none()
        && input.footprint.is_none()
        && input.symbol.is_none()
        && input.currency.is_none()
    {
        return Err(AppError::InvalidArguments(
            "part-update requires at least one field to change".to_owned(),
        ));
    }
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let current = transaction
        .query_row(
            "SELECT id, part_number, company_part_number, manufacturer_id,
                    manufacturer_part_number, description, category, value,
                    unit, footprint, symbol, currency
             FROM parts
             WHERE part_number = ?1
                OR company_part_number = ?1
                OR manufacturer_part_number = ?1
             LIMIT 1",
            params![input.identifier],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, String>(11)?,
                ))
            },
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("part not found: {}", input.identifier)))?;
    let (
        part_id,
        current_part_number,
        current_company_part_number,
        current_manufacturer_id,
        current_manufacturer_part_number,
        current_description,
        current_category,
        current_value,
        current_unit,
        current_footprint,
        current_symbol,
        current_currency,
    ) = current;
    let part_number = input
        .part_number
        .as_deref()
        .map(str::trim)
        .map_or(current_part_number, str::to_owned);
    let company_part_number = input
        .company_part_number
        .as_deref()
        .map(str::trim)
        .map_or(current_company_part_number, str::to_owned);
    let manufacturer_part_number = input
        .manufacturer_part_number
        .as_deref()
        .map(str::trim)
        .map_or(current_manufacturer_part_number, str::to_owned);
    let description = input
        .description
        .as_deref()
        .map(str::trim)
        .map_or(current_description, str::to_owned);
    let category = merge_optional_field(current_category, input.category.as_deref());
    let value = merge_optional_field(current_value, input.value.as_deref());
    let unit = merge_optional_field(current_unit, input.unit.as_deref());
    let footprint = merge_optional_field(current_footprint, input.footprint.as_deref());
    let symbol = merge_optional_field(current_symbol, input.symbol.as_deref());
    let currency = input
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or(current_currency, str::to_owned);
    let manufacturer_id = if let Some(manufacturer) = input.manufacturer.as_deref() {
        let manufacturer = manufacturer.trim();
        transaction
            .execute(
                "INSERT INTO manufacturers (name) VALUES (?1)
                 ON CONFLICT(name) DO NOTHING",
                params![manufacturer],
            )
            .map_err(operation_error)?;
        transaction
            .query_row(
                "SELECT id FROM manufacturers WHERE name = ?1",
                params![manufacturer],
                |row| row.get(0),
            )
            .map_err(operation_error)?
    } else {
        current_manufacturer_id
    };
    ensure_unique_part_numbers(
        &transaction,
        &part_number,
        &company_part_number,
        Some(&input.identifier),
    )?;
    let updated = transaction
        .execute(
            "UPDATE parts
             SET part_number = ?1,
                 company_part_number = ?2,
                 manufacturer_id = ?3,
                 manufacturer_part_number = ?4,
                 description = ?5,
                 category = ?6,
                 value = ?7,
                 unit = ?8,
                 footprint = ?9,
                 symbol = ?10,
                 currency = ?11,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?12",
            params![
                part_number,
                company_part_number,
                manufacturer_id,
                manufacturer_part_number,
                description,
                category,
                value,
                unit,
                footprint,
                symbol,
                currency,
                part_id
            ],
        )
        .map_err(catalog_constraint_error)?;
    if updated == 0 {
        return Err(AppError::Operation(format!(
            "part not found: {}",
            input.identifier
        )));
    }
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Updated part {}", input.identifier))
}

fn merge_optional_field(current: Option<String>, update: Option<&str>) -> Option<String> {
    match update {
        Some(value) => {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        }
        None => current,
    }
}

pub(crate) fn list_parts(connection: &Connection) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description,
                    COALESCE(p.category, ''), COALESCE(p.value, ''),
                    COALESCE(p.unit, ''), COALESCE(p.footprint, ''),
                    COALESCE(p.symbol, ''),
                    COALESCE((
                        SELECT NULLIF(TRIM(cr.url), '')
                        FROM catalog_references cr
                        JOIN part_references pr ON pr.reference_id = cr.id
                        WHERE pr.part_id = p.id
                          AND NULLIF(TRIM(cr.url), '') IS NOT NULL
                        ORDER BY CASE LOWER(TRIM(cr.reference_type))
                            WHEN 'datasheet' THEN 0
                            ELSE 1
                        END, cr.id
                        LIMIT 1
                    ), '')
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             ORDER BY p.part_number",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok(format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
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
                row.get::<_, String>(10)?
            ))
        })
        .map_err(operation_error)?;

    let mut output = String::new();
    for row in rows {
        let row = row.map_err(operation_error)?;
        output.push_str(&row);
        output.push('\n');
    }

    if output.is_empty() {
        Ok("No parts found".to_owned())
    } else {
        Ok(output.trim_end().to_owned())
    }
}

pub(crate) fn show_part(connection: &Connection, identifier: &str) -> Result<String> {
    let part_id: i64 = connection
        .query_row(
            "SELECT p.id
             FROM parts p
             WHERE p.part_number = ?1
                OR p.company_part_number = ?1
                OR p.manufacturer_part_number = ?1
             LIMIT 1",
            params![identifier],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let mut output = connection
        .query_row(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description,
                    COALESCE(p.category, ''), COALESCE(p.value, ''),
                    COALESCE(p.unit, ''), COALESCE(p.footprint, ''),
                    COALESCE(p.symbol, ''), p.currency
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.id = ?1",
            params![part_id],
            |row| {
                Ok(format!(
                    "part_number={}\ncompany_part_number={}\nmanufacturer={}\nmanufacturer_part_number={}\ndescription={}\ncategory={}\nvalue={}\nunit={}\nfootprint={}\nsymbol={}\ncurrency={}",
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
                    row.get::<_, String>(10)?
                ))
            },
        )
        .map_err(operation_error)?;

    let mut append_rows = |title: &str, query: &str| -> Result<()> {
        let mut statement = connection.prepare(query).map_err(operation_error)?;
        let rows = statement
            .query_map(params![part_id], |row| row.get::<_, String>(0))
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?;
        let _ = write!(output, "\n\n{title}\n");
        if rows.is_empty() {
            output.push('-');
        } else {
            output.push_str(&rows.join("\n"));
        }
        Ok(())
    };

    append_rows(
        "aliases",
        "SELECT value || ' (' || kind || ')' FROM part_aliases
         WHERE part_id = ?1 ORDER BY value",
    )?;
    append_rows(
        "tags",
        "SELECT tag FROM part_tags WHERE part_id = ?1 ORDER BY tag",
    )?;
    append_rows(
        "parameters",
        "SELECT name || '=' || value || COALESCE(' ' || unit, '') ||
                CASE WHEN tolerance IS NULL OR tolerance = '' THEN ''
                     ELSE ' tolerance=' || tolerance END
         FROM part_parameters WHERE part_id = ?1 ORDER BY name",
    )?;
    append_rows(
        "references",
        "SELECT title || '\n  type=' || reference_type ||
                '\n  url=' || COALESCE(url, '-') ||
                '\n  local_path=' || COALESCE(local_path, '-') ||
                '\n  description=' || COALESCE(description, '-')
         FROM catalog_references cr
         JOIN part_references pr ON pr.reference_id = cr.id
         WHERE pr.part_id = ?1 ORDER BY title",
    )?;
    Ok(output)
}

pub(crate) const PART_SEARCH_PREDICATE: &str = "(
    p.part_number LIKE ?1
    OR p.company_part_number LIKE ?1
    OR m.name LIKE ?1
    OR p.manufacturer_part_number LIKE ?1
    OR p.description LIKE ?1
    OR p.category LIKE ?1
    OR p.value LIKE ?1
    OR p.unit LIKE ?1
    OR p.footprint LIKE ?1
    OR p.symbol LIKE ?1
    OR EXISTS (
        SELECT 1 FROM part_aliases a
        WHERE a.part_id = p.id AND (a.value LIKE ?1 OR a.kind LIKE ?1)
    )
    OR EXISTS (
        SELECT 1 FROM part_tags t
        WHERE t.part_id = p.id AND t.tag LIKE ?1
    )
    OR EXISTS (
        SELECT 1 FROM part_parameters pp
        WHERE pp.part_id = p.id
          AND (pp.name LIKE ?1 OR pp.value LIKE ?1
               OR pp.unit LIKE ?1 OR pp.tolerance LIKE ?1)
    )
)";

#[allow(clippy::too_many_lines)]
pub(crate) fn search_parts(connection: &Connection, query: &SearchQuery) -> Result<String> {
    let text_sql = format!(
        "SELECT p.part_number, p.company_part_number, m.name,
                p.manufacturer_part_number, p.description,
                COALESCE(p.category, ''), COALESCE(p.value, ''),
                COALESCE(p.unit, ''), COALESCE(p.footprint, ''),
                COALESCE(p.symbol, ''),
                COALESCE((
                    SELECT NULLIF(TRIM(cr.url), '')
                    FROM catalog_references cr
                    JOIN part_references pr ON pr.reference_id = cr.id
                    WHERE pr.part_id = p.id
                      AND NULLIF(TRIM(cr.url), '') IS NOT NULL
                    ORDER BY CASE LOWER(TRIM(cr.reference_type))
                        WHEN 'datasheet' THEN 0
                        ELSE 1
                    END, cr.id
                    LIMIT 1
                ), '')
         FROM parts p
         JOIN manufacturers m ON m.id = p.manufacturer_id
         WHERE {PART_SEARCH_PREDICATE}
         ORDER BY p.part_number"
    );
    let (sql, value): (&str, String) = match &query.field {
        SearchField::Text => (text_sql.as_str(), format!("%{}%", query.value)),
        SearchField::PartNumber => (
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.part_number LIKE ?1 ORDER BY p.part_number",
            format!("%{}%", query.value),
        ),
        SearchField::CompanyPartNumber => (
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.company_part_number LIKE ?1 ORDER BY p.part_number",
            format!("%{}%", query.value),
        ),
        SearchField::ManufacturerPartNumber => (
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.manufacturer_part_number LIKE ?1 ORDER BY p.part_number",
            format!("%{}%", query.value),
        ),
        SearchField::Tag => (
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             JOIN part_tags t ON t.part_id = p.id
             WHERE t.tag LIKE ?1 ORDER BY p.part_number",
            format!("%{}%", query.value),
        ),
        SearchField::Parameter { name, value } => (
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             JOIN part_parameters pp ON pp.part_id = p.id
             WHERE pp.name = ?1 AND pp.value LIKE ?2 ORDER BY p.part_number",
            format!("{name}\n{value}"),
        ),
    };

    let mut statement = connection.prepare(sql).map_err(operation_error)?;
    let rows: Vec<String> = match &query.field {
        SearchField::Parameter { .. } => {
            let mut values = value.splitn(2, '\n');
            let name = values.next().unwrap_or_default();
            let parameter_value = values.next().unwrap_or_default();
            statement
                .query_map(params![name, format!("%{parameter_value}%")], row_to_line)
                .map_err(operation_error)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(operation_error)?
        }
        SearchField::Text => statement
            .query_map(params![value], row_to_detailed_line)
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?,
        _ => statement
            .query_map(params![value], row_to_line)
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?,
    };

    let mut output = String::new();
    for row in rows {
        output.push_str(&row);
        output.push('\n');
    }
    if output.is_empty() {
        Ok("No parts found".to_owned())
    } else {
        Ok(output.trim_end().to_owned())
    }
}

pub(crate) fn add_reference(connection: &Connection, input: &ReferenceInput) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = find_part_id(&transaction, &input.part_identifier)?;
    let reference_id = transaction
        .query_row(
            "INSERT INTO catalog_references
                (reference_type, title, url, local_path, description)
             VALUES (?1, ?2, ?3, ?4, ?5)
             RETURNING id",
            params![
                input.reference_type,
                input.title,
                input.url,
                input.local_path,
                input.description
            ],
            |row| row.get::<_, i64>(0),
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO part_references (part_id, reference_id) VALUES (?1, ?2)",
            params![part_id, reference_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;

    Ok(format!("Added reference to {}", input.part_identifier))
}

pub(crate) fn update_reference(
    connection: &Connection,
    input: &ReferenceUpdateInput,
) -> Result<String> {
    if input.url.is_none() && input.local_path.is_none() {
        return Err(AppError::InvalidArguments(
            "a reference needs a URL or local path".to_owned(),
        ));
    }
    let part_id = find_part_id(connection, &input.part_identifier)?;
    let updated = connection
        .execute(
            "UPDATE catalog_references
             SET reference_type = ltrim(?1), title = ltrim(?2), url = ltrim(?3),
                 local_path = ltrim(?4), description = ltrim(?5)
             WHERE id = ?6 AND EXISTS (
               SELECT 1 FROM part_references
               WHERE reference_id = ?6 AND part_id = ?7
             )",
            params![
                input.reference_type,
                input.title,
                input.url,
                input.local_path,
                input.description,
                input.id,
                part_id
            ],
        )
        .map_err(operation_error)?;
    if updated == 0 {
        return Err(AppError::Operation(format!(
            "reference not found: {}",
            input.id
        )));
    }
    Ok(format!("Updated reference {}", input.id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasUpdateInput {
    pub(crate) id: i64,
    pub(crate) part_identifier: String,
    pub(crate) value: String,
    pub(crate) kind: String,
}

pub(crate) fn add_alias(connection: &Connection, input: &AliasInput) -> Result<String> {
    let part_id = find_part_id(connection, &input.part_identifier)?;
    connection
        .execute(
            "INSERT INTO part_aliases (part_id, value, kind)
             VALUES (?1, ltrim(?2), ltrim(?3))",
            params![part_id, input.value, input.kind],
        )
        .map_err(catalog_constraint_error)?;
    Ok(format!("Added alias to {}", input.part_identifier))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParameterUpdateInput {
    pub(crate) id: i64,
    pub(crate) part_identifier: String,
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) unit: Option<String>,
    pub(crate) tolerance: Option<String>,
}

pub(crate) fn add_parameter(connection: &Connection, input: &ParameterInput) -> Result<String> {
    let part_id = find_part_id(connection, &input.part_identifier)?;
    connection
        .execute(
            "INSERT INTO part_parameters (part_id, name, value, unit, tolerance)
             VALUES (?1, ltrim(?2), ltrim(?3), ltrim(?4), ltrim(?5))",
            params![
                part_id,
                input.name,
                input.value,
                input.unit,
                input.tolerance
            ],
        )
        .map_err(catalog_constraint_error)?;
    Ok(format!("Added parameter to {}", input.part_identifier))
}

pub(crate) fn add_tag(connection: &Connection, part_identifier: &str, tag: &str) -> Result<String> {
    let part_id = find_part_id(connection, part_identifier)?;
    connection
        .execute(
            "INSERT INTO part_tags (part_id, tag) VALUES (?1, ltrim(?2))",
            params![part_id, tag],
        )
        .map_err(catalog_constraint_error)?;
    Ok(format!("Added tag to {part_identifier}"))
}

pub(crate) fn delete_alias(
    connection: &Connection,
    part_identifier: &str,
    id: i64,
) -> Result<String> {
    let part_id = find_part_id(connection, part_identifier)?;
    let deleted = connection
        .execute(
            "DELETE FROM part_aliases WHERE id = ?1 AND part_id = ?2",
            params![id, part_id],
        )
        .map_err(operation_error)?;
    if deleted == 0 {
        return Err(AppError::Operation(format!("alias not found: {id}")));
    }
    Ok(format!("Deleted alias {id}"))
}

pub(crate) fn delete_parameter(
    connection: &Connection,
    part_identifier: &str,
    id: i64,
) -> Result<String> {
    let part_id = find_part_id(connection, part_identifier)?;
    let deleted = connection
        .execute(
            "DELETE FROM part_parameters WHERE id = ?1 AND part_id = ?2",
            params![id, part_id],
        )
        .map_err(operation_error)?;
    if deleted == 0 {
        return Err(AppError::Operation(format!("parameter not found: {id}")));
    }
    Ok(format!("Deleted parameter {id}"))
}

pub(crate) fn delete_tag(
    connection: &Connection,
    part_identifier: &str,
    tag: &str,
) -> Result<String> {
    let part_id = find_part_id(connection, part_identifier)?;
    let deleted = connection
        .execute(
            "DELETE FROM part_tags WHERE part_id = ?1 AND tag = ltrim(?2)",
            params![part_id, tag],
        )
        .map_err(operation_error)?;
    if deleted == 0 {
        return Err(AppError::Operation(format!("tag not found: {tag}")));
    }
    Ok(format!("Deleted tag {tag} from {part_identifier}"))
}

pub(crate) fn delete_reference(
    connection: &Connection,
    part_identifier: &str,
    id: i64,
) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = find_part_id(&transaction, part_identifier)?;
    let deleted = transaction
        .execute(
            "DELETE FROM part_references WHERE part_id = ?1 AND reference_id = ?2",
            params![part_id, id],
        )
        .map_err(operation_error)?;
    if deleted == 0 {
        return Err(AppError::Operation(format!("reference not found: {id}")));
    }
    transaction
        .execute(
            "DELETE FROM catalog_references
             WHERE id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM part_references WHERE reference_id = ?1
               )",
            params![id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Deleted reference {id}"))
}

pub(crate) fn delete_part(connection: &Connection, identifier: &str) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = find_part_id(&transaction, identifier)?;
    for (table, column, label) in [
        ("stock_balances", "part_id", "stock balances"),
        ("stock_lots", "part_id", "stock lots"),
        ("stock_movements", "part_id", "stock movements"),
        ("bom_lines", "part_id", "BOM lines"),
        ("bom_substitutes", "substitute_part_id", "BOM substitutes"),
        ("purchase_lines", "part_id", "purchase lines"),
        ("purchase_receipts", "part_id", "purchase receipts"),
        ("build_reservations", "part_id", "build reservations"),
        ("build_consumptions", "part_id", "build consumptions"),
    ] {
        if table_exists(&transaction, table)? {
            let referenced: bool = transaction
                .query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE {column} = ?1)"),
                    params![part_id],
                    |row| row.get(0),
                )
                .map_err(operation_error)?;
            if referenced {
                return Err(AppError::Operation(format!(
                    "part {identifier} is referenced by {label} and cannot be deleted"
                )));
            }
        }
    }
    for statement in [
        "DELETE FROM part_aliases WHERE part_id = ?1",
        "DELETE FROM part_parameters WHERE part_id = ?1",
        "DELETE FROM part_tags WHERE part_id = ?1",
        "DELETE FROM part_references WHERE part_id = ?1",
    ] {
        transaction
            .execute(statement, params![part_id])
            .map_err(operation_error)?;
    }
    transaction
        .execute("DELETE FROM parts WHERE id = ?1", params![part_id])
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM catalog_references
             WHERE NOT EXISTS (
                 SELECT 1 FROM part_references
                 WHERE reference_id = catalog_references.id
             )",
            [],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Deleted part {identifier}"))
}

fn table_exists(connection: &Connection, table: &str) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_master
                WHERE type = 'table' AND name = ?1
             )",
            params![table],
            |row| row.get(0),
        )
        .map_err(operation_error)
}

pub(crate) fn part_lookup_target(
    connection: &Connection,
    identifier: &str,
) -> Result<PartLookupTarget> {
    let part_id = find_part_id(connection, identifier)?;
    connection
        .query_row(
            "SELECT part_number, manufacturer_part_number FROM parts WHERE id = ?1",
            params![part_id],
            |row| {
                Ok(PartLookupTarget {
                    part_number: row.get(0)?,
                    manufacturer_part_number: row.get(1)?,
                })
            },
        )
        .map_err(operation_error)
}

pub(crate) fn find_part_id(connection: &Connection, identifier: &str) -> Result<i64> {
    find_part_id_optional(connection, identifier)?
        .ok_or_else(|| AppError::Operation(format!("part not found: {identifier}")))
}

pub(crate) fn company_part_number(connection: &Connection, part_id: i64) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT company_part_number FROM parts WHERE id = ?1",
            params![part_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)
}

pub(crate) fn find_part_id_optional(
    connection: &Connection,
    identifier: &str,
) -> Result<Option<i64>> {
    connection
        .query_row(
            "SELECT id
             FROM (
                 SELECT id, 0 AS priority
                 FROM parts
                 WHERE company_part_number = ?1
                 UNION ALL
                 SELECT id, 1
                 FROM parts
                 WHERE part_number = ?1
                 UNION ALL
                 SELECT id, 2
                 FROM parts
                 WHERE manufacturer_part_number = ?1
                 UNION ALL
                 SELECT part_id, 3
                 FROM part_aliases
                 WHERE value = ?1
             )
             ORDER BY priority
             LIMIT 1",
            params![identifier],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)
}

fn row_to_line(row: &rusqlite::Row<'_>) -> rusqlite::Result<String> {
    Ok(format!(
        "{}\t{}\t{}\t{}\t{}",
        row.get::<_, String>(0)?,
        row.get::<_, String>(1)?,
        row.get::<_, String>(2)?,
        row.get::<_, String>(3)?,
        row.get::<_, String>(4)?
    ))
}

fn row_to_detailed_line(row: &rusqlite::Row<'_>) -> rusqlite::Result<String> {
    Ok(format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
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
        row.get::<_, String>(10)?
    ))
}

fn ensure_unique_part_numbers(
    connection: &Connection,
    part_number: &str,
    company_part_number: &str,
    identifier: Option<&str>,
) -> Result<()> {
    let excluded = identifier.unwrap_or_default();
    let existing_part_number: Option<String> = connection
        .query_row(
            "SELECT part_number FROM parts
             WHERE ltrim(part_number) = ltrim(?1)
               AND ( ?3 = '' OR NOT (
                    part_number = ?3 OR company_part_number = ?3
                    OR manufacturer_part_number = ?3
               ))",
            params![part_number, company_part_number, excluded],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?;
    if let Some(existing) = existing_part_number {
        return Err(AppError::Operation(format!(
            "part number already exists: {existing}"
        )));
    }

    let existing_company_part_number: Option<String> = connection
        .query_row(
            "SELECT company_part_number FROM parts
             WHERE ltrim(company_part_number) = ltrim(?2)
               AND ( ?3 = '' OR NOT (
                    part_number = ?3 OR company_part_number = ?3
                    OR manufacturer_part_number = ?3
               ))",
            params![part_number, company_part_number, excluded],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?;
    if let Some(existing) = existing_company_part_number {
        return Err(AppError::Operation(format!(
            "company part number already exists: {existing}"
        )));
    }
    Ok(())
}

fn catalog_constraint_error(error: rusqlite::Error) -> AppError {
    match error {
        rusqlite::Error::SqliteFailure(_, Some(message)) => {
            AppError::Operation(format!("catalog constraint failed: {message}"))
        }
        other => operation_error(other),
    }
}

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use rusqlite::Connection;

    use super::{
        AliasInput, ParameterInput, PartImportInput, PartInput, PartUpdateInput, ReferenceInput,
        SearchField, SearchQuery, add_alias, add_parameter, add_part, add_reference, add_tag,
        apply_migration, delete_alias, delete_parameter, delete_part, delete_reference, delete_tag,
        import_parts, list_parts, search_parts, show_part, update_part,
    };

    fn connection() -> Connection {
        let connection = Connection::open_in_memory().expect("database should open");
        apply_migration(&connection).expect("catalog schema should be created");
        connection
    }

    fn part() -> PartInput {
        PartInput {
            part_number: "PART-0001".to_owned(),
            company_part_number: "CMP-0001".to_owned(),
            manufacturer: "Texas Instruments".to_owned(),
            manufacturer_part_number: "LM7805".to_owned(),
            description: "Regulador linear 5 V".to_owned(),
            category: Some("regulator".to_owned()),
            value: None,
            unit: None,
            footprint: Some("Package_TO_SOT_THT:TO-220-3".to_owned()),
            symbol: Some("Regulator_Linear:L7805".to_owned()),
        }
    }

    #[test]
    fn creates_part_with_manufacturer() {
        let connection = connection();

        add_part(&connection, &part()).expect("part should be created");

        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM parts", [], |row| row.get(0))
            .expect("part count should be available");
        assert_eq!(count, 1);
    }

    #[test]
    fn imports_parts_from_component_csv() {
        let connection = connection();
        let file = std::env::temp_dir().join(format!(
            "partnest-component-import-{}.csv",
            std::process::id()
        ));
        fs::write(
            &file,
            "part_number,company_part_number,manufacturer,manufacturer_part_number,description,category,value,unit,footprint,symbol,datasheet\n\
             PART-0002,CMP-0002,ACME,MPN-2,Test resistor,resistor,10,kOhm,0603,Device:R,https://example.com/part-2.pdf\n",
        )
        .expect("CSV should be written");

        import_parts(
            &connection,
            &PartImportInput {
                file: PathBuf::from(&file),
            },
        )
        .expect("components should be imported");

        let detail = show_part(&connection, "PART-0002").expect("imported part should be found");
        assert!(detail.contains("manufacturer=ACME"));
        assert!(detail.contains("value=10"));
        assert!(detail.contains("unit=kOhm"));
        assert!(detail.contains("symbol=Device:R"));
        assert!(detail.contains("url=https://example.com/part-2.pdf"));
        fs::remove_file(file).expect("CSV should be removed");
    }

    #[test]
    fn lists_all_component_fields() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "PART-0001".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "LM7805 datasheet".to_owned(),
                url: Some("https://example.com/datasheet".to_owned()),
                local_path: None,
                description: None,
            },
        )
        .expect("datasheet should be added");
        let listed = list_parts(&connection).expect("parts should be listed");
        let cells = listed
            .lines()
            .next()
            .expect("one part should be listed")
            .split('\t')
            .collect::<Vec<_>>();
        assert_eq!(cells.len(), 11);
        assert_eq!(cells[5], "regulator");
        assert_eq!(cells[8], "Package_TO_SOT_THT:TO-220-3");
        assert_eq!(cells[9], "Regulator_Linear:L7805");
        assert_eq!(cells[10], "https://example.com/datasheet");
    }

    #[test]
    fn lists_any_reference_url_as_datasheet() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "PART-0001".to_owned(),
                reference_type: "manual".to_owned(),
                title: "LM7805 documentation".to_owned(),
                url: Some("https://example.com/product".to_owned()),
                local_path: None,
                description: None,
            },
        )
        .expect("product reference should be added");

        let listed = list_parts(&connection).expect("parts should be listed");
        let datasheet = listed
            .lines()
            .next()
            .and_then(|line| line.split('\t').nth(10))
            .expect("datasheet column should be present");
        assert_eq!(datasheet, "https://example.com/product");
    }

    #[test]
    fn shows_complete_reference_fields() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "PART-0001".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "LM7805 datasheet".to_owned(),
                url: Some("https://example.com/datasheet".to_owned()),
                local_path: Some("/docs/lm7805.pdf".to_owned()),
                description: Some("Official datasheet".to_owned()),
            },
        )
        .expect("reference should be added");
        let details = show_part(&connection, "PART-0001").expect("part should be shown");
        assert!(details.contains("url=https://example.com/datasheet"));
        assert!(details.contains("local_path=/docs/lm7805.pdf"));
        assert!(details.contains("description=Official datasheet"));
    }

    #[test]
    fn rejects_duplicate_company_part_number() {
        let connection = connection();
        add_part(&connection, &part()).expect("first part should be created");

        let mut duplicate = part();
        duplicate.part_number = "PART-0002".to_owned();
        duplicate.manufacturer_part_number = "LM7805A".to_owned();
        let error = add_part(&connection, &duplicate).expect_err("duplicate should fail");

        assert!(
            error
                .to_string()
                .contains("company part number already exists: CMP-0001")
        );
    }

    #[test]
    fn searches_identifiers_aliases_tags_and_parameters() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        add_alias(
            &connection,
            &AliasInput {
                part_identifier: "PART-0001".to_owned(),
                value: "REG-5V".to_owned(),
                kind: "legacy".to_owned(),
            },
        )
        .expect("alias should be created");
        add_tag(&connection, "CMP-0001", "through-hole").expect("tag should be created");
        add_parameter(
            &connection,
            &ParameterInput {
                part_identifier: "LM7805".to_owned(),
                name: "output_voltage".to_owned(),
                value: "5".to_owned(),
                unit: Some("V".to_owned()),
                tolerance: None,
            },
        )
        .expect("parameter should be created");

        for query in [
            SearchQuery {
                field: SearchField::ManufacturerPartNumber,
                value: "LM7805".to_owned(),
            },
            SearchQuery {
                field: SearchField::Text,
                value: "REG-5V".to_owned(),
            },
            SearchQuery {
                field: SearchField::Tag,
                value: "through".to_owned(),
            },
            SearchQuery {
                field: SearchField::Parameter {
                    name: "output_voltage".to_owned(),
                    value: "5".to_owned(),
                },
                value: "5".to_owned(),
            },
        ] {
            assert!(
                search_parts(&connection, &query)
                    .expect("search should succeed")
                    .contains("PART-0001")
            );
        }
    }

    #[test]
    fn updates_searches_and_clears_symbol() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");

        let updated = update_part(
            &connection,
            &PartUpdateInput {
                identifier: "PART-0001".to_owned(),
                part_number: None,
                company_part_number: None,
                manufacturer: None,
                manufacturer_part_number: None,
                description: None,
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: Some("Device:R".to_owned()),
                currency: None,
            },
        )
        .expect("symbol should update");
        assert_eq!(updated, "Updated part PART-0001");
        assert!(
            show_part(&connection, "PART-0001")
                .expect("part should be shown")
                .contains("symbol=Device:R")
        );
        let found = search_parts(
            &connection,
            &SearchQuery {
                field: SearchField::Text,
                value: "Device:R".to_owned(),
            },
        )
        .expect("symbol should be searchable");
        assert!(found.contains("PART-0001"));
        assert!(found.contains("Device:R"));

        update_part(
            &connection,
            &PartUpdateInput {
                identifier: "PART-0001".to_owned(),
                part_number: None,
                company_part_number: None,
                manufacturer: None,
                manufacturer_part_number: None,
                description: None,
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: Some(String::new()),
                currency: None,
            },
        )
        .expect("symbol should clear");
        let shown = show_part(&connection, "PART-0001").expect("part should be shown");
        assert!(shown.contains("symbol=\n"), "{shown}");
    }

    #[test]
    fn deletes_catalog_maintenance_records_and_unused_parts() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        add_alias(
            &connection,
            &AliasInput {
                part_identifier: "PART-0001".to_owned(),
                value: "REG-5V".to_owned(),
                kind: "legacy".to_owned(),
            },
        )
        .expect("alias should be created");
        add_tag(&connection, "PART-0001", "through-hole").expect("tag should be created");
        add_parameter(
            &connection,
            &ParameterInput {
                part_identifier: "PART-0001".to_owned(),
                name: "output_voltage".to_owned(),
                value: "5".to_owned(),
                unit: Some("V".to_owned()),
                tolerance: None,
            },
        )
        .expect("parameter should be created");
        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "PART-0001".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "LM7805 datasheet".to_owned(),
                url: Some("https://example.com/datasheet".to_owned()),
                local_path: None,
                description: None,
            },
        )
        .expect("reference should be created");

        let alias_id: i64 = connection
            .query_row("SELECT id FROM part_aliases", [], |row| row.get(0))
            .expect("alias id should exist");
        let parameter_id: i64 = connection
            .query_row("SELECT id FROM part_parameters", [], |row| row.get(0))
            .expect("parameter id should exist");
        let reference_id: i64 = connection
            .query_row("SELECT id FROM catalog_references", [], |row| row.get(0))
            .expect("reference id should exist");

        assert!(
            delete_alias(&connection, "PART-0001", alias_id)
                .expect("alias should be deleted")
                .contains("Deleted alias")
        );
        assert!(delete_alias(&connection, "PART-0001", alias_id).is_err());
        assert!(
            delete_parameter(&connection, "PART-0001", parameter_id)
                .expect("parameter should be deleted")
                .contains("Deleted parameter")
        );
        assert!(delete_parameter(&connection, "PART-0001", parameter_id).is_err());
        assert!(
            delete_tag(&connection, "PART-0001", "through-hole")
                .expect("tag should be deleted")
                .contains("Deleted tag")
        );
        assert!(delete_tag(&connection, "PART-0001", "through-hole").is_err());
        assert!(
            delete_reference(&connection, "PART-0001", reference_id)
                .expect("reference should be deleted")
                .contains("Deleted reference")
        );
        let references: i64 = connection
            .query_row("SELECT COUNT(*) FROM catalog_references", [], |row| {
                row.get(0)
            })
            .expect("reference count should exist");
        assert_eq!(references, 0);

        let deleted = delete_part(&connection, "PART-0001").expect("part should be deleted");
        assert_eq!(deleted, "Deleted part PART-0001");
        let parts: i64 = connection
            .query_row("SELECT COUNT(*) FROM parts", [], |row| row.get(0))
            .expect("part count should exist");
        assert_eq!(parts, 0);
        assert!(delete_part(&connection, "PART-0001").is_err());
    }

    #[test]
    fn attaches_web_reference_to_part() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");

        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "CMP-0001".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "LM7805 datasheet".to_owned(),
                url: Some("https://example.com/lm7805.pdf".to_owned()),
                local_path: None,
                description: Some("Manufacturer documentation".to_owned()),
            },
        )
        .expect("reference should be created");

        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM part_references", [], |row| row.get(0))
            .expect("reference count should be available");
        assert_eq!(count, 1);
    }
}
