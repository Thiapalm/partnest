use std::{
    borrow::Cow,
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    path::{Path, PathBuf},
};

use csv::{ReaderBuilder, StringRecord};
use quick_xml::{Reader, events::Event};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{AppError, Result, build, catalog, inventory};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BoardInput {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BoardUpdateInput {
    pub(crate) board: String,
    pub(crate) revision: Option<String>,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) revision_name: Option<String>,
    pub(crate) source_file: Option<String>,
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BomLineUpdateInput {
    pub(crate) line_id: i64,
    pub(crate) identifier: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) quantity: Option<f64>,
    pub(crate) dnp: Option<bool>,
    pub(crate) expected_loss: Option<f64>,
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

pub(crate) fn update_bom_line(
    connection: &Connection,
    input: &BomLineUpdateInput,
) -> Result<String> {
    if input.identifier.is_none()
        && input.description.is_none()
        && input.quantity.is_none()
        && input.dnp.is_none()
        && input.expected_loss.is_none()
    {
        return Err(AppError::InvalidArguments(
            "bom line-update requires at least one field to change".to_owned(),
        ));
    }
    if let Some(quantity) = input.quantity {
        inventory::validate_quantity(quantity)?;
    }
    if let Some(expected_loss) = input.expected_loss
        && (!expected_loss.is_finite() || expected_loss < 0.0)
    {
        return Err(AppError::Operation(
            "expected loss must be a finite number greater than or equal to zero".to_owned(),
        ));
    }
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let current = transaction
        .query_row(
            "SELECT revision_id, identifier, description, part_id, quantity,
                    dnp, expected_loss
             FROM bom_lines
             WHERE id = ?1",
            params![input.line_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, f64>(6)?,
                ))
            },
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("BOM line not found: {}", input.line_id)))?;
    let (
        revision_id,
        current_identifier,
        current_description,
        current_part_id,
        current_quantity,
        current_dnp,
        current_expected_loss,
    ) = current;
    ensure_revision_editable(&transaction, revision_id)?;
    let identifier = match &input.identifier {
        Some(identifier) => {
            let identifier = identifier.trim().to_owned();
            if identifier.is_empty() {
                return Err(AppError::InvalidArguments(
                    "bom line identifier cannot be empty".to_owned(),
                ));
            }
            identifier
        }
        None => current_identifier,
    };
    let part_id = if input.identifier.is_some() {
        catalog::find_part_id_optional(&transaction, &identifier)?
    } else {
        current_part_id
    };
    let description = input
        .description
        .as_ref()
        .map(|description| description.trim().to_owned())
        .or(current_description);
    let quantity = input.quantity.unwrap_or(current_quantity);
    let dnp = input.dnp.unwrap_or(current_dnp);
    let expected_loss = input.expected_loss.unwrap_or(current_expected_loss);
    transaction
        .execute(
            "UPDATE bom_lines
             SET identifier = ?1, description = ?2, part_id = ?3, quantity = ?4,
                 dnp = ?5, expected_loss = ?6
             WHERE id = ?7",
            params![
                identifier,
                description,
                part_id,
                quantity,
                dnp,
                expected_loss,
                input.line_id
            ],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Updated BOM line {}", input.line_id))
}

pub(crate) fn delete_bom_line(connection: &Connection, line_id: i64) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let revision_id: i64 = transaction
        .query_row(
            "SELECT revision_id FROM bom_lines WHERE id = ?1",
            params![line_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("BOM line not found: {line_id}")))?;
    ensure_revision_editable(&transaction, revision_id)?;
    transaction
        .execute(
            "DELETE FROM bom_substitutes WHERE bom_line_id = ?1",
            params![line_id],
        )
        .map_err(operation_error)?;
    transaction
        .execute("DELETE FROM bom_lines WHERE id = ?1", params![line_id])
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Deleted BOM line {line_id}"))
}

pub(crate) fn link_bom_line_part(
    connection: &Connection,
    line_id: i64,
    part_identifier: &str,
) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let (revision_id, identifier): (i64, String) = transaction
        .query_row(
            "SELECT revision_id, identifier FROM bom_lines WHERE id = ?1",
            params![line_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("BOM line not found: {line_id}")))?;
    let part_id = catalog::find_part_id(&transaction, part_identifier)?;
    transaction
        .execute(
            "UPDATE bom_lines SET part_id = ?1 WHERE id = ?2",
            params![part_id, line_id],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "UPDATE purchase_lines
             SET part_id = ?1
             WHERE part_id IS NULL
               AND identifier = ?2
               AND purchase_list_id IN (
                   SELECT id FROM purchase_lists WHERE revision_id = ?3
               )",
            params![part_id, identifier, revision_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Linked BOM line {line_id} to part {part_identifier}"
    ))
}

pub(crate) fn link_purchase_line_part(
    connection: &Connection,
    list_id: i64,
    line_id: i64,
    part_identifier: &str,
) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let (identifier, revision_id, linked): (String, i64, bool) = transaction
        .query_row(
            "SELECT pl.identifier, purse.revision_id, pl.part_id IS NOT NULL
             FROM purchase_lines pl
             JOIN purchase_lists purse ON purse.id = pl.purchase_list_id
             WHERE pl.id = ?1 AND pl.purchase_list_id = ?2",
            params![line_id, list_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| {
            AppError::Operation(format!(
                "purchase line {line_id} not found in purchase list {list_id}"
            ))
        })?;
    if linked {
        return Err(AppError::Operation(format!(
            "purchase line {line_id} is already linked to a catalog component"
        )));
    }
    let part_id = catalog::find_part_id(&transaction, part_identifier)?;
    transaction
        .execute(
            "UPDATE purchase_lines
             SET part_id = ?1
             WHERE part_id IS NULL
               AND identifier = ?2
               AND purchase_list_id IN (
                   SELECT id FROM purchase_lists WHERE revision_id = ?3
               )",
            params![part_id, identifier, revision_id],
        )
        .map_err(operation_error)?;
    transaction
        .execute(
            "UPDATE bom_lines
             SET part_id = ?1
             WHERE part_id IS NULL
               AND identifier = ?2
               AND revision_id = ?3",
            params![part_id, identifier, revision_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Linked purchase line {line_id} to part {part_identifier}"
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

#[allow(clippy::too_many_lines)]
pub(crate) fn update_board(connection: &Connection, input: &BoardUpdateInput) -> Result<String> {
    let old_board = input.board.trim();
    let new_board = input.name.trim();
    if new_board.is_empty() {
        return Err(AppError::InvalidArguments(
            "board name cannot be empty".to_owned(),
        ));
    }
    if old_board == "__manual_purchasing__" {
        return Err(AppError::Operation(
            "the internal manual purchasing board cannot be edited".to_owned(),
        ));
    }
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let board_id: i64 = transaction
        .query_row(
            "SELECT id FROM boards WHERE name = ?1",
            params![old_board],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("board not found: {old_board}")))?;
    if old_board != new_board {
        let duplicate: bool = transaction
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM boards WHERE name = ?1 AND id <> ?2
                 )",
                params![new_board, board_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
        if duplicate {
            return Err(AppError::Operation(format!(
                "board already exists: {new_board}"
            )));
        }
        transaction
            .execute(
                "UPDATE boards SET name = ?1 WHERE id = ?2",
                params![new_board, board_id],
            )
            .map_err(operation_error)?;
    }
    if let Some(description) = &input.description {
        let description = description.trim();
        let description = if description.is_empty() {
            None
        } else {
            Some(description)
        };
        transaction
            .execute(
                "UPDATE boards SET description = ?1 WHERE id = ?2",
                params![description, board_id],
            )
            .map_err(operation_error)?;
    }
    let old_revision = input.revision.as_deref().map_or("", str::trim);
    let mut updated_revision = None;
    if !old_revision.is_empty() && old_revision != "-" {
        let revision_id: i64 = transaction
            .query_row(
                "SELECT id FROM board_revisions
                 WHERE board_id = ?1 AND name = ?2",
                params![board_id, old_revision],
                |row| row.get(0),
            )
            .optional()
            .map_err(operation_error)?
            .ok_or_else(|| {
                AppError::Operation(format!(
                    "board revision not found: {old_board} {old_revision}"
                ))
            })?;
        let new_revision = input
            .revision_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(old_revision);
        if new_revision != old_revision || input.source_file.is_some() {
            ensure_revision_editable(&transaction, revision_id)?;
        }
        if new_revision != old_revision {
            let duplicate: bool = transaction
                .query_row(
                    "SELECT EXISTS(
                        SELECT 1 FROM board_revisions
                        WHERE board_id = ?1 AND name = ?2 AND id <> ?3
                     )",
                    params![board_id, new_revision, revision_id],
                    |row| row.get(0),
                )
                .map_err(operation_error)?;
            if duplicate {
                return Err(AppError::Operation(format!(
                    "board already has revision {new_revision}"
                )));
            }
            transaction
                .execute(
                    "UPDATE board_revisions SET name = ?1 WHERE id = ?2",
                    params![new_revision, revision_id],
                )
                .map_err(operation_error)?;
        }
        if let Some(source_file) = &input.source_file {
            let source_file = source_file.trim();
            let source_file = if source_file.is_empty() {
                None
            } else {
                Some(source_file)
            };
            transaction
                .execute(
                    "UPDATE board_revisions SET source_file = ?1 WHERE id = ?2",
                    params![source_file, revision_id],
                )
                .map_err(operation_error)?;
        }
        updated_revision = Some(new_revision.to_owned());
    }
    transaction.commit().map_err(operation_error)?;
    Ok(updated_revision.map_or_else(
        || format!("Updated board {new_board}"),
        |revision| format!("Updated board {new_board} revision {revision}"),
    ))
}

fn delete_board_without_revision(
    connection: &Connection,
    board_id: i64,
    board: &str,
) -> Result<String> {
    let has_revisions: bool = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM board_revisions WHERE board_id = ?1
            )",
            params![board_id],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if has_revisions {
        return Err(AppError::Operation(format!(
            "board {board} has revisions; specify a revision to delete"
        )));
    }
    connection
        .execute("DELETE FROM boards WHERE id = ?1", params![board_id])
        .map_err(operation_error)?;
    Ok(format!("Deleted board {board}"))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn delete_board(connection: &Connection, board: &str, revision: &str) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let result = delete_board_in_transaction(&transaction, board, revision)?;
    transaction.commit().map_err(operation_error)?;
    Ok(result)
}

#[allow(clippy::too_many_lines)]
fn delete_board_in_transaction(
    connection: &Connection,
    board: &str,
    revision: &str,
) -> Result<String> {
    let board_id: i64 = connection
        .query_row(
            "SELECT id FROM boards WHERE name = ?1",
            params![board],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("board not found: {board}")))?;
    if revision.is_empty() || revision == "-" {
        return delete_board_without_revision(connection, board_id, board);
    }
    let revision_id: i64 = connection
        .query_row(
            "SELECT id FROM board_revisions
             WHERE board_id = ?1 AND name = ?2",
            params![board_id, revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| {
            AppError::Operation(format!("board revision not found: {board} {revision}"))
        })?;
    let order_ids = {
        let mut statement = connection
            .prepare(
                "SELECT bo.id
                 FROM build_orders bo
                 WHERE bo.revision_id = ?1
                 ORDER BY bo.id",
            )
            .map_err(operation_error)?;
        statement
            .query_map(params![revision_id], |row| row.get::<_, i64>(0))
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?
    };
    for order_id in &order_ids {
        let (status, consumed): (String, f64) = connection
            .query_row(
                "SELECT status, quantity_consumed FROM build_orders WHERE id = ?1",
                params![order_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(operation_error)?;
        if status == "completed" || status == "in_progress" || consumed > f64::EPSILON {
            return Err(AppError::Operation(format!(
                "board {board} has an executed build order {order_id}"
            )));
        }
    }
    let purchase_lists = {
        let mut statement = connection
            .prepare(
                "SELECT pl.id, pl.status,
                        EXISTS(
                            SELECT 1 FROM purchase_receipts pr
                            WHERE pr.purchase_list_id = pl.id
                        )
                 FROM purchase_lists pl
                 WHERE pl.revision_id = ?1
                 ORDER BY pl.id",
            )
            .map_err(operation_error)?;
        statement
            .query_map(params![revision_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            })
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?
    };
    for (list_id, status, has_receipts) in &purchase_lists {
        if status != "waiting" {
            return Err(AppError::Operation(format!(
                "board {board} has an executed purchase list {list_id} ({status})"
            )));
        }
        if *has_receipts {
            return Err(AppError::Operation(format!(
                "board {board} has received purchase list {list_id}"
            )));
        }
    }
    for order_id in order_ids {
        build::delete_in_transaction(connection, order_id)?;
    }
    connection
        .execute(
            "DELETE FROM purchase_lists
             WHERE revision_id = ?1",
            params![revision_id],
        )
        .map_err(operation_error)?;
    connection
        .execute(
            "DELETE FROM board_revisions WHERE id = ?1",
            params![revision_id],
        )
        .map_err(operation_error)?;
    connection
        .execute(
            "DELETE FROM boards
             WHERE id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM board_revisions WHERE board_id = boards.id
               )",
            params![board_id],
        )
        .map_err(operation_error)?;
    Ok(format!("Deleted board {board} revision {revision}"))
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

pub(crate) fn contents_detail(
    connection: &Connection,
    board: &str,
    revision: &str,
) -> Result<String> {
    let revision_id = find_revision_id(connection, board, revision)?;
    let mut statement = connection
        .prepare(
            "SELECT bl.id, bl.reference, bl.identifier,
                    COALESCE(p.company_part_number, ''),
                    COALESCE((
                        SELECT GROUP_CONCAT(COALESCE(sp.company_part_number, sp.part_number), ', ')
                        FROM bom_substitutes bs
                        JOIN parts sp ON sp.id = bs.substitute_part_id
                        WHERE bs.bom_line_id = bl.id
                    ), ''),
                    COALESCE(bl.description, ''),
                    bl.quantity, bl.dnp, bl.expected_loss
             FROM bom_lines bl
             LEFT JOIN parts p ON p.id = bl.part_id
             WHERE bl.revision_id = ?1
             ORDER BY bl.reference",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![revision_id], |row| {
            Ok(format!(
                "bom_line={}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{}\t{:.0}",
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, bool>(7)?,
                row.get::<_, f64>(8)?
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
    let file = File::open(&input.file).map_err(operation_error)?;
    let mut reader = ReaderBuilder::new().flexible(true).from_reader(file);
    let headers = reader.headers().map_err(operation_error)?.clone();
    let header_map = HeaderMap::new(&headers);
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let (board_id, board_name) = ensure_import_board(&transaction, &input.board, &input.file)?;
    let revision_id = ensure_revision(&transaction, board_id, &input.revision)?;
    ensure_revision_editable(&transaction, revision_id)?;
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
        board_name, input.revision
    ))
}

pub(crate) fn import_bom_xml(connection: &Connection, input: &BomXmlImportInput) -> Result<String> {
    let content = std::fs::read_to_string(&input.file).map_err(operation_error)?;
    let lines = parse_kicad_xml(&content)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let (board_id, board_name) = ensure_import_board(&transaction, &input.board, &input.file)?;
    let revision_id = ensure_revision(&transaction, board_id, &input.revision)?;
    ensure_revision_editable(&transaction, revision_id)?;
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
        board_name,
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
        let identifier = match requirement.part_id {
            Some(part_id) => catalog::company_part_number(&transaction, part_id)?
                .unwrap_or_else(|| requirement.identifier.clone()),
            None => requirement.identifier.clone(),
        };
        transaction
            .execute(
                "INSERT INTO purchase_lines
                    (purchase_list_id, part_id, identifier, required_quantity,
                     available_quantity, missing_quantity, reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    list_id,
                    requirement.part_id,
                    identifier,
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
             SELECT ?1, id, company_part_number, ?2, 0, ?2, ?3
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
            "SELECT pl.id, COALESCE(p.part_number, pl.identifier),
                    pl.required_quantity, pl.available_quantity,
                    COALESCE(p.company_part_number, '-'),
                    pl.missing_quantity, pl.received_quantity,
                    COALESCE(pl.reason, ''),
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
                    ), '-')
             FROM purchase_lines pl
             LEFT JOIN parts p ON p.id = pl.part_id
             WHERE pl.purchase_list_id = ?1
               AND pl.received_quantity < pl.missing_quantity
             ORDER BY pl.id",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![list_id], |row| {
            Ok(format!(
                "{}\t{}\t{}\t{}\trequired={:.0}\tavailable={:.0}\tmissing={:.0}\treceived={:.0}\t{}",
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(8)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(5)? - row.get::<_, f64>(6)?,
                row.get::<_, f64>(6)?,
                row.get::<_, String>(7)?
            ))
        })
        .map_err(operation_error)?;
    let mut output = String::new();
    for row in rows {
        let row = row.map_err(operation_error)?;
        let mut columns = row.split('\t');
        let line_id = columns.next().unwrap_or("-");
        let identifier = columns.next().unwrap_or("-");
        let company_part = columns.next().unwrap_or("-");
        let substitute = columns.next().unwrap_or("-");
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
            "line={line_id}\ncomponent={identifier}\ncompany_part={company_part}\nsubstitute={substitute}\n{required}\n{available}\n{missing}\n{received}\nreason={reason}",
        );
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
    if output.is_empty() {
        return Ok(format!(
            "list={list_id}\nstate={}\nno_missing=No missing components",
            match status.as_str() {
                "executed" | "received" => "executed",
                _ => "waiting",
            }
        ));
    }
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
               AND (p.company_part_number = ?2
                    OR pl.identifier = ?2
                    OR p.part_number = ?2
                    OR p.manufacturer_part_number = ?2)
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

fn ensure_import_board(
    connection: &Connection,
    requested: &str,
    file: &Path,
) -> Result<(i64, String)> {
    let name = if requested.trim().is_empty() {
        let stem = file
            .file_stem()
            .and_then(|value| value.to_str())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                AppError::Operation("BOM file name cannot identify the board".to_owned())
            })?;
        stem.strip_suffix("-bom")
            .or_else(|| stem.strip_suffix("_bom"))
            .unwrap_or(stem)
            .to_owned()
    } else {
        requested.trim().to_owned()
    };
    if let Some((id, canonical_name)) = connection
        .query_row(
            "SELECT id, name FROM boards WHERE lower(name) = lower(?1)",
            params![name],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(operation_error)?
    {
        return Ok((id, canonical_name));
    }
    connection
        .execute("INSERT INTO boards (name) VALUES (?1)", params![name])
        .map_err(operation_error)?;
    let id = connection
        .query_row(
            "SELECT id FROM boards WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    Ok((id, name))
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

    use rusqlite::{Connection, params};

    use super::{
        BoardInput, BoardUpdateInput, BomImportInput, BomLineUpdateInput, BomXmlImportInput,
        PurchaseReceiptInput, SubstituteInput, add_substitute, apply_migration,
        apply_purchase_receiving_migration, check_bom, create_board, create_purchase_list,
        delete_board, delete_bom_line, import_bom, import_bom_xml, link_bom_line_part,
        link_purchase_line_part, receive_purchase, report, show_purchase_list, update_board,
        update_bom_line, update_purchase_line, update_purchase_status,
    };
    use crate::{
        build::apply_migration as apply_build_migration,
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
        apply_build_migration(&connection).expect("build schema should exist");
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
        assert_eq!(
            connection
                .query_row("SELECT identifier FROM purchase_lines", [], |row| row
                    .get::<_, String>(0))
                .expect("purchase line identifier should exist"),
            "CMP-0001"
        );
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
    fn imports_bom_without_board_by_inferring_filename() {
        let connection = connection();
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: String::new(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import with an inferred board");
        let (board, revision): (String, String) = connection
            .query_row(
                "SELECT b.name, br.name
                 FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name LIKE 'partnest-bom-%'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("inferred board revision should exist");
        assert!(board.starts_with("partnest-bom-"));
        assert_eq!(revision, "A");
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn refuses_board_deletion_when_revision_does_not_exist() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'controller'",
                [],
            )
            .expect("revision should be created");

        let error = delete_board(&connection, "controller", "B")
            .expect_err("missing revision should not delete the board");
        assert!(error.to_string().contains("board revision not found"));

        let (boards, revisions): (i64, i64) = connection
            .query_row(
                "SELECT (SELECT COUNT(*) FROM boards WHERE name = 'controller'),
                        (SELECT COUNT(*) FROM board_revisions)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("counts should be available");
        assert_eq!((boards, revisions), (1, 1));
    }

    #[test]
    fn refuses_board_deletion_with_received_purchase_list_atomically() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'controller'",
                [],
            )
            .expect("revision should be created");
        let revision_id: i64 = connection
            .query_row(
                "SELECT br.id FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'controller' AND br.name = 'A'",
                [],
                |row| row.get(0),
            )
            .expect("revision should exist");
        connection
            .execute(
                "INSERT INTO build_orders (revision_id, quantity_planned)
                 VALUES (?1, 1)",
                [revision_id],
            )
            .expect("build should exist");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, build_order_id, status)
                 VALUES (?1, 1, 'waiting')",
                [revision_id],
            )
            .expect("purchase list should exist");
        connection
            .execute(
                "INSERT INTO purchase_lines
                    (purchase_list_id, part_id, identifier, required_quantity,
                     available_quantity, missing_quantity)
                 SELECT 1, id, company_part_number, 1, 0, 1 FROM parts LIMIT 1",
                [],
            )
            .expect("purchase line should exist");
        connection
            .execute(
                "INSERT INTO purchase_receipts
                    (purchase_list_id, purchase_line_id, part_id, quantity, location)
                 VALUES (1, 1, (SELECT id FROM parts LIMIT 1), 0.5, 'Shelf')",
                [],
            )
            .expect("receipt should exist");

        let error = delete_board(&connection, "controller", "A")
            .expect_err("received purchase list should block deletion");
        assert!(error.to_string().contains("received purchase list"));

        let counts: (i64, i64, i64, i64, i64) = connection
            .query_row(
                "SELECT (SELECT COUNT(*) FROM boards),
                        (SELECT COUNT(*) FROM board_revisions),
                        (SELECT COUNT(*) FROM build_orders),
                        (SELECT COUNT(*) FROM purchase_lists),
                        (SELECT COUNT(*) FROM purchase_receipts)",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .expect("counts should be available");
        assert_eq!(counts, (1, 1, 1, 1, 1));
    }

    #[test]
    fn invalid_bom_import_does_not_create_board_or_revision() {
        let connection = connection();
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should work")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("partnest-bad-bom-{suffix}.csv"));
        fs::write(&path, "NotReference,Quantity\nU1,1\n").expect("fixture should be written");

        import_bom(
            &connection,
            &BomImportInput {
                board: "unsaved-board".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect_err("invalid CSV should fail");
        fs::remove_file(path).expect("fixture should be removed");

        let boards: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM boards WHERE name = 'unsaved-board'",
                [],
                |row| row.get(0),
            )
            .expect("board count should be available");
        let revisions: i64 = connection
            .query_row("SELECT COUNT(*) FROM board_revisions", [], |row| row.get(0))
            .expect("revision count should be available");
        assert_eq!(boards, 0);
        assert_eq!(revisions, 0);
    }

    #[test]
    fn invalid_xml_import_does_not_create_board_or_revision() {
        let connection = connection();
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should work")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("partnest-bad-bom-{suffix}.xml"));
        fs::write(&path, "<not-kicad/>").expect("fixture should be written");

        import_bom_xml(
            &connection,
            &BomXmlImportInput {
                board: "unsaved-xml-board".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect_err("XML without components should fail");
        fs::remove_file(path).expect("fixture should be removed");

        let boards: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM boards WHERE name = 'unsaved-xml-board'",
                [],
                |row| row.get(0),
            )
            .expect("board count should be available");
        let revisions: i64 = connection
            .query_row("SELECT COUNT(*) FROM board_revisions", [], |row| row.get(0))
            .expect("revision count should be available");
        assert_eq!(boards, 0);
        assert_eq!(revisions, 0);
    }

    #[test]
    fn deletes_board_without_executed_related_work() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "temporary".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'temporary'",
                [],
            )
            .expect("revision should be created");

        delete_board(&connection, "temporary", "A").expect("board should be deleted");

        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM boards WHERE name = 'temporary'",
                [],
                |row| row.get(0),
            )
            .expect("board count should be available");
        assert_eq!(count, 0);
    }

    #[test]
    fn deletes_board_without_revision() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "orphan".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");

        delete_board(&connection, "orphan", "-").expect("board without revision should delete");

        let remaining: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM boards WHERE name = 'orphan'",
                [],
                |row| row.get(0),
            )
            .expect("board count should be queryable");
        assert_eq!(remaining, 0);
    }

    #[test]
    fn deletes_only_selected_board_revision() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "temporary".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute_batch(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'temporary';
                 INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'B' FROM boards WHERE name = 'temporary'",
            )
            .expect("revisions should be created");

        delete_board(&connection, "temporary", "A").expect("selected revision should be deleted");

        let revisions = connection
            .prepare(
                "SELECT br.name
                 FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'temporary'
                 ORDER BY br.name",
            )
            .expect("revision query should prepare")
            .query_map([], |row| row.get::<_, String>(0))
            .expect("revision query should run")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("revisions should be readable");
        assert_eq!(revisions, vec!["B"]);
    }

    #[test]
    fn deletes_open_build_and_its_waiting_purchase_with_board() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "temporary".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'temporary'",
                [],
            )
            .expect("revision should be created");
        let revision_id: i64 = connection
            .query_row(
                "SELECT br.id FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'temporary' AND br.name = 'A'",
                [],
                |row| row.get(0),
            )
            .expect("revision should exist");
        connection
            .execute(
                "INSERT INTO build_orders (revision_id, quantity_planned)
                 VALUES (?1, 1)",
                [revision_id],
            )
            .expect("build should exist");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, build_order_id, status)
                 VALUES (?1, 1, 'waiting')",
                [revision_id],
            )
            .expect("purchase list should exist");

        delete_board(&connection, "temporary", "A").expect("board should be deleted");

        let remaining: (i64, i64, i64) = connection
            .query_row(
                "SELECT
                    (SELECT COUNT(*) FROM boards WHERE name = 'temporary'),
                    (SELECT COUNT(*) FROM build_orders),
                    (SELECT COUNT(*) FROM purchase_lists)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("remaining rows should be available");
        assert_eq!(remaining, (0, 0, 0));
    }

    #[test]
    fn refuses_board_with_executed_build() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "temporary".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        connection
            .execute(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'temporary'",
                [],
            )
            .expect("revision should be created");
        let revision_id: i64 = connection
            .query_row(
                "SELECT br.id FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'temporary' AND br.name = 'A'",
                [],
                |row| row.get(0),
            )
            .expect("revision should exist");
        connection
            .execute(
                "INSERT INTO build_orders (revision_id, quantity_planned, status, quantity_consumed)
                 VALUES (?1, 1, 'completed', 1)",
                [revision_id],
            )
            .expect("build should exist");

        let error = delete_board(&connection, "temporary", "A")
            .expect_err("executed build should block board deletion");
        assert!(error.to_string().contains("executed build order"));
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
                part_identifier: "CMP-0001".to_owned(),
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
        assert!(details.contains("component=PART-0001"));
        assert!(details.contains("company_part=CMP-0001"));
        assert!(!details.contains("component=CMP-0001"));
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
    fn receiving_and_editing_purchase_lines_does_not_change_manual_status() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "manual-status".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "manual-status".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        create_purchase_list(&connection, "manual-status", "A")
            .expect("purchase list should be created");
        receive_purchase(
            &connection,
            &PurchaseReceiptInput {
                purchase_list_id: 1,
                part_identifier: "LM7805".to_owned(),
                quantity: 3.0,
                location: "Drawer".to_owned(),
                lot: None,
                unit_cost: None,
            },
        )
        .expect("purchase should be fully received");
        let status: String = connection
            .query_row(
                "SELECT status FROM purchase_lists WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .expect("status should exist");
        assert_eq!(status, "waiting");
        let line_id: i64 = connection
            .query_row("SELECT id FROM purchase_lines LIMIT 1", [], |row| {
                row.get(0)
            })
            .expect("line should exist");
        update_purchase_line(&connection, 1, line_id, 4.0).expect("line should update");
        let status: String = connection
            .query_row(
                "SELECT status FROM purchase_lists WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .expect("status should exist");
        assert_eq!(status, "waiting");
        update_purchase_status(&connection, 1, "executed").expect("manual status should update");
        let status: String = connection
            .query_row(
                "SELECT status FROM purchase_lists WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .expect("status should exist");
        assert_eq!(status, "executed");
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn purchase_list_shows_substitute_when_identifiers_are_unresolved() {
        let connection = connection();
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-ALT".to_owned(),
                company_part_number: "CMP-ALT".to_owned(),
                manufacturer: "Texas Instruments".to_owned(),
                manufacturer_part_number: "LM7805-ALT".to_owned(),
                description: "Alternate regulator".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("substitute part should exist");
        create_board(
            &connection,
            &BoardInput {
                name: "unresolved-board".to_owned(),
                description: None,
            },
        )
        .expect("board should exist");
        let revision_id: i64 = connection
            .query_row(
                "INSERT INTO board_revisions (board_id, name)
                 SELECT id, 'A' FROM boards WHERE name = 'unresolved-board'
                 RETURNING id",
                [],
                |row| row.get(0),
            )
            .expect("revision should exist");
        let bom_line_id: i64 = connection
            .query_row(
                "INSERT INTO bom_lines
                    (revision_id, reference, part_id, identifier, description,
                     quantity, dnp, expected_loss)
                 VALUES (?1, 'U1', NULL, 'PART-0001', 'Regulator', 1, 0, 0)
                 RETURNING id",
                [revision_id],
                |row| row.get(0),
            )
            .expect("BOM line should exist");
        let substitute_id: i64 = connection
            .query_row(
                "SELECT id FROM parts WHERE part_number = 'PART-ALT'",
                [],
                |row| row.get(0),
            )
            .expect("substitute id should exist");
        connection
            .execute(
                "INSERT INTO bom_substitutes (bom_line_id, substitute_part_id)
                 VALUES (?1, ?2)",
                params![bom_line_id, substitute_id],
            )
            .expect("substitute should exist");
        let list_id: i64 = connection
            .query_row(
                "INSERT INTO purchase_lists (revision_id, status)
                 VALUES (?1, 'waiting')
                 RETURNING id",
                [revision_id],
                |row| row.get(0),
            )
            .expect("purchase list should exist");
        connection
            .execute(
                "INSERT INTO purchase_lines
                    (purchase_list_id, part_id, identifier, required_quantity,
                     available_quantity, missing_quantity, received_quantity, reason)
                 VALUES (?1, NULL, 'PART-0001', 2, 0, 2, 0, 'shortage')",
                [list_id],
            )
            .expect("purchase line should exist");

        let details = show_purchase_list(&connection, list_id).expect("list should be shown");
        assert!(details.contains("substitute=CMP-ALT"));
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

    #[test]
    fn updates_and_deletes_editable_bom_lines() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "editable".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "editable".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        let line_id: i64 = connection
            .query_row(
                "SELECT id FROM bom_lines WHERE reference = 'U1'",
                [],
                |row| row.get(0),
            )
            .expect("line id should exist");
        update_bom_line(
            &connection,
            &BomLineUpdateInput {
                line_id,
                identifier: Some("LM7805".to_owned()),
                description: Some("Updated regulator".to_owned()),
                quantity: Some(3.0),
                dnp: Some(true),
                expected_loss: Some(1.0),
            },
        )
        .expect("line should update");
        let detail =
            super::contents_detail(&connection, "editable", "A").expect("BOM contents should load");
        assert!(detail.contains("Updated regulator"), "{detail}");
        assert!(detail.contains("\t3\ttrue\t1"), "{detail}");

        add_substitute(
            &connection,
            &SubstituteInput {
                bom_line_id: line_id,
                substitute_identifier: "LM7805".to_owned(),
                note: None,
            },
        )
        .expect("substitute should be added");
        delete_bom_line(&connection, line_id).expect("line should delete");
        let lines: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM bom_lines WHERE id = ?1",
                [line_id],
                |row| row.get(0),
            )
            .expect("line count should exist");
        let substitutes: i64 = connection
            .query_row("SELECT COUNT(*) FROM bom_substitutes", [], |row| row.get(0))
            .expect("substitute count should exist");
        assert_eq!((lines, substitutes), (0, 0));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn links_orphan_bom_line_and_unblocks_purchase_receiving() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "orphan".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path =
            std::env::temp_dir().join(format!("partnest-orphan-bom-{}.csv", std::process::id()));
        fs::write(&path, "Reference,Quantity,MPN\nU1,1,UNKNOWN-IC\n")
            .expect("fixture should be written");
        import_bom(
            &connection,
            &BomImportInput {
                board: "orphan".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        create_purchase_list(&connection, "orphan", "A").expect("purchase list should be created");
        let line_id: i64 = connection
            .query_row("SELECT id FROM bom_lines", [], |row| row.get(0))
            .expect("BOM line should exist");
        let error = receive_purchase(
            &connection,
            &PurchaseReceiptInput {
                purchase_list_id: 1,
                part_identifier: "UNKNOWN-IC".to_owned(),
                quantity: 1.0,
                location: "Drawer".to_owned(),
                lot: None,
                unit_cost: None,
            },
        )
        .expect_err("orphan line should not receive");
        assert!(error.to_string().contains("not linked"));

        link_bom_line_part(&connection, line_id, "LM7805").expect("line should link");
        let line_part: Option<i64> = connection
            .query_row(
                "SELECT part_id FROM bom_lines WHERE id = ?1",
                [line_id],
                |row| row.get(0),
            )
            .expect("BOM line part should load");
        let purchase_part: Option<i64> = connection
            .query_row("SELECT part_id FROM purchase_lines", [], |row| row.get(0))
            .expect("purchase line part should load");
        assert!(line_part.is_some());
        assert_eq!(line_part, purchase_part);

        receive_purchase(
            &connection,
            &PurchaseReceiptInput {
                purchase_list_id: 1,
                part_identifier: "UNKNOWN-IC".to_owned(),
                quantity: 1.0,
                location: "Drawer".to_owned(),
                lot: None,
                unit_cost: None,
            },
        )
        .expect("linked line should receive stock");
        let error = update_bom_line(
            &connection,
            &BomLineUpdateInput {
                line_id,
                identifier: None,
                description: None,
                quantity: Some(2.0),
                dnp: None,
                expected_loss: None,
            },
        )
        .expect_err("used revision should remain immutable for edits");
        assert!(error.to_string().contains("immutable after use"));
        let error = delete_bom_line(&connection, line_id)
            .expect_err("used revision should remain immutable for deletion");
        assert!(error.to_string().contains("immutable after use"));
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[test]
    fn links_orphan_purchase_line_and_propagates_to_bom_and_sibling_lists() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "purchase-link".to_owned(),
                description: None,
            },
        )
        .expect("board should be created");
        let path = std::env::temp_dir().join(format!(
            "partnest-purchase-link-bom-{}.csv",
            std::process::id()
        ));
        fs::write(&path, "Reference,Quantity,MPN\nU1,1,UNKNOWN-PURCHASE\n")
            .expect("fixture should be written");
        import_bom(
            &connection,
            &BomImportInput {
                board: "purchase-link".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        create_purchase_list(&connection, "purchase-link", "A")
            .expect("first purchase list should be created");
        create_purchase_list(&connection, "purchase-link", "A")
            .expect("second purchase list should be created");
        let line_id: i64 = connection
            .query_row(
                "SELECT id FROM purchase_lines WHERE purchase_list_id = 1",
                [],
                |row| row.get(0),
            )
            .expect("purchase line should exist");

        let error = link_purchase_line_part(&connection, 999, line_id, "PART-0001")
            .expect_err("unknown list should fail");
        assert!(error.to_string().contains("not found in purchase list"));

        link_purchase_line_part(&connection, 1, line_id, "PART-0001")
            .expect("purchase line should link");
        let bom_part: Option<i64> = connection
            .query_row("SELECT part_id FROM bom_lines", [], |row| row.get(0))
            .expect("BOM line part should load");
        let orphan_purchase_lines: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM purchase_lines WHERE part_id IS NULL",
                [],
                |row| row.get(0),
            )
            .expect("orphan purchase line count should load");
        assert!(bom_part.is_some());
        assert_eq!(orphan_purchase_lines, 0);

        let error = link_purchase_line_part(&connection, 1, line_id, "PART-0001")
            .expect_err("linked line should not be linked again");
        assert!(error.to_string().contains("already linked"));

        receive_purchase(
            &connection,
            &PurchaseReceiptInput {
                purchase_list_id: 1,
                part_identifier: "UNKNOWN-PURCHASE".to_owned(),
                quantity: 1.0,
                location: "Drawer".to_owned(),
                lot: None,
                unit_cost: None,
            },
        )
        .expect("linked purchase line should receive stock");
        fs::remove_file(path).expect("fixture should be removed");
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn updates_board_and_revision_metadata_with_safety_checks() {
        let connection = connection();
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: Some("Old description".to_owned()),
            },
        )
        .expect("board should be created");
        create_board(
            &connection,
            &BoardInput {
                name: "other".to_owned(),
                description: None,
            },
        )
        .expect("second board should be created");
        let message = update_board(
            &connection,
            &BoardUpdateInput {
                board: "controller".to_owned(),
                revision: None,
                name: "main".to_owned(),
                description: Some("Updated description".to_owned()),
                revision_name: None,
                source_file: None,
            },
        )
        .expect("board should update");
        assert_eq!(message, "Updated board main");
        let (description,): (Option<String>,) = connection
            .query_row(
                "SELECT description FROM boards WHERE name = 'main'",
                [],
                |row| Ok((row.get(0)?,)),
            )
            .expect("updated board should exist");
        assert_eq!(description.as_deref(), Some("Updated description"));

        let duplicate = update_board(
            &connection,
            &BoardUpdateInput {
                board: "main".to_owned(),
                revision: None,
                name: "other".to_owned(),
                description: None,
                revision_name: None,
                source_file: None,
            },
        )
        .expect_err("duplicate board name should be rejected");
        assert!(
            duplicate
                .to_string()
                .contains("board already exists: other")
        );

        let path = fixture();
        import_bom(
            &connection,
            &BomImportInput {
                board: "main".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        let message = update_board(
            &connection,
            &BoardUpdateInput {
                board: "main".to_owned(),
                revision: Some("A".to_owned()),
                name: "main".to_owned(),
                description: None,
                revision_name: Some("B".to_owned()),
                source_file: Some("/tmp/main.kicad_sch".to_owned()),
            },
        )
        .expect("revision should update");
        assert_eq!(message, "Updated board main revision B");
        let (revision, source_file): (String, Option<String>) = connection
            .query_row(
                "SELECT br.name, br.source_file
                 FROM board_revisions br
                 JOIN boards b ON b.id = br.board_id
                 WHERE b.name = 'main'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("updated revision should exist");
        assert_eq!(revision, "B");
        assert_eq!(source_file.as_deref(), Some("/tmp/main.kicad_sch"));

        create_purchase_list(&connection, "main", "B").expect("purchase list should be created");
        let immutable = update_board(
            &connection,
            &BoardUpdateInput {
                board: "main".to_owned(),
                revision: Some("B".to_owned()),
                name: "main".to_owned(),
                description: None,
                revision_name: None,
                source_file: Some("/tmp/other.kicad_sch".to_owned()),
            },
        )
        .expect_err("used revision metadata should be immutable");
        assert!(immutable.to_string().contains("immutable after use"));
        fs::remove_file(path).expect("fixture should be removed");
    }
}
