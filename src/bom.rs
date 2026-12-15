use std::{borrow::Cow, collections::HashMap, fmt::Write as _, fs::File, path::PathBuf};

use csv::{ReaderBuilder, StringRecord};
use quick_xml::{Reader, events::Event};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{AppError, Result, catalog, inventory};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BoardInput {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubstituteInput {
    pub(crate) bom_line_id: i64,
    pub(crate) substitute_identifier: String,
    pub(crate) note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BomImportInput {
    pub(crate) board: String,
    pub(crate) revision: String,
    pub(crate) file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BomXmlImportInput {
    pub(crate) board: String,
    pub(crate) revision: String,
    pub(crate) file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct XmlBomLine {
    reference: String,
    identifier: String,
    description: Option<String>,
    dnp: bool,
}

pub(crate) fn apply_substitute_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS bom_substitutes (
                id INTEGER PRIMARY KEY,
                bom_line_id INTEGER NOT NULL REFERENCES bom_lines(id) ON DELETE CASCADE,
                substitute_part_id INTEGER NOT NULL REFERENCES parts(id),
                note TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                UNIQUE(bom_line_id, substitute_part_id)
            );",
        )
        .map_err(operation_error)
}

pub(crate) fn add_substitute(connection: &Connection, input: &SubstituteInput) -> Result<String> {
    let part_id = catalog::find_part_id(connection, &input.substitute_identifier)?;
    let inserted = connection
        .execute(
            "INSERT INTO bom_substitutes (bom_line_id, substitute_part_id, note)
             VALUES (?1, ?2, ?3)",
            params![input.bom_line_id, part_id, input.note],
        )
        .map_err(operation_error)?;
    if inserted == 0 {
        return Err(AppError::Operation("substitute was not added".to_owned()));
    }
    Ok(format!(
        "Added substitute {} to BOM line {}",
        input.substitute_identifier, input.bom_line_id
    ))
}

#[derive(Debug, Clone, PartialEq)]
struct BomRequirement {
    line_id: i64,
    identifier: String,
    part_id: Option<i64>,
    quantity: f64,
    expected_loss: f64,
    dnp: bool,
    available: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PurchaseReceiptInput {
    pub(crate) purchase_list_id: i64,
    pub(crate) part_identifier: String,
    pub(crate) quantity: f64,
    pub(crate) location: String,
    pub(crate) lot: Option<String>,
    pub(crate) unit_cost: Option<f64>,
}

pub(crate) fn apply_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            CREATE TABLE IF NOT EXISTS boards (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                description TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS board_revisions (
                id INTEGER PRIMARY KEY,
                board_id INTEGER NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                source_file TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                UNIQUE(board_id, name)
            );

            CREATE TABLE IF NOT EXISTS bom_lines (
                id INTEGER PRIMARY KEY,
                revision_id INTEGER NOT NULL REFERENCES board_revisions(id) ON DELETE CASCADE,
                reference TEXT NOT NULL,
                part_id INTEGER REFERENCES parts(id),
                identifier TEXT NOT NULL,
                description TEXT,
                quantity REAL NOT NULL CHECK(quantity > 0),
                dnp INTEGER NOT NULL DEFAULT 0 CHECK(dnp IN (0, 1)),
                expected_loss REAL NOT NULL DEFAULT 0 CHECK(expected_loss >= 0),
                UNIQUE(revision_id, reference)
            );

            CREATE TABLE IF NOT EXISTS purchase_lists (
                id INTEGER PRIMARY KEY,
                revision_id INTEGER NOT NULL REFERENCES board_revisions(id),
                build_order_id INTEGER,
                status TEXT NOT NULL DEFAULT 'waiting',
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS purchase_lines (
                id INTEGER PRIMARY KEY,
                purchase_list_id INTEGER NOT NULL REFERENCES purchase_lists(id) ON DELETE CASCADE,
                part_id INTEGER REFERENCES parts(id),
                identifier TEXT NOT NULL,
                required_quantity REAL NOT NULL,
                available_quantity REAL NOT NULL,
                missing_quantity REAL NOT NULL,
                received_quantity REAL NOT NULL DEFAULT 0,
                reason TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_bom_lines_revision ON bom_lines(revision_id);
            CREATE INDEX IF NOT EXISTS idx_purchase_lines_list ON purchase_lines(purchase_list_id);
            CREATE TABLE IF NOT EXISTS bom_substitutes (
                id INTEGER PRIMARY KEY,
                bom_line_id INTEGER NOT NULL REFERENCES bom_lines(id) ON DELETE CASCADE,
                substitute_part_id INTEGER NOT NULL REFERENCES parts(id),
                note TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                UNIQUE(bom_line_id, substitute_part_id)
            );
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn apply_purchase_build_link_migration(connection: &Connection) -> Result<()> {
    let has_build_order: bool = connection
        .query_row(
            "SELECT EXISTS(
               SELECT 1 FROM pragma_table_info('purchase_lists')
               WHERE name = 'build_order_id'
             )",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if has_build_order {
        return Ok(());
    }
    connection
        .execute(
            "ALTER TABLE purchase_lists ADD COLUMN build_order_id INTEGER",
            [],
        )
        .map(|_| ())
        .map_err(operation_error)
}

pub(crate) fn apply_purchase_receiving_migration(connection: &Connection) -> Result<()> {
    let has_status: bool = connection
        .query_row(
            "SELECT EXISTS(
               SELECT 1 FROM pragma_table_info('purchase_lists')
               WHERE name = 'status'
             )",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if has_status {
        connection
            .execute(
                "UPDATE purchase_lists SET status = 'executed'
                 WHERE status IN ('received', 'executed')",
                [],
            )
            .map_err(operation_error)?;
        connection
            .execute(
                "UPDATE purchase_lists SET status = 'waiting'
                 WHERE status IN ('open', 'partial', 'waiting')",
                [],
            )
            .map_err(operation_error)?;
    }
    let has_received_quantity = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM pragma_table_info('purchase_lines')
                WHERE name = 'received_quantity'
            )",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(operation_error)?;
    if !has_received_quantity {
        connection
            .execute(
                "ALTER TABLE purchase_lines
                 ADD COLUMN received_quantity REAL NOT NULL DEFAULT 0",
                [],
            )
            .map_err(operation_error)?;
    }
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS purchase_receipts (
                id INTEGER PRIMARY KEY,
                purchase_list_id INTEGER NOT NULL REFERENCES purchase_lists(id),
                purchase_line_id INTEGER NOT NULL REFERENCES purchase_lines(id),
                part_id INTEGER NOT NULL REFERENCES parts(id),
                quantity REAL NOT NULL CHECK(quantity > 0),
                location TEXT NOT NULL,
                lot_code TEXT,
                unit_cost REAL CHECK(unit_cost IS NULL OR unit_cost >= 0),
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            CREATE INDEX IF NOT EXISTS idx_purchase_receipts_list
                ON purchase_receipts(purchase_list_id);
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn create_board(connection: &Connection, input: &BoardInput) -> Result<String> {
    connection
        .execute(
            "INSERT INTO boards (name, description) VALUES (?1, ?2)",
            params![input.name, input.description],
        )
        .map_err(operation_error)?;
    Ok(format!("Created board {}", input.name))
}

pub(crate) fn list_boards(connection: &Connection) -> Result<String> {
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
    let rows = statement
        .query_map([], |row| {
            Ok(format!(
                "{}\t{}\t{}\t{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?
            ))
        })
        .map_err(operation_error)?;
    rows.map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()
        .map(|lines| lines.join("\n"))
}

pub(crate) fn contents(connection: &Connection, board: &str, revision: &str) -> Result<String> {
    let revision_id = find_revision_id(connection, board, revision)?;
    let mut statement = connection
        .prepare(
            "SELECT bl.reference, bl.identifier, COALESCE(bl.description, ''),
                    bl.quantity, bl.dnp, bl.expected_loss
             FROM bom_lines bl
             WHERE bl.revision_id = ?1
             ORDER BY bl.reference",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![revision_id], |row| {
            Ok(format!(
                "{}\t{}\t{}\t{:.0}\t{}\t{:.0}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, f64>(5)?
            ))
        })
        .map_err(operation_error)?;
    let mut output = format!("board={board}\nrevision={revision}\n\nbom lines\n");
    let mut count = 0;
    for row in rows {
        output.push_str(&row.map_err(operation_error)?);
        output.push('\n');
        count += 1;
    }
    if count == 0 {
        return Err(AppError::Operation(format!(
            "BOM has no lines: {board} {revision}"
        )));
    }
    Ok(output.trim_end().to_owned())
}

pub(crate) fn import_bom(connection: &Connection, input: &BomImportInput) -> Result<String> {
    let board_id = find_board_id(connection, &input.board)?;
    let revision_id = ensure_revision(connection, board_id, &input.revision)?;
    ensure_revision_editable(connection, revision_id)?;
    let file = File::open(&input.file).map_err(operation_error)?;
    let mut reader = ReaderBuilder::new().flexible(true).from_reader(file);
    let headers = reader.headers().map_err(operation_error)?.clone();
    let header_map = HeaderMap::new(&headers);
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM bom_lines WHERE revision_id = ?1",
            params![revision_id],
        )
        .map_err(operation_error)?;

    let mut imported = 0_u64;
    for record in reader.records() {
        let record = record.map_err(operation_error)?;
        let references = header_map.value(&record, &["reference", "references"]);
        let references = references
            .map(split_references)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| AppError::Operation("BOM row is missing Reference".to_owned()))?;
        let quantity = header_map
            .value(&record, &["quantity", "qty"])
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or_else(|| usize_to_f64(references.len()));
        if !quantity.is_finite() || quantity <= 0.0 {
            return Err(AppError::Operation(
                "BOM quantity must be greater than zero".to_owned(),
            ));
        }

        let dnp = header_map
            .value(&record, &["dnp", "donotpopulate", "do_not_populate"])
            .is_some_and(is_true);
        let identifier = header_map
            .value(
                &record,
                &[
                    "mpn",
                    "manufacturerpartnumber",
                    "companypartnumber",
                    "partnumber",
                    "value",
                ],
            )
            .unwrap_or("unknown")
            .to_owned();
        let description = header_map.value(&record, &["description", "comment"]);
        let part_id = catalog::find_part_id_optional(&transaction, &identifier)?;
        for reference in references {
            transaction
                .execute(
                    "INSERT INTO bom_lines
                        (revision_id, reference, part_id, identifier, description, quantity, dnp)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        revision_id,
                        reference,
                        part_id,
                        identifier,
                        description,
                        quantity / references_count(&record, &header_map),
                        i64::from(dnp)
                    ],
                )
                .map_err(operation_error)?;
            imported += 1;
        }
    }
    transaction
        .execute(
            "UPDATE board_revisions SET source_file = ?1 WHERE id = ?2",
            params![input.file.to_string_lossy(), revision_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;

    Ok(format!(
        "Imported {imported} BOM line(s) into {} revision {}",
        input.board, input.revision
    ))
}

pub(crate) fn import_bom_xml(connection: &Connection, input: &BomXmlImportInput) -> Result<String> {
    let content = std::fs::read_to_string(&input.file).map_err(operation_error)?;
    let lines = parse_kicad_xml(&content)?;
    let board_id = find_board_id(connection, &input.board)?;
    let revision_id = ensure_revision(connection, board_id, &input.revision)?;
    ensure_revision_editable(connection, revision_id)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    transaction
        .execute(
            "DELETE FROM bom_lines WHERE revision_id = ?1",
            params![revision_id],
        )
        .map_err(operation_error)?;
    for line in &lines {
        let part_id = catalog::find_part_id_optional(&transaction, &line.identifier)?;
        transaction
            .execute(
                "INSERT INTO bom_lines
                    (revision_id, reference, part_id, identifier, description, quantity, dnp)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
                params![
                    revision_id,
                    line.reference,
                    part_id,
                    line.identifier,
                    line.description,
                    i64::from(line.dnp)
                ],
            )
            .map_err(operation_error)?;
    }
    transaction
        .execute(
            "UPDATE board_revisions SET source_file = ?1 WHERE id = ?2",
            params![input.file.to_string_lossy(), revision_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Imported {} BOM line(s) from XML into {} revision {}",
        lines.len(),
        input.board,
        input.revision
    ))
}

fn parse_kicad_xml(content: &str) -> Result<Vec<XmlBomLine>> {
    let mut reader = Reader::from_str(content);
    reader.config_mut().trim_text(true);
    let mut lines = Vec::new();
    let mut current: Option<(String, HashMap<String, String>)> = None;
    let mut current_tag = String::new();
    loop {
        match reader.read_event().map_err(operation_error)? {
            Event::Start(event) if event.name().as_ref() == b"comp" => {
                let reference = xml_attribute(&event, b"ref").ok_or_else(|| {
                    AppError::Operation("KiCad XML component has no ref".to_owned())
                })?;
                current = Some((reference, HashMap::new()));
            }
            Event::Start(event) if current.is_some() => {
                current_tag = if event.name().as_ref() == b"field" {
                    xml_attribute(&event, b"name").unwrap_or_else(|| "field".to_owned())
                } else {
                    String::from_utf8_lossy(event.name().as_ref()).into_owned()
                };
            }
            Event::Text(text) if current.is_some() && !current_tag.is_empty() => {
                let value = text.unescape().map_err(operation_error)?.into_owned();
                if let Some((_, fields)) = &mut current {
                    fields.insert(current_tag.clone(), value);
                }
            }
            Event::End(event) if event.name().as_ref() == b"comp" => {
                if let Some((reference, fields)) = current.take() {
                    let identifier = ["mpn", "MPN", "Manufacturer Part Number", "value"]
                        .iter()
                        .find_map(|key| fields.get(*key))
                        .cloned()
                        .unwrap_or_else(|| "unknown".to_owned());
                    let dnp = ["dnp", "DNP", "do_not_populate"]
                        .iter()
                        .any(|key| fields.get(*key).is_some_and(|value| is_true(value)));
                    lines.push(XmlBomLine {
                        reference,
                        identifier,
                        description: fields.get("value").cloned(),
                        dnp,
                    });
                }
                current_tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if lines.is_empty() {
        return Err(AppError::Operation(
            "KiCad XML contains no components".to_owned(),
        ));
    }
    Ok(lines)
}

fn xml_attribute(event: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    event
        .attributes()
        .filter_map(std::result::Result::ok)
        .find_map(|attribute| {
            (attribute.key.as_ref() == name)
                .then(|| attribute.unescape_value().ok().map(Cow::into_owned))
                .flatten()
        })
}

pub(crate) fn check_bom(connection: &Connection, board: &str, revision: &str) -> Result<String> {
    let requirements = requirements(connection, board, revision)?;
    let mut output = String::new();
    let mut buildable = f64::INFINITY;
    for requirement in requirements {
        if requirement.dnp {
            continue;
        }
        let required = requirement.quantity + requirement.expected_loss;
        let missing = (required - requirement.available).max(0.0);
        let possible = if required > 0.0 {
            (requirement.available / required).floor()
        } else {
            f64::INFINITY
        };
        buildable = buildable.min(possible);
        if missing > 0.0 || requirement.part_id.is_none() {
            let _ = writeln!(
                output,
                "{}\trequired={required:.3}\tavailable={:.3}\tmissing={missing:.3}",
                requirement.identifier, requirement.available
            );
        }
    }
    if buildable.is_infinite() {
        buildable = 0.0;
    }
    let _ = write!(output, "buildable={buildable:.0}");
    Ok(output)
}

pub(crate) fn report(connection: &Connection, board: &str, revision: &str) -> Result<String> {
    let revision_id = find_revision_id(connection, board, revision)?;
    let mut statement = connection
        .prepare(
            "SELECT bl.identifier,
                    SUM(CASE WHEN bl.dnp = 0
                        THEN bl.quantity + bl.expected_loss ELSE 0 END),
                    COALESCE((
                        SELECT SUM(sl.quantity_on_hand * COALESCE(sl.unit_cost, 0))
                               / NULLIF(SUM(sl.quantity_on_hand), 0)
                        FROM stock_lots sl
                        WHERE sl.part_id = bl.part_id
                    ), 0)
             FROM bom_lines bl
             WHERE bl.revision_id = ?1
             GROUP BY bl.identifier, bl.part_id
             ORDER BY bl.identifier",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![revision_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, f64>(2)?,
            ))
        })
        .map_err(operation_error)?;
    let mut output = format!("board={board}\trevision={revision}\n");
    output.push_str("identifier\trequired\testimated_cost\n");
    let mut count = 0;
    let mut total_cost = 0.0;
    for row in rows {
        let (identifier, required, unit_cost) = row.map_err(operation_error)?;
        let cost = required * unit_cost;
        count += 1;
        total_cost += cost;
        writeln!(output, "{identifier}\t{required:.0}\t{cost:.2}").map_err(operation_error)?;
    }
    if count == 0 {
        return Err(AppError::Operation(format!(
            "BOM has no lines: {board} {revision}"
        )));
    }
    writeln!(output, "TOTAL\t-\t{total_cost:.2}").map_err(operation_error)?;
    Ok(output.trim_end().to_owned())
}

pub(crate) fn create_purchase_list(
    connection: &Connection,
    board: &str,
    revision: &str,
) -> Result<String> {
    create_purchase_list_for_quantity(connection, board, revision, 1.0)
}

pub(crate) fn create_purchase_list_for_quantity(
    connection: &Connection,
    board: &str,
    revision: &str,
    quantity: f64,
) -> Result<String> {
    create_purchase_list_for_order(connection, board, revision, quantity, None)
}

pub(crate) fn create_purchase_list_for_order(
    connection: &Connection,
    board: &str,
    revision: &str,
    quantity: f64,
    build_order_id: Option<i64>,
) -> Result<String> {
    inventory::validate_quantity(quantity)?;
    let revision_id = find_revision_id(connection, board, revision)?;
    let requirements = requirements(connection, board, revision)?;
    let has_missing = requirements.iter().any(|requirement| {
        !requirement.dnp
            && ((requirement.quantity + requirement.expected_loss) * quantity
                - requirement.available)
                > f64::EPSILON
    });
    if !has_missing {
        return Ok("No purchase list needed: stock is sufficient".to_owned());
    }
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let list_id = transaction
        .query_row(
            "INSERT INTO purchase_lists (revision_id, build_order_id, status)
             VALUES (?1, ?2, 'waiting') RETURNING id",
            params![revision_id, build_order_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(operation_error)?;
    let mut lines = 0_u64;
    for requirement in requirements {
        if requirement.dnp {
            continue;
        }

        let required = (requirement.quantity + requirement.expected_loss) * quantity;
        let missing = (required - requirement.available).max(0.0);
        transaction
            .execute(
                "INSERT INTO purchase_lines
                    (purchase_list_id, part_id, identifier, required_quantity,
                     available_quantity, missing_quantity, reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    list_id,
                    requirement.part_id,
                    requirement.identifier,
                    required,
                    requirement.available,
                    missing,
                    if missing > 0.0 {
                        "shortage"
                    } else {
                        "already available"
                    }
                ],
            )
            .map_err(operation_error)?;
        lines += 1;
    }
    transaction.commit().map_err(operation_error)?;

    Ok(format!(
        "Created purchase list {list_id} with {lines} line(s)"
    ))
}

pub(crate) fn create_manual_purchase_list(
    connection: &Connection,
    part_identifier: &str,
    quantity: f64,
    reason: Option<&str>,
) -> Result<String> {
    inventory::validate_quantity(quantity)?;
    let part_id = catalog::find_part_id(connection, part_identifier)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO boards (name, description)
             VALUES ('__manual_purchasing__', 'Internal container for manual purchase lists')
             ON CONFLICT(name) DO NOTHING",
            [],
        )
        .map_err(operation_error)?;
    let board_id: i64 = transaction
        .query_row(
            "SELECT id FROM boards WHERE name = '__manual_purchasing__'",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO board_revisions (board_id, name, source_file)
             VALUES (?1, '__manual__', 'manual purchase list')
             ON CONFLICT(board_id, name) DO NOTHING",
            params![board_id],
        )
        .map_err(operation_error)?;
    let revision_id: i64 = transaction
        .query_row(
            "SELECT id FROM board_revisions
             WHERE board_id = ?1 AND name = '__manual__'",
            params![board_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let list_id: i64 = transaction
        .query_row(
            "INSERT INTO purchase_lists (revision_id) VALUES (?1) RETURNING id",
            params![revision_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO purchase_lines
                (purchase_list_id, part_id, identifier, required_quantity,
                 available_quantity, missing_quantity, reason)
             SELECT ?1, id, part_number, ?2, 0, ?2, ?3
             FROM parts WHERE id = ?4",
            params![list_id, quantity, reason.unwrap_or("manual"), part_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Created manual purchase list {list_id}"))
}

pub(crate) fn show_purchase_list(connection: &Connection, list_id: i64) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT pl.id, pl.identifier, pl.required_quantity, pl.available_quantity,
                    pl.missing_quantity, pl.received_quantity,
                    COALESCE(pl.reason, '')
             FROM purchase_lines pl
             WHERE pl.purchase_list_id = ?1
             ORDER BY pl.id",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![list_id], |row| {
            Ok(format!(
                "line={}\t{}\trequired={:.0}\tavailable={:.0}\tmissing={:.0}\treceived={:.0}\t{}",
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, String>(6)?
            ))
        })
        .map_err(operation_error)?;
    let mut output = String::new();
    for row in rows {
        let row = row.map_err(operation_error)?;
        let mut columns = row.split('\t');
        let line_id = columns.next().unwrap_or("-");
        let identifier = columns.next().unwrap_or("-");
        let required = columns.next().unwrap_or("-");
        let available = columns.next().unwrap_or("-");
        let missing = columns.next().unwrap_or("-");
        let received = columns.next().unwrap_or("-");
        let reason = columns.next().unwrap_or("-");
        if !output.is_empty() {
            output.push_str("\n\n");
        }
        let _ = write!(
            output,
            "line={line_id}\ncomponent={identifier}\n{required}\n{available}\n{missing}\n{received}\nreason={reason}",
        );
    }
    if output.is_empty() {
        return Err(AppError::Operation(format!(
            "purchase list not found or has no lines: {list_id}"
        )));
    }
    let status: String = connection
        .query_row(
            "SELECT status FROM purchase_lists WHERE id = ?1",
            params![list_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("purchase list not found: {list_id}")))?;
    Ok(format!(
        "list={list_id}\nstate={}\n\n{}",
        match status.as_str() {
            "executed" | "received" => "executed",
            _ => "waiting",
        },
        output.trim_end()
    ))
}

pub(crate) fn update_purchase_line(
    connection: &Connection,
    list_id: i64,
    line_id: i64,
    required_quantity: f64,
) -> Result<String> {
    inventory::validate_quantity(required_quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let status: String = transaction
        .query_row(
            "SELECT status FROM purchase_lists WHERE id = ?1",
            params![list_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("purchase list not found: {list_id}")))?;
    if status != "waiting" {
        return Err(AppError::Operation(
            "executed purchase lists cannot be edited".to_owned(),
        ));
    }
    let received: f64 = transaction
        .query_row(
            "SELECT received_quantity
             FROM purchase_lines
             WHERE id = ?1 AND purchase_list_id = ?2",
            params![line_id, list_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| {
            AppError::Operation(format!(
                "purchase line {line_id} not found in purchase list {list_id}"
            ))
        })?;
    if required_quantity + f64::EPSILON < received {
        return Err(AppError::Operation(
            "required quantity cannot be lower than received quantity".to_owned(),
        ));
    }
    let changed = transaction
        .execute(
            "UPDATE purchase_lines
             SET required_quantity = ?1,
                 missing_quantity = MAX(?1 - available_quantity, 0)
             WHERE id = ?2 AND purchase_list_id = ?3",
            params![required_quantity, line_id, list_id],
        )
        .map_err(operation_error)?;
    if changed == 0 {
        return Err(AppError::Operation(
            "purchase line was not updated".to_owned(),
        ));
    }
    transaction
        .execute(
            "UPDATE purchase_lists SET status = CASE
                WHEN NOT EXISTS (
                    SELECT 1 FROM purchase_lines
                    WHERE purchase_list_id = ?1
                      AND received_quantity < missing_quantity
                ) THEN 'executed'
                ELSE 'waiting'
              END
             WHERE id = ?1",
            params![list_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Updated purchase line {line_id} in list {list_id}"))
}

pub(crate) fn update_purchase_status(
    connection: &Connection,
    list_id: i64,
    status: &str,
) -> Result<String> {
    if !matches!(status, "waiting" | "executed") {
        return Err(AppError::Operation(
            "purchase list status must be waiting or executed".to_owned(),
        ));
    }
    let changed = connection
        .execute(
            "UPDATE purchase_lists SET status = ?1 WHERE id = ?2",
            params![status, list_id],
        )
        .map_err(operation_error)?;
    if changed == 0 {
        return Err(AppError::Operation(format!(
            "purchase list not found: {list_id}"
        )));
    }
    Ok(format!(
        "Updated purchase list {list_id} status to {status}"
    ))
}

pub(crate) fn delete_purchase_list(connection: &Connection, list_id: i64) -> Result<String> {
    let can_delete = connection
        .query_row(
            "SELECT status = 'waiting'
                    AND NOT EXISTS (
                        SELECT 1 FROM purchase_receipts
                        WHERE purchase_list_id = purchase_lists.id
                    )
             FROM purchase_lists
             WHERE id = ?1",
            params![list_id],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("purchase list not found: {list_id}")))?;
    if !can_delete {
        return Err(AppError::Operation(
            "executed or received purchase lists cannot be deleted".to_owned(),
        ));
    }
    connection
        .execute("DELETE FROM purchase_lists WHERE id = ?1", params![list_id])
        .map_err(operation_error)?;
    Ok(format!("Deleted purchase list {list_id}"))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn receive_purchase(
    connection: &Connection,
    input: &PurchaseReceiptInput,
) -> Result<String> {
    inventory::validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let line = transaction
        .query_row(
            "SELECT pl.id, pl.part_id, pl.identifier, pl.missing_quantity,
                    pl.received_quantity, p.part_number
             FROM purchase_lines pl
             LEFT JOIN parts p ON p.id = pl.part_id
             WHERE pl.purchase_list_id = ?1
               AND (pl.identifier = ?2 OR p.part_number = ?2)
             LIMIT 1",
            params![input.purchase_list_id, input.part_identifier],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| {
            AppError::Operation(format!(
                "purchase list {} has no line for {}",
                input.purchase_list_id, input.part_identifier
            ))
        })?;
    let part_id = line.1.ok_or_else(|| {
        AppError::Operation(format!(
            "purchase line {} is not linked to a catalog component",
            line.0
        ))
    })?;
    if input.quantity > line.3 - line.4 {
        return Err(AppError::Operation(format!(
            "receipt exceeds missing quantity: {:.3} available",
            (line.3 - line.4).max(0.0)
        )));
    }
    let canonical = line.5.unwrap_or(line.2);
    inventory::stock_in_transaction(
        &transaction,
        &inventory::StockInInput {
            part_identifier: canonical.clone(),
            quantity: input.quantity,
            location: input.location.clone(),
            lot: input.lot.clone(),
            unit_cost: input.unit_cost,
            source: format!("purchase-list:{}", input.purchase_list_id),
        },
    )?;
    transaction
        .execute(
            "INSERT INTO purchase_receipts
                (purchase_list_id, purchase_line_id, part_id, quantity,
                 location, lot_code, unit_cost)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                input.purchase_list_id,
                line.0,
                part_id,
                input.quantity,
                input.location,
                input.lot,
                input.unit_cost
            ],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "UPDATE purchase_lines
             SET received_quantity = received_quantity + ?1
             WHERE id = ?2",
            params![input.quantity, line.0],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "UPDATE purchase_lists
             SET status = CASE
                 WHEN NOT EXISTS (
                     SELECT 1 FROM purchase_lines
                     WHERE purchase_list_id = ?1
                       AND received_quantity < missing_quantity
                 ) THEN 'executed'
                 ELSE 'waiting'
             END
             WHERE id = ?1",
            params![input.purchase_list_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Received {:.3} units of {} for purchase list {}",
        input.quantity, canonical, input.purchase_list_id
    ))
}

fn requirements(
    connection: &Connection,
    board: &str,
    revision: &str,
) -> Result<Vec<BomRequirement>> {
    let revision_id = find_revision_id(connection, board, revision)?;
    let mut statement = connection
        .prepare(
            "SELECT MIN(bl.id), bl.identifier, bl.part_id,
                    SUM(CASE WHEN bl.dnp = 0 THEN bl.quantity ELSE 0 END),
                    SUM(CASE WHEN bl.dnp = 0 THEN bl.expected_loss ELSE 0 END),
                    MIN(bl.dnp),
                    COALESCE(stock.available, 0)
             FROM bom_lines bl
             LEFT JOIN (
                 SELECT part_id, SUM(quantity_available) AS available
                 FROM stock_balances
                 GROUP BY part_id
             ) stock ON stock.part_id = bl.part_id
             WHERE bl.revision_id = ?1
             GROUP BY bl.identifier, bl.part_id
             ORDER BY bl.identifier",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![revision_id], |row| {
            Ok(BomRequirement {
                line_id: row.get(0)?,
                identifier: row.get(1)?,
                part_id: row.get(2)?,
                quantity: row.get(3)?,
                expected_loss: row.get(4)?,
                dnp: row.get::<_, i64>(5)? != 0,
                available: row.get(6)?,
            })
        })
        .map_err(operation_error)?;
    let mut requirements = rows
        .map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()?;
    for requirement in &mut requirements {
        let substitutes: f64 = connection
            .query_row(
                "SELECT COALESCE(SUM(sb.quantity_available), 0)
                 FROM bom_substitutes bs
                 JOIN stock_balances sb ON sb.part_id = bs.substitute_part_id
                 WHERE bs.bom_line_id = ?1",
                params![requirement.line_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
        requirement.available += substitutes;
    }
    Ok(requirements)
}

fn find_board_id(connection: &Connection, name: &str) -> Result<i64> {
    connection
        .query_row(
            "SELECT id FROM boards WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("board not found: {name}")))
}

fn find_revision_id(connection: &Connection, board: &str, revision: &str) -> Result<i64> {
    let board_id = find_board_id(connection, board)?;
    connection
        .query_row(
            "SELECT id FROM board_revisions WHERE board_id = ?1 AND name = ?2",
            params![board_id, revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("revision not found: {board} {revision}")))
}

fn ensure_revision_editable(connection: &Connection, revision_id: i64) -> Result<()> {
    let purchase_list_exists: bool = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM purchase_lists WHERE revision_id = ?1
            )",
            params![revision_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let build_order_exists = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_master
                WHERE type = 'table' AND name = 'build_orders'
            )",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(operation_error)?
        && connection
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM build_orders WHERE revision_id = ?1
                )",
                params![revision_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
    if purchase_list_exists || build_order_exists {
        return Err(AppError::Operation(format!(
            "revision {revision_id} is immutable after use"
        )));
    }
    Ok(())
}

fn ensure_revision(connection: &Connection, board_id: i64, revision: &str) -> Result<i64> {
    connection
        .execute(
            "INSERT INTO board_revisions (board_id, name) VALUES (?1, ?2)
             ON CONFLICT(board_id, name) DO NOTHING",
            params![board_id, revision],
        )
        .map_err(operation_error)?;
    connection
        .query_row(
            "SELECT id FROM board_revisions WHERE board_id = ?1 AND name = ?2",
            params![board_id, revision],
            |row| row.get(0),
        )
        .map_err(operation_error)
}

struct HeaderMap {
    columns: HashMap<String, usize>,
}

impl HeaderMap {
    fn new(headers: &StringRecord) -> Self {
        let columns = headers
            .iter()
            .enumerate()
            .map(|(index, value)| (normalize_header(value), index))
            .collect();
        Self { columns }
    }

    fn value<'a>(&self, record: &'a StringRecord, names: &[&str]) -> Option<&'a str> {
        names
            .iter()
            .map(|name| normalize_header(name))
            .find_map(|name| self.columns.get(&name).and_then(|index| record.get(*index)))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

fn normalize_header(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

fn split_references(value: &str) -> Vec<String> {
    value
        .split([',', ';', ' ', '\n'])
        .map(str::trim)
        .filter(|reference| !reference.is_empty())
        .map(str::to_owned)
        .collect()
}

fn references_count(record: &StringRecord, headers: &HeaderMap) -> f64 {
    headers
        .value(record, &["reference", "references"])
        .map(split_references)
        .map_or(1.0, |references| usize_to_f64(references.len()))
}

fn usize_to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn is_true(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "y" | "dnp"
    )
}

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use rusqlite::Connection;

    use super::{
        BoardInput, BomImportInput, BomXmlImportInput, PurchaseReceiptInput, SubstituteInput,
        add_substitute, apply_migration, apply_purchase_receiving_migration, check_bom,
        create_board, create_purchase_list, import_bom, import_bom_xml, receive_purchase, report,
        show_purchase_list, update_purchase_line,
    };
    use crate::{
        catalog::{PartInput, add_part, apply_migration as apply_catalog_migration},
        inventory::{StockInInput, apply_migration as apply_inventory_migration, stock_in},
    };

    fn connection() -> Connection {
        let connection = Connection::open_in_memory().expect("database should open");
        apply_catalog_migration(&connection).expect("catalog schema should exist");
        apply_inventory_migration(&connection).expect("inventory schema should exist");
        apply_migration(&connection).expect("BOM schema should exist");
        apply_purchase_receiving_migration(&connection)
            .expect("purchase receiving schema should exist");
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-0001".to_owned(),
                company_part_number: "CMP-0001".to_owned(),
                manufacturer: "Texas Instruments".to_owned(),
                manufacturer_part_number: "LM7805".to_owned(),
                description: "Regulator".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("part should exist");
        connection
    }

    fn fixture() -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should work")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("partnest-bom-{suffix}.csv"));
        fs::write(
            &path,
            "Reference,Quantity,MPN,Description\nU1,1,LM7805,Regulator\nC1;C2,2,LM7805,Regulator\n",
        )
        .expect("fixture should be written");
        path
    }

    #[test]
    fn imports_bom_and_calculates_shortage() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        let result = check_bom(&connection, "controller", "A").expect("BOM should check");
        assert!(result.contains("missing=3"));
        let list = create_purchase_list(&connection, "controller", "A")
            .expect("purchase list should be created");
        assert!(list.contains("1 line"));
        let error = import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect_err("used revision should be immutable");
        assert!(error.to_string().contains("immutable after use"));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn available_stock_reduces_bom_shortage() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "LM7805".to_owned(),
                quantity: 2.0,
                location: "Drawer A1".to_owned(),
                lot: None,
                unit_cost: None,
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        let result = check_bom(&connection, "controller", "A").expect("BOM should check");
        assert!(result.contains("missing=1"));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn reports_estimated_bom_cost() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "LM7805".to_owned(),
                quantity: 10.0,
                location: "Drawer A1".to_owned(),
                lot: None,
                unit_cost: Some(0.50),
                source: "manual".to_owned(),
            },
        )
        .expect("stock should be received");
        let result = report(&connection, "controller", "A").expect("report should work");
        assert!(result.contains("identifier\trequired\testimated_cost"));
        assert!(result.contains("LM7805\t3\t1.50"));
        assert!(result.contains("TOTAL\t-\t1.50"));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn receives_purchase_line_into_stock_and_marks_partial() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        create_purchase_list(&connection, "controller", "A")
            .expect("purchase list should be created");
        let list_id: i64 = connection
            .query_row("SELECT id FROM purchase_lists", [], |row| row.get(0))
            .expect("purchase list id should exist");
        receive_purchase(
            &connection,
            &PurchaseReceiptInput {
                purchase_list_id: list_id,
                part_identifier: "LM7805".to_owned(),
                quantity: 1.0,
                location: "Drawer A1".to_owned(),
                lot: Some("LOT-1".to_owned()),
                unit_cost: Some(0.25),
            },
        )
        .expect("purchase should be received");
        let status: String = connection
            .query_row(
                "SELECT status FROM purchase_lists WHERE id = ?1",
                [list_id],
                |row| row.get(0),
            )
            .expect("purchase status should exist");
        assert_eq!(status, "waiting");
        let stock = crate::inventory::stock(&connection, None).expect("stock should be listed");
        assert!(stock.contains("\t1\t0\t1\t"));
        let details = show_purchase_list(&connection, list_id).expect("list should be shown");
        assert!(details.contains("received=1"));
        let line_id: i64 = connection
            .query_row(
                "SELECT id FROM purchase_lines WHERE purchase_list_id = ?1",
                [list_id],
                |row| row.get(0),
            )
            .expect("purchase line id should exist");
        update_purchase_line(&connection, list_id, line_id, 4.0)
            .expect("purchase line should be updated");
        let required: f64 = connection
            .query_row(
                "SELECT required_quantity FROM purchase_lines WHERE id = ?1",
                [line_id],
                |row| row.get(0),
            )
            .expect("updated quantity should exist");
        assert!((required - 4.0).abs() < f64::EPSILON);
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn approved_substitute_contributes_to_bom_availability() {
        let connection = connection();
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-ALT".to_owned(),
                company_part_number: "CMP-ALT".to_owned(),
                manufacturer: "Texas Instruments".to_owned(),
                manufacturer_part_number: "LM7805-ALT".to_owned(),
                description: "Approved alternate".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("alternate part should exist");
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        let line_id: i64 = connection
            .query_row("SELECT id FROM bom_lines ORDER BY id LIMIT 1", [], |row| {
                row.get(0)
            })
            .expect("BOM line should exist");
        add_substitute(
            &connection,
            &SubstituteInput {
                bom_line_id: line_id,
                substitute_identifier: "LM7805-ALT".to_owned(),
                note: Some("Approved alternate".to_owned()),
            },
        )
        .expect("substitute should be added");
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "LM7805-ALT".to_owned(),
                quantity: 3.0,
                location: "Drawer A1".to_owned(),
                lot: None,
                unit_cost: None,
                source: "manual".to_owned(),
            },
        )
        .expect("alternate stock should be received");
        let result = check_bom(&connection, "controller", "A").expect("BOM should check");
        assert!(result.contains("buildable=1"));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn imports_kicad_xml_bom() {
        let connection = connection();
        add_part(
            &connection,
            &PartInput {
                part_number: "KNOWN".to_owned(),
                company_part_number: "KNOWN".to_owned(),
                manufacturer: "Acme".to_owned(),
                manufacturer_part_number: "KNOWN".to_owned(),
                description: "Known part".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("known part should be created");
        create_board(
            &connection,
            &BoardInput {
                name: "xml-board".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path =
            std::env::temp_dir().join(format!("partnest-bom-xml-{}.xml", std::process::id()));
        fs::write(
            &path,
            r#"<export><components><comp ref="U1"><value>Regulator</value><fields><field name="MPN">KNOWN</field></fields></comp><comp ref="R1"><value>Resistor</value><fields><field name="MPN">UNKNOWN</field><field name="DNP">yes</field></fields></comp></components></export>"#,
        )
        .expect("XML fixture should be written");
        let result = import_bom_xml(
            &connection,
            &BomXmlImportInput {
                board: "xml-board".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("XML BOM should import");
        assert!(result.contains("2 BOM line"));
        let rows: Vec<(String, Option<i64>, i64)> = connection
            .prepare("SELECT identifier, part_id, dnp FROM bom_lines ORDER BY reference")
            .expect("BOM lines query should prepare")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("BOM lines query should run")
            .collect::<rusqlite::Result<_>>()
            .expect("BOM lines should be readable");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "UNKNOWN");
        assert!(rows[0].1.is_none());
        assert_eq!(rows[0].2, 1);
        assert_eq!(rows[1].0, "KNOWN");
        assert!(rows[1].1.is_some());
        assert_eq!(rows[1].2, 0);
        fs::remove_file(path).expect("XML fixture should be removed");
    }
}
