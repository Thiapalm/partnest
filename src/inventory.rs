use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    path::{Path, PathBuf},
};

use csv::StringRecord;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{AppError, Result, catalog};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StockInInput {
    pub(crate) part_identifier: String,
    pub(crate) quantity: f64,
    pub(crate) location: String,
    pub(crate) lot: Option<String>,
    pub(crate) unit_cost: Option<f64>,
    pub(crate) source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StockImportInput {
    pub(crate) file: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
struct StockImportRow {
    part_identifier: String,
    quantity: f64,
    location: String,
    lot: Option<String>,
    unit_cost: Option<f64>,
    source: String,
}

pub(crate) fn apply_cost_migration(connection: &Connection) -> Result<()> {
    let has_unit_cost = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM pragma_table_info('stock_movements')
                WHERE name = 'unit_cost'
            )",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(operation_error)?;
    if !has_unit_cost {
        connection
            .execute(
                "ALTER TABLE stock_movements ADD COLUMN unit_cost REAL
                 CHECK (unit_cost IS NULL OR unit_cost >= 0)",
                [],
            )
            .map_err(operation_error)?;
    }
    Ok(())
}

pub(crate) fn apply_reversal_migration(connection: &Connection) -> Result<()> {
    let has_reversal_of = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM pragma_table_info('stock_movements')
                WHERE name = 'reversal_of'
            )",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(operation_error)?;
    if !has_reversal_of {
        connection
            .execute(
                "ALTER TABLE stock_movements
                 ADD COLUMN reversal_of INTEGER REFERENCES stock_movements(id)",
                [],
            )
            .map_err(operation_error)?;
    }
    connection
        .execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_stock_movements_reversal_of
             ON stock_movements(reversal_of)
             WHERE reversal_of IS NOT NULL;",
        )
        .map_err(operation_error)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StockOutInput {
    pub(crate) part_identifier: String,
    pub(crate) quantity: f64,
    pub(crate) location: String,
    pub(crate) reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StockMoveInput {
    pub(crate) part_identifier: String,
    pub(crate) quantity: f64,
    pub(crate) from: String,
    pub(crate) to: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MovementRecord {
    pub(crate) event_id: String,
    pub(crate) event_type: String,
    pub(crate) component: String,
    pub(crate) quantity: f64,
    pub(crate) source: String,
    pub(crate) destination: String,
    pub(crate) status: String,
    pub(crate) created_at: String,
    pub(crate) purchase_list_id: Option<i64>,
    pub(crate) reversal_of: Option<i64>,
    pub(crate) reversed_by: Option<i64>,
}

pub(crate) fn apply_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            CREATE TABLE IF NOT EXISTS locations (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                description TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS stock_lots (
                id INTEGER PRIMARY KEY,
                part_id INTEGER NOT NULL REFERENCES parts(id),
                location_id INTEGER NOT NULL REFERENCES locations(id),
                lot_code TEXT,
                quantity_on_hand REAL NOT NULL CHECK (quantity_on_hand >= 0),
                unit_cost REAL CHECK (unit_cost IS NULL OR unit_cost >= 0),
                received_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS stock_balances (
                part_id INTEGER NOT NULL REFERENCES parts(id),
                location_id INTEGER NOT NULL REFERENCES locations(id),
                quantity_on_hand REAL NOT NULL DEFAULT 0 CHECK (quantity_on_hand >= 0),
                quantity_reserved REAL NOT NULL DEFAULT 0 CHECK (quantity_reserved >= 0),
                quantity_available REAL NOT NULL DEFAULT 0 CHECK (quantity_available >= 0),
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (part_id, location_id),
                CHECK (quantity_available = quantity_on_hand - quantity_reserved)
            );

            CREATE TABLE IF NOT EXISTS stock_movements (
                id INTEGER PRIMARY KEY,
                part_id INTEGER NOT NULL REFERENCES parts(id),
                source_location_id INTEGER REFERENCES locations(id),
                destination_location_id INTEGER REFERENCES locations(id),
                quantity REAL NOT NULL CHECK (quantity > 0),
                movement_type TEXT NOT NULL,
                reason TEXT,
                source TEXT,
                unit_cost REAL CHECK (unit_cost IS NULL OR unit_cost >= 0),
                reversal_of INTEGER REFERENCES stock_movements(id),
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE INDEX IF NOT EXISTS idx_stock_lots_part_location
                ON stock_lots(part_id, location_id, received_at);
            CREATE INDEX IF NOT EXISTS idx_stock_movements_part_created
                ON stock_movements(part_id, created_at);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_stock_movements_reversal_of
                ON stock_movements(reversal_of)
                WHERE reversal_of IS NOT NULL;
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn stock_in(connection: &Connection, input: &StockInInput) -> Result<String> {
    validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let result = stock_in_transaction(&transaction, input)?;
    transaction.commit().map_err(operation_error)?;
    Ok(result)
}

pub(crate) fn stock_in_transaction(
    transaction: &Transaction<'_>,
    input: &StockInInput,
) -> Result<String> {
    validate_quantity(input.quantity)?;
    validate_unit_cost(input.unit_cost)?;
    let part_id = catalog::find_part_id(transaction, &input.part_identifier)?;
    let location_id = find_or_create_location(transaction, &input.location)?;

    transaction
        .execute(
            "INSERT INTO stock_lots
                (part_id, location_id, lot_code, quantity_on_hand, unit_cost)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                part_id,
                location_id,
                input.lot,
                input.quantity,
                input.unit_cost
            ],
        )
        .map_err(operation_error)?;
    upsert_balance(transaction, part_id, location_id, input.quantity)?;
    transaction
        .execute(
            "INSERT INTO stock_movements
                (part_id, destination_location_id, quantity, movement_type, source, unit_cost)
             VALUES (?1, ?2, ?3, 'receipt', ?4, ?5)",
            params![
                part_id,
                location_id,
                input.quantity,
                input.source,
                input.unit_cost
            ],
        )
        .map_err(operation_error)?;
    Ok(format!(
        "Added {:.3} units of {} to {}",
        input.quantity, input.part_identifier, input.location
    ))
}

pub(crate) fn import_stock(connection: &Connection, input: &StockImportInput) -> Result<String> {
    let file = normalized_import_path(&input.file);
    let rows = match file
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("csv") => parse_stock_csv(&file)?,
        Some("xml") => parse_stock_xml(&file)?,
        _ => {
            return Err(AppError::Operation(
                "stock import file must have a .csv or .xml extension".to_owned(),
            ));
        }
    };
    if rows.is_empty() {
        return Err(AppError::Operation(
            "stock import contains no rows".to_owned(),
        ));
    }

    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    for row in &rows {
        stock_in_transaction(
            &transaction,
            &StockInInput {
                part_identifier: row.part_identifier.clone(),
                quantity: row.quantity,
                location: row.location.clone(),
                lot: row.lot.clone(),
                unit_cost: row.unit_cost,
                source: row.source.clone(),
            },
        )?;
    }
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Imported {} stock entr{} from {}",
        rows.len(),
        if rows.len() == 1 { "y" } else { "ies" },
        file.display()
    ))
}

fn normalized_import_path(file: &Path) -> PathBuf {
    let value = file.to_string_lossy().trim().to_owned();
    let value = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
        })
        .unwrap_or(&value);
    PathBuf::from(value)
}

fn parse_stock_csv(file: &Path) -> Result<Vec<StockImportRow>> {
    let source = format!("import:{}", file.display());
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(File::open(file).map_err(operation_error)?);
    let headers = reader.headers().map_err(operation_error)?.clone();
    let header_map = StockHeaderMap::new(&headers);
    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(operation_error)?;
        rows.push(stock_row_from_fields(
            &header_map,
            &record,
            &source,
            index + 2,
        )?);
    }
    Ok(rows)
}

fn parse_stock_xml(file: &Path) -> Result<Vec<StockImportRow>> {
    let source = format!("import:{}", file.display());
    let content = std::fs::read_to_string(file).map_err(operation_error)?;
    let mut reader = Reader::from_str(&content);
    reader.config_mut().trim_text(true);
    let mut rows = Vec::new();
    loop {
        match reader.read_event().map_err(operation_error)? {
            Event::Empty(event) | Event::Start(event) if event.name().as_ref() == b"item" => {
                rows.push(stock_row_from_xml(&event, &source)?);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(rows)
}

struct StockHeaderMap {
    columns: HashMap<String, usize>,
}

impl StockHeaderMap {
    fn new(headers: &StringRecord) -> Self {
        Self {
            columns: headers
                .iter()
                .enumerate()
                .map(|(index, value)| (normalize_stock_header(value), index))
                .collect(),
        }
    }

    fn value<'a>(&self, record: &'a StringRecord, names: &[&str]) -> Option<&'a str> {
        names
            .iter()
            .map(|name| normalize_stock_header(name))
            .find_map(|name| {
                self.columns
                    .get(&name)
                    .and_then(|index| record.get(*index))
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
    }
}

fn normalize_stock_header(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

fn stock_row_from_fields(
    headers: &StockHeaderMap,
    record: &StringRecord,
    source: &str,
    line: usize,
) -> Result<StockImportRow> {
    let part_identifier = headers
        .value(
            record,
            &[
                "part_number",
                "part",
                "company_part_number",
                "manufacturer_part_number",
                "mpn",
            ],
        )
        .ok_or_else(|| {
            AppError::Operation(format!(
                "stock CSV line {line} is missing a part identifier"
            ))
        })?
        .to_owned();
    let quantity = parse_import_number(
        headers.value(record, &["quantity", "qty"]).ok_or_else(|| {
            AppError::Operation(format!("stock CSV line {line} is missing quantity"))
        })?,
        "quantity",
    )?;
    let location = headers
        .value(record, &["location", "local", "storage"])
        .ok_or_else(|| AppError::Operation(format!("stock CSV line {line} is missing location")))?
        .to_owned();
    let lot = headers
        .value(record, &["lot", "lot_code", "batch"])
        .map(str::to_owned);
    let unit_cost = headers
        .value(record, &["unit_cost", "cost", "price"])
        .map(|value| parse_import_number(value, "unit_cost"))
        .transpose()?;
    let row_source = headers
        .value(record, &["source"])
        .map_or_else(|| source.to_owned(), str::to_owned);
    Ok(StockImportRow {
        part_identifier,
        quantity,
        location,
        lot,
        unit_cost,
        source: row_source,
    })
}

fn stock_row_from_xml(event: &BytesStart<'_>, source: &str) -> Result<StockImportRow> {
    let attributes = event
        .attributes()
        .map(|attribute| {
            let attribute = attribute.map_err(operation_error)?;
            let value = attribute.unescape_value().map_err(operation_error)?;
            Ok((
                normalize_stock_header(
                    std::str::from_utf8(attribute.key.as_ref())
                        .map_err(|error| AppError::Operation(error.to_string()))?,
                ),
                value.into_owned(),
            ))
        })
        .collect::<Result<HashMap<_, _>>>()?;
    let value = |names: &[&str]| {
        names
            .iter()
            .map(|name| normalize_stock_header(name))
            .find_map(|name| {
                attributes
                    .get(&name)
                    .map(String::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
    };
    let part_identifier = value(&[
        "part_number",
        "part",
        "company_part_number",
        "manufacturer_part_number",
        "mpn",
    ])
    .ok_or_else(|| AppError::Operation("stock XML item is missing a part identifier".to_owned()))?
    .to_owned();
    let quantity = parse_import_number(
        value(&["quantity", "qty"])
            .ok_or_else(|| AppError::Operation("stock XML item is missing quantity".to_owned()))?,
        "quantity",
    )?;
    let location = value(&["location", "local", "storage"])
        .ok_or_else(|| AppError::Operation("stock XML item is missing location".to_owned()))?
        .to_owned();
    Ok(StockImportRow {
        part_identifier,
        quantity,
        location,
        lot: value(&["lot", "lot_code", "batch"]).map(str::to_owned),
        unit_cost: value(&["unit_cost", "cost", "price"])
            .map(|value| parse_import_number(value, "unit_cost"))
            .transpose()?,
        source: value(&["source"]).map_or_else(|| source.to_owned(), str::to_owned),
    })
}

fn parse_import_number(value: &str, field: &str) -> Result<f64> {
    value
        .trim()
        .parse::<f64>()
        .map_err(|error| AppError::Operation(format!("invalid {field} '{value}': {error}")))
}

pub(crate) fn stock_out(connection: &Connection, input: &StockOutInput) -> Result<String> {
    validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = catalog::find_part_id(&transaction, &input.part_identifier)?;
    let location_id = find_location(&transaction, &input.location)?;
    ensure_available(&transaction, part_id, location_id, input.quantity)?;
    let unit_cost = consume_lots(&transaction, part_id, location_id, input.quantity)?;
    upsert_balance(&transaction, part_id, location_id, -input.quantity)?;
    transaction
        .execute(
            "INSERT INTO stock_movements
                (part_id, source_location_id, quantity, movement_type, reason, unit_cost)
             VALUES (?1, ?2, ?3, 'issue', ?4, ?5)",
            params![
                part_id,
                location_id,
                input.quantity,
                input.reason,
                unit_cost
            ],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;

    Ok(format!(
        "Removed {:.3} units of {} from {}",
        input.quantity, input.part_identifier, input.location
    ))
}

pub(crate) fn stock_move(connection: &Connection, input: &StockMoveInput) -> Result<String> {
    validate_quantity(input.quantity)?;
    if input.from == input.to {
        return Err(AppError::Operation(
            "source and destination locations must differ".to_owned(),
        ));
    }

    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = catalog::find_part_id(&transaction, &input.part_identifier)?;
    let source_id = find_location(&transaction, &input.from)?;
    let destination_id = find_or_create_location(&transaction, &input.to)?;
    ensure_available(&transaction, part_id, source_id, input.quantity)?;
    transfer_lots(
        &transaction,
        part_id,
        source_id,
        destination_id,
        input.quantity,
    )?;
    upsert_balance(&transaction, part_id, source_id, -input.quantity)?;
    upsert_balance(&transaction, part_id, destination_id, input.quantity)?;
    transaction
        .execute(
            "INSERT INTO stock_movements
                (part_id, source_location_id, destination_location_id,
                 quantity, movement_type)
             VALUES (?1, ?2, ?3, ?4, 'transfer')",
            params![part_id, source_id, destination_id, input.quantity],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;

    Ok(format!(
        "Moved {:.3} units of {} from {} to {}",
        input.quantity, input.part_identifier, input.from, input.to
    ))
}

pub(crate) fn delete_stock_balance(
    connection: &Connection,
    part_identifier: &str,
    location: &str,
) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = catalog::find_part_id(&transaction, part_identifier)?;
    let location_id = find_location(&transaction, location)?;
    let balance = transaction
        .query_row(
            "SELECT quantity_on_hand, quantity_reserved
             FROM stock_balances
             WHERE part_id = ?1 AND location_id = ?2",
            params![part_id, location_id],
            |row| Ok((row.get::<_, f64>(0)?, row.get::<_, f64>(1)?)),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| {
            AppError::Operation(format!(
                "stock balance not found: {part_identifier} at {location}"
            ))
        })?;
    if balance.0 > f64::EPSILON || balance.1 > f64::EPSILON {
        return Err(AppError::Operation(
            "stock balance has remaining quantity or reservations; issue or move stock first"
                .to_owned(),
        ));
    }
    let lot_total: f64 = transaction
        .query_row(
            "SELECT COALESCE(SUM(quantity_on_hand), 0)
             FROM stock_lots
             WHERE part_id = ?1 AND location_id = ?2",
            params![part_id, location_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if lot_total > f64::EPSILON {
        return Err(AppError::Operation(
            "stock balance does not match stock lots; reconcile before deleting".to_owned(),
        ));
    }
    transaction
        .execute(
            "DELETE FROM stock_lots
             WHERE part_id = ?1 AND location_id = ?2 AND quantity_on_hand <= ?3",
            params![part_id, location_id, f64::EPSILON],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM stock_balances WHERE part_id = ?1 AND location_id = ?2",
            params![part_id, location_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Deleted stock balance for {part_identifier} at {location}"
    ))
}

pub(crate) fn delete_stock_lot(connection: &Connection, lot_id: i64) -> Result<String> {
    let quantity: f64 = connection
        .query_row(
            "SELECT quantity_on_hand FROM stock_lots WHERE id = ?1",
            params![lot_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("stock lot not found: {lot_id}")))?;
    if quantity > f64::EPSILON {
        return Err(AppError::Operation(format!(
            "stock lot {lot_id} still has {quantity:.3} units; issue or reverse stock first"
        )));
    }
    connection
        .execute("DELETE FROM stock_lots WHERE id = ?1", params![lot_id])
        .map_err(operation_error)?;
    Ok(format!("Deleted stock lot {lot_id}"))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn reverse_stock_movement(connection: &Connection, movement_id: i64) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let movement = transaction
        .query_row(
            "SELECT part_id, source_location_id, destination_location_id, quantity,
                    movement_type, source, unit_cost, reason, reversal_of
             FROM stock_movements
             WHERE id = ?1",
            params![movement_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<f64>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                ))
            },
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("stock movement not found: {movement_id}")))?;
    let (
        part_id,
        source_id,
        destination_id,
        quantity,
        movement_type,
        source,
        unit_cost,
        reason,
        reversal_of,
    ) = movement;
    if reversal_of.is_some() {
        return Err(AppError::Operation(format!(
            "stock movement {movement_id} is a compensating entry and cannot be reversed"
        )));
    }
    if let Some(existing) = transaction
        .query_row(
            "SELECT id FROM stock_movements WHERE reversal_of = ?1",
            params![movement_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .map_err(operation_error)?
    {
        return Err(AppError::Operation(format!(
            "stock movement {movement_id} was already reversed by movement {existing}"
        )));
    }
    if source
        .as_deref()
        .is_some_and(|value| value.starts_with("purchase-list:"))
    {
        return Err(AppError::Operation(
            "stock movements created by purchase receipts cannot be reversed individually; reverse the stock issue instead"
                .to_owned(),
        ));
    }
    let (compensation_type, compensation_source, compensation_destination) =
        match movement_type.as_str() {
            "receipt" => {
                let location_id = destination_id.ok_or_else(|| {
                    AppError::Operation("receipt movement has no destination location".to_owned())
                })?;
                ensure_available(&transaction, part_id, location_id, quantity)?;
                consume_lots(&transaction, part_id, location_id, quantity)?;
                upsert_balance(&transaction, part_id, location_id, -quantity)?;
                ("issue", Some(location_id), None)
            }
            "issue" => {
                let location_id = source_id.ok_or_else(|| {
                    AppError::Operation("issue movement has no source location".to_owned())
                })?;
                upsert_balance(&transaction, part_id, location_id, quantity)?;
                transaction
                    .execute(
                        "INSERT INTO stock_lots
                            (part_id, location_id, lot_code, quantity_on_hand, unit_cost)
                         VALUES (?1, ?2, NULL, ?3, ?4)",
                        params![part_id, location_id, quantity, unit_cost],
                    )
                    .map_err(operation_error)?;
                ("receipt", None, Some(location_id))
            }
            "transfer" => {
                let (from_id, to_id) = source_id.zip(destination_id).ok_or_else(|| {
                    AppError::Operation(
                        "transfer movement must have source and destination locations".to_owned(),
                    )
                })?;
                ensure_available(&transaction, part_id, to_id, quantity)?;
                transfer_lots(&transaction, part_id, to_id, from_id, quantity)?;
                upsert_balance(&transaction, part_id, to_id, -quantity)?;
                upsert_balance(&transaction, part_id, from_id, quantity)?;
                ("transfer", Some(to_id), Some(from_id))
            }
            other => {
                return Err(AppError::Operation(format!(
                    "unsupported stock movement type: {other}"
                )));
            }
        };
    transaction
        .execute(
            "INSERT INTO stock_movements
                (part_id, source_location_id, destination_location_id, quantity,
                 movement_type, reason, source, unit_cost, reversal_of)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                part_id,
                compensation_source,
                compensation_destination,
                quantity,
                compensation_type,
                reason,
                format!("reversal:{movement_id}"),
                unit_cost,
                movement_id
            ],
        )
        .map_err(operation_error)?;
    let compensation_id = transaction.last_insert_rowid();
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Reversed stock movement {movement_id} with compensating movement {compensation_id}"
    ))
}

pub(crate) fn stock(connection: &Connection, search: Option<&str>) -> Result<String> {
    let pattern = search
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));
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
         ORDER BY p.part_number, l.name",
        catalog::PART_SEARCH_PREDICATE
    );
    let mut statement = connection.prepare(&sql).map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern], |row| {
            Ok(format!(
                "{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{}\t{}\t{}\t{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?
            ))
        })
        .map_err(operation_error)?;

    let mut output = String::new();
    for row in rows {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&row.map_err(operation_error)?);
    }
    if output.is_empty() {
        Ok("No stock found".to_owned())
    } else {
        Ok(output.trim_end().to_owned())
    }
}

pub(crate) fn report(connection: &Connection) -> Result<String> {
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
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })
        .map_err(operation_error)?;
    let mut output = String::from("part\ton_hand\treserved\tavailable\tvalue\n");
    let mut total_on_hand = 0.0;
    let mut total_reserved = 0.0;
    let mut total_available = 0.0;
    let mut total_value = 0.0;
    let mut count = 0;
    for row in rows {
        let (part, on_hand, reserved, available, value) = row.map_err(operation_error)?;
        count += 1;
        total_on_hand += on_hand;
        total_reserved += reserved;
        total_available += available;
        total_value += value;
        writeln!(
            output,
            "{part}\t{on_hand:.0}\t{reserved:.0}\t{available:.0}\t{value:.2}"
        )
        .map_err(operation_error)?;
    }
    if count == 0 {
        return Ok("No stock to report".to_owned());
    }
    writeln!(
        output,
        "TOTAL\t{total_on_hand:.0}\t{total_reserved:.0}\t{total_available:.0}\t{total_value:.2}"
    )
    .map_err(operation_error)?;
    Ok(output.trim_end().to_owned())
}

pub(crate) fn history(connection: &Connection, part_identifier: &str) -> Result<String> {
    let part_id = catalog::find_part_id(connection, part_identifier)?;
    let mut statement = connection
        .prepare(
            "SELECT sm.movement_type, sm.quantity,
                    COALESCE(source.name, '-'), COALESCE(destination.name, '-'),
                    COALESCE(sm.reason, ''), sm.created_at, sm.reversal_of,
                    (SELECT reversed.id FROM stock_movements reversed
                     WHERE reversed.reversal_of = sm.id)
             FROM stock_movements sm
             LEFT JOIN locations source ON source.id = sm.source_location_id
             LEFT JOIN locations destination ON destination.id = sm.destination_location_id
             WHERE sm.part_id = ?1
             ORDER BY sm.id",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![part_id], |row| {
            Ok(format!(
                "movement={}\nquantity={:.0}\nsource={}\ndestination={}\nreason={}\nreversal_of={}\nreversed_by={}\ncreated_at={}",
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<i64>>(6)?
                    .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                row.get::<_, Option<i64>>(7)?
                    .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                row.get::<_, String>(5)?
            ))
        })
        .map_err(operation_error)?;

    let mut output = String::new();
    for row in rows {
        output.push_str(&row.map_err(operation_error)?);
        output.push('\n');
    }
    if output.is_empty() {
        Ok("No stock movements found".to_owned())
    } else {
        Ok(output.trim_end().to_owned())
    }
}

#[allow(clippy::too_many_lines)]
fn movement_records_query(
    connection: &Connection,
    search: Option<&str>,
    event_type: Option<&str>,
    window: Option<(i64, i64)>,
) -> Result<(Vec<MovementRecord>, usize)> {
    let pattern = search
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{value}%"));
    let event_type = event_type
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);
    let base_sql = format!(
        "SELECT event_id, event_type, component, quantity, source, destination,
                status, created_at, purchase_list_id, reversal_of, reversed_by
         FROM (
             SELECT 'movement:' || sm.id AS event_id,
                    CASE
                        WHEN sm.source LIKE 'purchase-list:%' THEN 'receipt'
                        ELSE sm.movement_type
                    END AS event_type,
                    p.part_number AS component,
                    sm.quantity,
                    COALESCE(source.name, '-') AS source,
                    COALESCE(destination.name, '-') AS destination,
                    '-' AS status,
                    sm.created_at,
                    CASE
                        WHEN sm.source LIKE 'purchase-list:%'
                        THEN CAST(substr(sm.source, 15) AS INTEGER)
                        ELSE NULL
                    END AS purchase_list_id,
                    sm.reversal_of AS reversal_of,
                    (SELECT reversed.id FROM stock_movements reversed
                     WHERE reversed.reversal_of = sm.id) AS reversed_by
             FROM stock_movements sm
             JOIN parts p ON p.id = sm.part_id
             JOIN manufacturers m ON m.id = p.manufacturer_id
             LEFT JOIN locations source ON source.id = sm.source_location_id
             LEFT JOIN locations destination ON destination.id = sm.destination_location_id
             WHERE ?1 IS NULL
                OR {}
                OR source.name LIKE ?1
                OR destination.name LIKE ?1
                OR sm.reason LIKE ?1
                OR sm.source LIKE ?1
                OR sm.movement_type LIKE ?1
             UNION ALL
             SELECT 'purchase:' || pl.id AS event_id,
                    'purchase' AS event_type,
                    b.name || '/' || br.name AS component,
                    COALESCE(SUM(pu.missing_quantity), 0) AS quantity,
                    '-' AS source,
                    '-' AS destination,
                    CASE pl.status
                        WHEN 'executed' THEN 'executed'
                        ELSE 'waiting'
                    END AS status,
                    pl.created_at,
                    pl.id AS purchase_list_id,
                    NULL AS reversal_of,
                    NULL AS reversed_by
             FROM purchase_lists pl
             JOIN board_revisions br ON br.id = pl.revision_id
             JOIN boards b ON b.id = br.board_id
             LEFT JOIN purchase_lines pu ON pu.purchase_list_id = pl.id
             WHERE ?1 IS NULL
                OR b.name LIKE ?1
                OR br.name LIKE ?1
                OR pl.status LIKE ?1
                OR CAST(pl.id AS TEXT) LIKE ?1
             GROUP BY pl.id, b.name, br.name, pl.status, pl.created_at
         ) events
         WHERE ?2 IS NULL OR event_type = ?2",
        catalog::PART_SEARCH_PREDICATE
    );
    let total: i64 = connection
        .query_row(
            &format!("SELECT COUNT(*) FROM ({base_sql})"),
            params![pattern.as_deref(), event_type.as_deref()],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let (limit, offset) = window.unwrap_or((-1, 0));
    let sql = format!(
        "{base_sql}
         ORDER BY created_at DESC, event_id DESC
         LIMIT ?3 OFFSET ?4"
    );
    let mut statement = connection.prepare(&sql).map_err(operation_error)?;
    let rows = statement
        .query_map(
            params![pattern.as_deref(), event_type.as_deref(), limit, offset],
            |row| {
                Ok(MovementRecord {
                    event_id: row.get(0)?,
                    event_type: row.get(1)?,
                    component: row.get(2)?,
                    quantity: row.get(3)?,
                    source: row.get(4)?,
                    destination: row.get(5)?,
                    status: row.get(6)?,
                    created_at: row.get(7)?,
                    purchase_list_id: row.get(8)?,
                    reversal_of: row.get(9)?,
                    reversed_by: row.get(10)?,
                })
            },
        )
        .map_err(operation_error)?;
    let records = rows
        .map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()?;
    Ok((records, usize::try_from(total).unwrap_or(0)))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn movement_records(
    connection: &Connection,
    search: Option<&str>,
    event_type: Option<&str>,
) -> Result<Vec<MovementRecord>> {
    movement_records_query(connection, search, event_type, None).map(|(records, _)| records)
}

pub(crate) fn movement_records_page(
    connection: &Connection,
    search: Option<&str>,
    event_type: Option<&str>,
    limit: usize,
    offset: usize,
) -> Result<(Vec<MovementRecord>, usize)> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let offset = i64::try_from(offset).unwrap_or(i64::MAX);
    movement_records_query(connection, search, event_type, Some((limit, offset)))
}

pub(crate) fn movement_feed(connection: &Connection, portuguese: bool) -> Result<String> {
    let records = movement_records(connection, None, None)?;
    if records.is_empty() {
        return Ok("No movements found".to_owned());
    }
    Ok(records
        .iter()
        .map(|record| {
            let purchase_list = record
                .purchase_list_id
                .map_or_else(|| "-".to_owned(), |id| id.to_string());
            let relation = if let Some(original_id) = record.reversal_of {
                format!(
                    "{} #{original_id}",
                    if portuguese {
                        "Estorno de"
                    } else {
                        "Reversal of"
                    }
                )
            } else if let Some(compensation_id) = record.reversed_by {
                format!(
                    "{} #{compensation_id}",
                    if portuguese {
                        "Estornado por"
                    } else {
                        "Reversed by"
                    }
                )
            } else {
                "-".to_owned()
            };
            format!(
                "{}\t{}\t{}\t{:.0}\t{}\t{}\t{}\t{}\t{}\t{}",
                record.event_id,
                record.event_type,
                record.component,
                record.quantity,
                record.source,
                record.destination,
                record.status,
                record.created_at,
                relation,
                purchase_list
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

pub(crate) fn reconcile(connection: &Connection) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, l.name, b.quantity_on_hand,
                    b.quantity_reserved, b.quantity_available,
                    COALESCE(SUM(sl.quantity_on_hand), 0)
             FROM stock_balances b
             JOIN parts p ON p.id = b.part_id
             JOIN locations l ON l.id = b.location_id
             LEFT JOIN stock_lots sl
               ON sl.part_id = b.part_id AND sl.location_id = b.location_id
             GROUP BY b.part_id, b.location_id
             ORDER BY p.part_number, l.name",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
            ))
        })
        .map_err(operation_error)?;
    let mut discrepancies = Vec::new();
    for row in rows {
        let (part, location, on_hand, reserved, available, lot_total) =
            row.map_err(operation_error)?;
        if (on_hand - lot_total).abs() > f64::EPSILON
            || (available - (on_hand - reserved)).abs() > f64::EPSILON
        {
            discrepancies.push(format!(
                "{part}\t{location}\tbalance_on_hand={on_hand:.0}\tlot_total={lot_total:.0}\
                 \treserved={reserved:.0}\tavailable={available:.0}"
            ));
        }
    }
    if discrepancies.is_empty() {
        Ok("Stock reconciliation OK".to_owned())
    } else {
        Ok(format!(
            "Stock reconciliation found {} discrepancy(ies)\n{}",
            discrepancies.len(),
            discrepancies.join("\n")
        ))
    }
}

pub(crate) fn validate_quantity(quantity: f64) -> Result<()> {
    if quantity.is_finite() && quantity > 0.0 {
        Ok(())
    } else {
        Err(AppError::Operation(
            "quantity must be a finite number greater than zero".to_owned(),
        ))
    }
}

fn validate_unit_cost(unit_cost: Option<f64>) -> Result<()> {
    if unit_cost.is_some_and(|cost| !cost.is_finite() || cost < 0.0) {
        Err(AppError::Operation(
            "unit cost must be a finite non-negative number".to_owned(),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn find_location(connection: &Connection, name: &str) -> Result<i64> {
    connection
        .query_row(
            "SELECT id FROM locations WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("location not found: {name}")))
}

fn find_or_create_location(connection: &Connection, name: &str) -> Result<i64> {
    connection
        .execute(
            "INSERT INTO locations (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
            params![name],
        )
        .map_err(operation_error)?;
    find_location(connection, name)
}

fn ensure_available(
    connection: &Connection,
    part_id: i64,
    location_id: i64,
    quantity: f64,
) -> Result<()> {
    let available: f64 = connection
        .query_row(
            "SELECT quantity_available FROM stock_balances
             WHERE part_id = ?1 AND location_id = ?2",
            params![part_id, location_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .unwrap_or(0.0);
    if available + f64::EPSILON < quantity {
        return Err(AppError::Operation(format!(
            "insufficient stock: requested {quantity:.3}, available {available:.3}"
        )));
    }
    Ok(())
}

pub(crate) fn consume_lots(
    connection: &Connection,
    part_id: i64,
    location_id: i64,
    mut quantity: f64,
) -> Result<f64> {
    let requested = quantity;
    let mut total_cost = 0.0;
    let mut statement = connection
        .prepare(
            "SELECT id, quantity_on_hand, COALESCE(unit_cost, 0) FROM stock_lots
             WHERE part_id = ?1 AND location_id = ?2 AND quantity_on_hand > 0
             ORDER BY received_at, id",
        )
        .map_err(operation_error)?;
    let lots = statement
        .query_map(params![part_id, location_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, f64>(2)?,
            ))
        })
        .map_err(operation_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(operation_error)?;

    for (lot_id, lot_quantity, unit_cost) in lots {
        if quantity <= f64::EPSILON {
            break;
        }
        let consumed = quantity.min(lot_quantity);
        total_cost += consumed * unit_cost;
        connection
            .execute(
                "UPDATE stock_lots SET quantity_on_hand = quantity_on_hand - ?1
                 WHERE id = ?2",
                params![consumed, lot_id],
            )
            .map_err(operation_error)?;
        quantity -= consumed;
    }
    if quantity > f64::EPSILON {
        return Err(AppError::Operation(
            "stock lots do not match the persisted balance".to_owned(),
        ));
    }
    Ok(if requested > f64::EPSILON {
        total_cost / requested
    } else {
        0.0
    })
}

fn transfer_lots(
    connection: &Connection,
    part_id: i64,
    source_id: i64,
    destination_id: i64,
    mut quantity: f64,
) -> Result<()> {
    let mut statement = connection
        .prepare(
            "SELECT id, lot_code, quantity_on_hand, unit_cost FROM stock_lots
             WHERE part_id = ?1 AND location_id = ?2 AND quantity_on_hand > 0
             ORDER BY received_at, id",
        )
        .map_err(operation_error)?;
    let lots = statement
        .query_map(params![part_id, source_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, Option<f64>>(3)?,
            ))
        })
        .map_err(operation_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(operation_error)?;

    for (lot_id, lot_code, lot_quantity, unit_cost) in lots {
        if quantity <= f64::EPSILON {
            break;
        }
        let moved = quantity.min(lot_quantity);
        connection
            .execute(
                "UPDATE stock_lots SET quantity_on_hand = quantity_on_hand - ?1
                 WHERE id = ?2",
                params![moved, lot_id],
            )
            .map_err(operation_error)?;
        connection
            .execute(
                "INSERT INTO stock_lots
                    (part_id, location_id, lot_code, quantity_on_hand, unit_cost)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![part_id, destination_id, lot_code, moved, unit_cost],
            )
            .map_err(operation_error)?;
        quantity -= moved;
    }
    if quantity > f64::EPSILON {
        return Err(AppError::Operation(
            "stock lots do not match the persisted balance".to_owned(),
        ));
    }
    Ok(())
}

pub(crate) fn upsert_balance(
    connection: &Connection,
    part_id: i64,
    location_id: i64,
    quantity_delta: f64,
) -> Result<()> {
    let updated = connection
        .execute(
            "UPDATE stock_balances
             SET quantity_on_hand = quantity_on_hand + ?1,
                 quantity_available = quantity_available + ?1,
                 updated_at = CURRENT_TIMESTAMP
             WHERE part_id = ?2 AND location_id = ?3",
            params![quantity_delta, part_id, location_id],
        )
        .map_err(operation_error)?;
    if updated == 0 {
        if quantity_delta < 0.0 {
            return Err(AppError::Operation(
                "cannot decrease a missing stock balance".to_owned(),
            ));
        }
        connection
            .execute(
                "INSERT INTO stock_balances
                    (part_id, location_id, quantity_on_hand, quantity_available)
                 VALUES (?1, ?2, ?3, ?3)",
                params![part_id, location_id, quantity_delta],
            )
            .map_err(operation_error)?;
    }
    Ok(())
}

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use rusqlite::Connection;

    use super::{
        StockImportInput, StockInInput, StockMoveInput, StockOutInput, apply_migration,
        apply_reversal_migration, delete_stock_balance, delete_stock_lot, history, import_stock,
        reconcile, report, reverse_stock_movement, stock, stock_in, stock_move, stock_out,
    };
    use crate::catalog::{
        PartInput, add_part, apply_migration as apply_catalog_migration, delete_part,
    };

    fn connection() -> Connection {
        let connection = Connection::open_in_memory().expect("database should open");
        apply_catalog_migration(&connection).expect("catalog schema should be created");
        apply_migration(&connection).expect("inventory schema should be created");
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-0001".to_owned(),
                company_part_number: "CMP-0001".to_owned(),
                manufacturer: "Texas Instruments".to_owned(),
                manufacturer_part_number: "LM7805".to_owned(),
                description: "Regulador linear 5 V".to_owned(),
                category: None,
                value: Some("5".to_owned()),
                unit: Some("V".to_owned()),
                footprint: None,
                symbol: None,
            },
        )
        .expect("part should be created");
        connection
    }

    #[test]
    fn receives_and_issues_stock() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "LM7805".to_owned(),
                quantity: 10.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.25),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        stock_out(
            &connection,
            &StockOutInput {
                part_identifier: "CMP-0001".to_owned(),
                quantity: 3.0,
                location: "Drawer A1".to_owned(),
                reason: "assembly".to_owned(),
            },
        )
        .expect("stock should be issued");

        let result = stock(&connection, Some("PART-0001")).expect("stock should be listed");
        assert!(result.contains('7'));
        assert!(result.contains("\t5\tV"));
        assert!(!result.contains("7.000"));
        assert!(!result.contains("\n\n"));
        let issue_cost: f64 = connection
            .query_row(
                "SELECT unit_cost FROM stock_movements WHERE movement_type = 'issue'",
                [],
                |row| row.get(0),
            )
            .expect("issue cost should be recorded");
        assert!((issue_cost - 0.25).abs() < f64::EPSILON);
        assert!(
            history(&connection, "PART-0001")
                .expect("history should be listed")
                .contains("movement=issue")
        );
    }

    #[test]
    fn imports_stock_from_csv_and_xml() {
        let connection = connection();
        let base =
            std::env::temp_dir().join(format!("partnest-stock-import-{}", std::process::id()));
        let csv_file = base.with_extension("csv");
        let xml_file = base.with_extension("xml");
        fs::write(
            &csv_file,
            "part_number,company_part_number,quantity,location,lot,unit_cost\n\
             PART-0001,CMP-0001,2,Drawer A,LOT-CSV,0.25\n\
             ,CMP-0001,1,Drawer C,LOT-CSV-2,0.30\n",
        )
        .expect("CSV should be written");
        fs::write(
            &xml_file,
            r#"<stock><item manufacturer_part_number="LM7805" quantity="3" location="Drawer B" lot="LOT-XML" unit_cost="0.30" /></stock>"#,
        )
        .expect("XML should be written");

        import_stock(
            &connection,
            &StockImportInput {
                file: csv_file.clone(),
            },
        )
        .expect("CSV should import");
        import_stock(
            &connection,
            &StockImportInput {
                file: xml_file.clone(),
            },
        )
        .expect("XML should import");

        let result = stock(&connection, Some("PART-0001")).expect("stock should be listed");
        assert!(result.contains("Drawer A"));
        assert!(result.contains("Drawer C"));
        assert!(result.contains("Drawer B"));
        fs::remove_file(csv_file).expect("CSV should be removed");
        fs::remove_file(xml_file).expect("XML should be removed");
    }

    #[test]
    fn trims_quotes_and_whitespace_from_stock_import_path() {
        let connection = connection();
        let file = std::env::temp_dir().join(format!(
            "partnest-stock-import-quoted-{}.csv",
            std::process::id()
        ));
        fs::write(
            &file,
            "part_number,quantity,location\nPART-0001,2,Drawer A\n",
        )
        .expect("CSV should be written");

        let entered_path = format!(" \"{}\" ", file.display());
        import_stock(
            &connection,
            &StockImportInput {
                file: PathBuf::from(entered_path),
            },
        )
        .expect("quoted CSV path should import");

        assert!(
            stock(&connection, Some("PART-0001"))
                .expect("stock should be listed")
                .contains("Drawer A")
        );
        fs::remove_file(file).expect("CSV should be removed");
    }

    #[test]
    fn stock_import_is_atomic_when_a_row_is_invalid() {
        let connection = connection();
        let file = std::env::temp_dir().join(format!(
            "partnest-stock-import-invalid-{}.csv",
            std::process::id()
        ));
        fs::write(
            &file,
            "part_number,quantity,location\nPART-0001,2,Drawer A\nUNKNOWN,1,Drawer B\n",
        )
        .expect("CSV should be written");

        assert!(import_stock(&connection, &StockImportInput { file: file.clone() },).is_err());
        assert_eq!(
            stock(&connection, Some("PART-0001")).expect("stock should be listed"),
            "No stock found"
        );
        fs::remove_file(file).expect("CSV should be removed");
    }

    #[test]
    fn reports_stock_quantity_and_value() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 10.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.25),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        let result = report(&connection).expect("stock report should be generated");
        assert!(result.contains("part\ton_hand\treserved\tavailable\tvalue"));
        assert!(result.contains("PART-0001\t10\t0\t10\t2.50"));
        assert!(result.contains("TOTAL\t10\t0\t10\t2.50"));
    }

    #[test]
    fn rejects_issue_above_available_quantity_atomically() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 2.0,
                location: "Drawer A1".to_owned(),
                lot: None,
                unit_cost: None,
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");

        let error = stock_out(
            &connection,
            &StockOutInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 3.0,
                location: "Drawer A1".to_owned(),
                reason: "assembly".to_owned(),
            },
        )
        .expect_err("insufficient stock should fail");
        assert!(error.to_string().contains("insufficient stock"));
        assert!(
            stock(&connection, None)
                .expect("stock should be listed")
                .contains('2')
        );
    }

    #[test]
    fn transfers_stock_and_preserves_total_quantity() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 5.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: None,
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        stock_move(
            &connection,
            &StockMoveInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 2.0,
                from: "Drawer A1".to_owned(),
                to: "Bench".to_owned(),
            },
        )
        .expect("stock should be transferred");

        let result = stock(&connection, None).expect("stock should be listed");
        assert!(result.contains("Drawer A1\t3"));
        assert!(result.contains("Bench\t2"));
    }

    #[test]
    fn reconciles_balances_and_reports_discrepancies() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 5.0,
                location: "Drawer A1".to_owned(),
                lot: None,
                unit_cost: None,
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        assert_eq!(
            reconcile(&connection).expect("reconciliation should work"),
            "Stock reconciliation OK"
        );
        connection
            .execute(
                "UPDATE stock_balances SET quantity_on_hand = 4,
                 quantity_available = 4",
                [],
            )
            .expect("balance should be changed");
        assert!(
            reconcile(&connection)
                .expect("reconciliation should work")
                .contains("discrepancy")
        );
    }

    #[test]
    fn deletes_empty_lots_and_balances_after_issuing_stock() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 3.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.5),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        let error = delete_stock_lot(&connection, 1).expect_err("positive lot should not delete");
        assert!(error.to_string().contains("still has"));

        let error = delete_stock_balance(&connection, "PART-0001", "Drawer A1")
            .expect_err("positive balance should not delete");
        assert!(error.to_string().contains("remaining quantity"));

        stock_out(
            &connection,
            &StockOutInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 3.0,
                location: "Drawer A1".to_owned(),
                reason: "assembly".to_owned(),
            },
        )
        .expect("stock should be issued");
        delete_stock_lot(&connection, 1).expect("empty lot should be deleted");
        delete_stock_balance(&connection, "PART-0001", "Drawer A1")
            .expect("empty balance should be deleted");
        assert_eq!(
            stock(&connection, None).expect("stock should be listed"),
            "No stock found"
        );
    }

    #[test]
    fn reverses_movements_with_compensating_entries() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 5.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.5),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        stock_out(
            &connection,
            &StockOutInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 2.0,
                location: "Drawer A1".to_owned(),
                reason: "assembly".to_owned(),
            },
        )
        .expect("stock should be issued");

        let message =
            reverse_stock_movement(&connection, 2).expect("issue movement should be reversed");
        assert!(message.contains("Reversed stock movement 2"));
        assert!(message.contains("compensating movement 3"));
        let result = stock(&connection, Some("PART-0001")).expect("stock should be listed");
        assert!(result.contains("Drawer A1\t5\t0\t5"), "{result}");
        let original: (String, Option<i64>) = connection
            .query_row(
                "SELECT movement_type, reversal_of FROM stock_movements WHERE id = 2",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("original movement should remain");
        assert_eq!(original, ("issue".to_owned(), None));
        let compensation: (String, Option<i64>, Option<String>) = connection
            .query_row(
                "SELECT movement_type, reversal_of, reason FROM stock_movements WHERE id = 3",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("compensating movement should exist");
        assert_eq!(
            compensation,
            ("receipt".to_owned(), Some(2), Some("assembly".to_owned()))
        );
        let error = reverse_stock_movement(&connection, 2)
            .expect_err("already reversed movement should be rejected");
        assert!(error.to_string().contains("already reversed by movement 3"));
        let error = reverse_stock_movement(&connection, 3)
            .expect_err("compensating movement should be rejected");
        assert!(error.to_string().contains("compensating entry"));

        let error = delete_part(&connection, "PART-0001")
            .expect_err("part with stock history should not delete");
        assert!(error.to_string().contains("stock"), "{error}");

        reverse_stock_movement(&connection, 1).expect("receipt movement should be reversed");
        let result = stock(&connection, Some("PART-0001")).expect("stock should be listed");
        assert!(result.contains("Drawer A1\t0\t0\t0"), "{result}");
        let history_text = history(&connection, "PART-0001").expect("history should be listed");
        assert_eq!(history_text.matches("movement=").count(), 4);
        assert!(history_text.contains("reversal_of=1"), "{history_text}");
        assert!(history_text.contains("reversed_by=3"), "{history_text}");
        connection
            .execute(
                "INSERT INTO stock_movements
                    (part_id, destination_location_id, quantity, movement_type, source)
                 SELECT part_id, destination_location_id, quantity, 'receipt', 'purchase-list:7'
                 FROM stock_movements WHERE id = 1",
                [],
            )
            .expect("purchase receipt fixture should insert");
        let purchase_id = connection.last_insert_rowid();
        let error = reverse_stock_movement(&connection, purchase_id)
            .expect_err("purchase receipt should not reverse");
        assert!(error.to_string().contains("purchase receipts"));
    }

    #[test]
    fn reverses_transfer_with_opposite_compensating_transfer() {
        let connection = connection();
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 4.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.25),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        stock_move(
            &connection,
            &StockMoveInput {
                part_identifier: "PART-0001".to_owned(),
                quantity: 2.0,
                from: "Drawer A1".to_owned(),
                to: "Shelf".to_owned(),
            },
        )
        .expect("stock should move");

        reverse_stock_movement(&connection, 2).expect("transfer should reverse");
        let result = stock(&connection, Some("PART-0001")).expect("stock should be listed");
        assert!(result.contains("Drawer A1\t4\t0\t4"), "{result}");
        assert!(result.contains("Shelf\t0\t0\t0"), "{result}");
        let compensation: (String, i64, i64, Option<i64>) = connection
            .query_row(
                "SELECT movement_type, source_location_id, destination_location_id,
                        reversal_of
                 FROM stock_movements WHERE id = 3",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("compensating transfer should exist");
        assert_eq!(compensation, ("transfer".to_owned(), 2, 1, Some(2)));
    }

    #[test]
    fn reversal_migration_adds_column_and_unique_index_to_old_schema() {
        let connection = Connection::open_in_memory().expect("database should open");
        apply_catalog_migration(&connection).expect("catalog schema should be created");
        connection
            .execute_batch(
                "CREATE TABLE stock_movements (
                    id INTEGER PRIMARY KEY,
                    part_id INTEGER NOT NULL REFERENCES parts(id),
                    source_location_id INTEGER REFERENCES locations(id),
                    destination_location_id INTEGER REFERENCES locations(id),
                    quantity REAL NOT NULL CHECK (quantity > 0),
                    movement_type TEXT NOT NULL,
                    reason TEXT,
                    source TEXT,
                    unit_cost REAL,
                    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
                );",
            )
            .expect("old schema should be created");
        apply_reversal_migration(&connection).expect("migration should apply");
        let has_column: bool = connection
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM pragma_table_info('stock_movements')
                    WHERE name = 'reversal_of'
                )",
                [],
                |row| row.get(0),
            )
            .expect("column check should work");
        assert!(has_column);
        let has_index: bool = connection
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM sqlite_master
                    WHERE type = 'index' AND name = 'idx_stock_movements_reversal_of'
                )",
                [],
                |row| row.get(0),
            )
            .expect("index check should work");
        assert!(has_index);
        apply_reversal_migration(&connection).expect("migration should be idempotent");
    }
}
