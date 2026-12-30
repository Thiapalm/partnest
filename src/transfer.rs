use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use csv::Writer;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use crate::{AppError, Result, apply_migrations, database_path, open_database};

#[allow(clippy::too_many_lines)]
pub(crate) fn export_json(data_dir: &Path, output: &Path) -> Result<String> {
    let connection = open_existing_database(data_dir)?;
    let document = json!({
        "format": "partnest-json",
        "version": 2,
        "parts": rows(&connection, "SELECT p.part_number, p.company_part_number, m.name, p.manufacturer_part_number, p.description, p.category, p.value, p.unit, p.footprint, p.symbol FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "company_part_number": row.get::<_, String>(1)?,
                "manufacturer": row.get::<_, String>(2)?,
                "manufacturer_part_number": row.get::<_, String>(3)?,
                "description": row.get::<_, String>(4)?,
                "category": row.get::<_, Option<String>>(5)?,
                "value": row.get::<_, Option<String>>(6)?,
                "unit": row.get::<_, Option<String>>(7)?,
                "footprint": row.get::<_, Option<String>>(8)?,
                "symbol": row.get::<_, Option<String>>(9)?,
            }))
        })?,
        "aliases": rows(&connection, "SELECT p.part_number, a.value, a.kind FROM part_aliases a JOIN parts p ON p.id = a.part_id ORDER BY p.part_number, a.value", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "value": row.get::<_, String>(1)?,
                "kind": row.get::<_, String>(2)?,
            }))
        })?,
        "parameters": rows(&connection, "SELECT p.part_number, pp.name, pp.value, pp.unit, pp.tolerance FROM part_parameters pp JOIN parts p ON p.id = pp.part_id ORDER BY p.part_number, pp.name", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "value": row.get::<_, String>(2)?,
                "unit": row.get::<_, Option<String>>(3)?,
                "tolerance": row.get::<_, Option<String>>(4)?,
            }))
        })?,
        "tags": rows(&connection, "SELECT p.part_number, pt.tag FROM part_tags pt JOIN parts p ON p.id = pt.part_id ORDER BY p.part_number, pt.tag", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "tag": row.get::<_, String>(1)?,
            }))
        })?,
        "references": rows(&connection, "SELECT p.part_number, r.reference_type, r.title, r.url, r.local_path, r.description, r.source, r.accessed_at, r.status FROM part_references pr JOIN parts p ON p.id = pr.part_id JOIN catalog_references r ON r.id = pr.reference_id ORDER BY p.part_number, r.title", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "reference_type": row.get::<_, String>(1)?,
                "title": row.get::<_, String>(2)?,
                "url": row.get::<_, Option<String>>(3)?,
                "local_path": row.get::<_, Option<String>>(4)?,
                "description": row.get::<_, Option<String>>(5)?,
                "source": row.get::<_, Option<String>>(6)?,
                "accessed_at": row.get::<_, Option<String>>(7)?,
                "status": row.get::<_, String>(8)?,
            }))
        })?,
        "stock": rows(&connection, "SELECT p.part_number, l.name, b.quantity_on_hand, b.quantity_reserved, b.quantity_available FROM stock_balances b JOIN parts p ON p.id = b.part_id JOIN locations l ON l.id = b.location_id", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "location": row.get::<_, String>(1)?,
                "quantity_on_hand": row.get::<_, f64>(2)?,
                "quantity_reserved": row.get::<_, f64>(3)?,
                "quantity_available": row.get::<_, f64>(4)?,
            }))
        })?,
        "stock_lots": rows(&connection, "SELECT p.part_number, l.name, sl.lot_code, sl.quantity_on_hand, sl.unit_cost, sl.received_at FROM stock_lots sl JOIN parts p ON p.id = sl.part_id JOIN locations l ON l.id = sl.location_id ORDER BY p.part_number, l.name, sl.id", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "location": row.get::<_, String>(1)?,
                "lot_code": row.get::<_, Option<String>>(2)?,
                "quantity_on_hand": row.get::<_, f64>(3)?,
                "unit_cost": row.get::<_, Option<f64>>(4)?,
                "received_at": row.get::<_, String>(5)?,
            }))
        })?,
        "stock_movements": rows(&connection, "SELECT p.part_number, sm.movement_type, COALESCE(source.name, '-'), COALESCE(destination.name, '-'), sm.quantity, sm.reason, sm.source, sm.created_at, sm.reversal_of, (SELECT reversed.id FROM stock_movements reversed WHERE reversed.reversal_of = sm.id) FROM stock_movements sm JOIN parts p ON p.id = sm.part_id LEFT JOIN locations source ON source.id = sm.source_location_id LEFT JOIN locations destination ON destination.id = sm.destination_location_id ORDER BY sm.id", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "movement_type": row.get::<_, String>(1)?,
                "source_location": row.get::<_, String>(2)?,
                "destination_location": row.get::<_, String>(3)?,
                "quantity": row.get::<_, f64>(4)?,
                "reason": row.get::<_, Option<String>>(5)?,
                "source": row.get::<_, Option<String>>(6)?,
                "created_at": row.get::<_, String>(7)?,
                "reversal_of": row.get::<_, Option<i64>>(8)?,
                "reversed_by": row.get::<_, Option<i64>>(9)?,
            }))
        })?,
        "boards": rows(&connection, "SELECT b.name, b.description, br.name, br.source_file FROM boards b LEFT JOIN board_revisions br ON br.board_id = b.id ORDER BY b.name, br.name", |row| {
            Ok(json!({
                "name": row.get::<_, String>(0)?,
                "description": row.get::<_, Option<String>>(1)?,
                "revision": row.get::<_, Option<String>>(2)?,
                "source_file": row.get::<_, Option<String>>(3)?,
            }))
        })?,
        "bom_lines": rows(&connection, "SELECT b.name, br.name, bl.id, bl.reference, bl.identifier, bl.quantity, bl.dnp, bl.expected_loss, bl.description FROM bom_lines bl JOIN board_revisions br ON br.id = bl.revision_id JOIN boards b ON b.id = br.board_id ORDER BY b.name, br.name, bl.id", |row| {
            Ok(json!({
                "board": row.get::<_, String>(0)?,
                "revision": row.get::<_, String>(1)?,
                "line_id": row.get::<_, i64>(2)?,
                "reference": row.get::<_, String>(3)?,
                "identifier": row.get::<_, String>(4)?,
                "quantity": row.get::<_, f64>(5)?,
                "dnp": row.get::<_, i64>(6)? != 0,
                "expected_loss": row.get::<_, f64>(7)?,
                "description": row.get::<_, Option<String>>(8)?,
            }))
        })?,
        "bom_substitutes": rows(&connection, "SELECT bs.bom_line_id, p.part_number, bs.note FROM bom_substitutes bs JOIN parts p ON p.id = bs.substitute_part_id ORDER BY bs.bom_line_id", |row| {
            Ok(json!({
                "bom_line_id": row.get::<_, i64>(0)?,
                "substitute_part_number": row.get::<_, String>(1)?,
                "note": row.get::<_, Option<String>>(2)?,
            }))
        })?,
        "purchase_lists": rows(&connection, "SELECT id, revision_id, status, created_at FROM purchase_lists ORDER BY id", |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "revision_id": row.get::<_, i64>(1)?,
                "status": row.get::<_, String>(2)?,
                "created_at": row.get::<_, String>(3)?,
            }))
        })?,
        "purchase_lines": rows(&connection, "SELECT purchase_list_id, id, identifier, required_quantity, available_quantity, missing_quantity, received_quantity, reason FROM purchase_lines ORDER BY purchase_list_id, id", |row| {
            Ok(json!({
                "purchase_list_id": row.get::<_, i64>(0)?,
                "id": row.get::<_, i64>(1)?,
                "identifier": row.get::<_, String>(2)?,
                "required_quantity": row.get::<_, f64>(3)?,
                "available_quantity": row.get::<_, f64>(4)?,
                "missing_quantity": row.get::<_, f64>(5)?,
                "received_quantity": row.get::<_, f64>(6)?,
                "reason": row.get::<_, Option<String>>(7)?,
            }))
        })?,
        "purchase_receipts": rows(&connection, "SELECT purchase_list_id, purchase_line_id, quantity, location, lot_code, unit_cost, created_at FROM purchase_receipts ORDER BY id", |row| {
            Ok(json!({
                "purchase_list_id": row.get::<_, i64>(0)?,
                "purchase_line_id": row.get::<_, i64>(1)?,
                "quantity": row.get::<_, f64>(2)?,
                "location": row.get::<_, String>(3)?,
                "lot_code": row.get::<_, Option<String>>(4)?,
                "unit_cost": row.get::<_, Option<f64>>(5)?,
                "created_at": row.get::<_, String>(6)?,
            }))
        })?,
        "build_orders": rows(&connection, "SELECT id, revision_id, quantity_planned, quantity_consumed, status, created_at FROM build_orders ORDER BY id", |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "revision_id": row.get::<_, i64>(1)?,
                "quantity_planned": row.get::<_, f64>(2)?,
                "quantity_consumed": row.get::<_, f64>(3)?,
                "status": row.get::<_, String>(4)?,
                "created_at": row.get::<_, String>(5)?,
            }))
        })?,
        "build_reservations": rows(&connection, "SELECT build_order_id, part_id, location_id, quantity_reserved, quantity_consumed, quantity_released FROM build_reservations ORDER BY id", |row| {
            Ok(json!({
                "build_order_id": row.get::<_, i64>(0)?,
                "part_id": row.get::<_, i64>(1)?,
                "location_id": row.get::<_, i64>(2)?,
                "quantity_reserved": row.get::<_, f64>(3)?,
                "quantity_consumed": row.get::<_, f64>(4)?,
                "quantity_released": row.get::<_, f64>(5)?,
            }))
        })?,
        "build_consumptions": rows(&connection, "SELECT build_order_id, part_id, quantity_installed, quantity_lost, loss_reason, note, created_at FROM build_consumptions ORDER BY id", |row| {
            Ok(json!({
                "build_order_id": row.get::<_, i64>(0)?,
                "part_id": row.get::<_, i64>(1)?,
                "quantity_installed": row.get::<_, f64>(2)?,
                "quantity_lost": row.get::<_, f64>(3)?,
                "loss_reason": row.get::<_, Option<String>>(4)?,
                "note": row.get::<_, Option<String>>(5)?,
                "created_at": row.get::<_, String>(6)?,
            }))
        })?,
    });
    let content = serde_json::to_string_pretty(&document).map_err(operation_error)?;
    fs::write(output, content).map_err(operation_error)?;
    Ok(format!("Exported PartNest data to {}", output.display()))
}

pub(crate) fn backup(data_dir: &Path, output: &Path) -> Result<String> {
    let database = database_path(data_dir);
    if !database.exists() {
        return Err(AppError::Operation(format!(
            "database not found at {}",
            database.display()
        )));
    }
    if let Ok(connection) = open_database(&database) {
        let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    fs::copy(&database, output).map_err(operation_error)?;
    Ok(format!("Created database backup at {}", output.display()))
}

pub(crate) fn export_components_csv(data_dir: &Path, output: &Path) -> Result<String> {
    let connection = open_existing_database(data_dir)?;
    let mut writer = Writer::from_path(output).map_err(operation_error)?;
    writer
        .write_record([
            "part_number",
            "company_part_number",
            "manufacturer",
            "manufacturer_part_number",
            "description",
            "category",
            "value",
            "unit",
            "footprint",
            "symbol",
            "datasheet",
        ])
        .map_err(operation_error)?;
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
            Ok([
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
                row.get::<_, String>(10)?,
            ])
        })
        .map_err(operation_error)?;
    for row in rows {
        writer
            .write_record(row.map_err(operation_error)?)
            .map_err(operation_error)?;
    }
    writer.flush().map_err(operation_error)?;
    Ok(format!("Exported component table to {}", output.display()))
}

pub(crate) fn export_stock_csv(data_dir: &Path, output: &Path) -> Result<String> {
    let connection = open_existing_database(data_dir)?;
    let mut writer = Writer::from_path(output).map_err(operation_error)?;
    writer
        .write_record([
            "part_number",
            "location",
            "quantity_on_hand",
            "quantity_reserved",
            "quantity_available",
            "company_part_number",
            "manufacturer_part_number",
            "value",
            "unit",
        ])
        .map_err(operation_error)?;
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, l.name, b.quantity_on_hand,
                    b.quantity_reserved, b.quantity_available,
                    p.company_part_number, p.manufacturer_part_number,
                    COALESCE(p.value, ''), COALESCE(p.unit, '')
             FROM stock_balances b
             JOIN parts p ON p.id = b.part_id
             JOIN locations l ON l.id = b.location_id
             ORDER BY p.part_number, l.name",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok([
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?.to_string(),
                row.get::<_, f64>(3)?.to_string(),
                row.get::<_, f64>(4)?.to_string(),
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
            ])
        })
        .map_err(operation_error)?;
    for row in rows {
        writer
            .write_record(row.map_err(operation_error)?)
            .map_err(operation_error)?;
    }
    writer.flush().map_err(operation_error)?;
    Ok(format!("Exported stock table to {}", output.display()))
}

pub(crate) fn ensure_daily_backup(data_dir: &Path) -> Result<Option<PathBuf>> {
    let database = database_path(data_dir);
    if !database.exists() {
        return Ok(None);
    }
    let connection = open_database(&database)?;
    let date: String = connection
        .query_row(
            "SELECT strftime('%Y-%m-%d', 'now', 'localtime')",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let directory = daily_backup_directory(data_dir);
    let output = directory.join(format!("partnest-{date}.db"));
    if output.exists() {
        return Ok(None);
    }
    fs::create_dir_all(&directory).map_err(operation_error)?;
    let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let temporary = directory.join(format!(".partnest-{date}-{}.tmp.db", std::process::id()));
    if let Err(error) = fs::copy(&database, &temporary) {
        let _ = fs::remove_file(&temporary);
        return Err(operation_error(error));
    }
    if let Err(error) = fs::rename(&temporary, &output) {
        let _ = fs::remove_file(&temporary);
        return Err(operation_error(error));
    }
    Ok(Some(output))
}

pub(crate) fn daily_backups(data_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(daily_backup_directory(data_dir)) else {
        return Vec::new();
    };
    let mut backups = entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("partnest-")
                        && !name.starts_with('.')
                        && std::path::Path::new(name)
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("db"))
                })
        })
        .collect::<Vec<_>>();
    backups.sort_by(|left, right| right.file_name().cmp(&left.file_name()));
    backups
}

fn daily_backup_directory(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

pub(crate) fn restore(data_dir: &Path, input: &Path) -> Result<String> {
    validate_database(input)?;
    fs::create_dir_all(data_dir).map_err(operation_error)?;
    let database = database_path(data_dir);
    let backup = if database.exists() {
        if let Ok(connection) = open_database(&database) {
            let _ = connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        let backup = automatic_backup_path(data_dir);
        fs::copy(&database, &backup).map_err(operation_error)?;
        Some(backup)
    } else {
        None
    };
    for suffix in ["-wal", "-shm"] {
        let sidecar = sqlite_sidecar(&database, suffix);
        if sidecar.exists() {
            fs::remove_file(sidecar).map_err(operation_error)?;
        }
    }
    fs::copy(input, &database).map_err(operation_error)?;
    let connection = open_database(&database)?;
    apply_migrations(&connection)?;
    Ok(match backup {
        Some(backup) => format!(
            "Restored database to {} (previous database backed up to {})",
            database.display(),
            backup.display()
        ),
        None => format!("Restored database to {}", database.display()),
    })
}

fn automatic_backup_path(data_dir: &Path) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    data_dir.join(format!("partnest.pre-restore-{suffix}.db"))
}

fn sqlite_sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn open_existing_database(data_dir: &Path) -> Result<Connection> {
    let database = database_path(data_dir);
    if !database.exists() {
        return Err(AppError::Operation(format!(
            "database not found at {}",
            database.display()
        )));
    }
    let connection = open_database(&database)?;
    apply_migrations(&connection)?;
    Ok(connection)
}

fn validate_database(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(AppError::Operation(format!(
            "backup not found at {}",
            path.display()
        )));
    }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(operation_error)?;
    let valid: bool = connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_master
                WHERE type = 'table' AND name = '_partnest_migrations'
             )",
            [],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    if !valid {
        return Err(AppError::Operation(
            "input file is not a PartNest database".to_owned(),
        ));
    }
    Ok(())
}

fn rows<F>(connection: &Connection, query: &str, map: F) -> Result<Vec<Value>>
where
    F: Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Value>,
{
    let mut statement = connection.prepare(query).map_err(operation_error)?;
    let rows = statement.query_map([], map).map_err(operation_error)?;
    rows.map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()
}

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{
        backup, daily_backups, ensure_daily_backup, export_components_csv, export_json,
        export_stock_csv, restore, validate_database,
    };
    use crate::catalog::{PartInput, ReferenceInput, add_part, add_reference};
    use crate::inventory::{StockInInput, stock_in};
    use crate::{apply_migrations, database_path, open_database};

    #[test]
    fn exports_initialized_database_and_rejects_plain_file() {
        let root = std::env::temp_dir().join(format!("partnest-transfer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("temporary directory");
        let connection = open_database(&database_path(&root)).expect("database");
        apply_migrations(&connection).expect("migrations");
        let output = root.join("export.json");
        export_json(&root, &output).expect("export should work");
        let exported = fs::read_to_string(&output).expect("export should be readable");
        assert!(exported.contains("\"format\": \"partnest-json\""));
        assert!(exported.contains("\"version\": 2"));
        for section in [
            "aliases",
            "parameters",
            "tags",
            "references",
            "stock_lots",
            "stock_movements",
            "bom_lines",
            "bom_substitutes",
            "purchase_lists",
            "purchase_lines",
            "purchase_receipts",
            "build_orders",
            "build_reservations",
            "build_consumptions",
        ] {
            assert!(
                exported.contains(&format!("\"{section}\"")),
                "missing {section}"
            );
        }
        let invalid = root.join("invalid.db");
        fs::write(&invalid, "not sqlite").expect("invalid file");
        assert!(validate_database(&invalid).is_err());
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }

    #[test]
    fn exports_component_table_as_csv() {
        let root =
            std::env::temp_dir().join(format!("partnest-components-csv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("temporary directory");
        let connection = open_database(&database_path(&root)).expect("database");
        apply_migrations(&connection).expect("migrations");
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-1".to_owned(),
                company_part_number: "CMP-1".to_owned(),
                manufacturer: "ACME".to_owned(),
                manufacturer_part_number: "MPN-1".to_owned(),
                description: "Part, test".to_owned(),
                category: None,
                value: Some("10".to_owned()),
                unit: Some("kOhm".to_owned()),
                footprint: Some("SOT-23".to_owned()),
                symbol: Some("Regulator_Linear:L7805".to_owned()),
            },
        )
        .expect("part should be added");
        add_reference(
            &connection,
            &ReferenceInput {
                part_identifier: "PART-1".to_owned(),
                reference_type: "datasheet".to_owned(),
                title: "Datasheet".to_owned(),
                url: Some("https://example.com/part-1.pdf".to_owned()),
                local_path: None,
                description: None,
            },
        )
        .expect("reference should be added");
        let output = root.join("components.csv");
        export_components_csv(&root, &output).expect("CSV export should work");
        let exported = fs::read_to_string(&output).expect("CSV should be readable");
        assert!(exported.starts_with(
            "part_number,company_part_number,manufacturer,manufacturer_part_number,description,category,value,unit,footprint,symbol,datasheet\n"
        ));
        assert!(exported.contains("\"Part, test\""));
        assert!(exported.contains("Regulator_Linear:L7805"));
        assert!(exported.contains("https://example.com/part-1.pdf"));
        let json_output = root.join("export.json");
        export_json(&root, &json_output).expect("JSON export should work");
        let json_exported = fs::read_to_string(&json_output).expect("JSON should be readable");
        assert!(json_exported.contains("\"symbol\": \"Regulator_Linear:L7805\""));
        assert!(json_exported.contains("\"value\": \"10\""));
        assert!(json_exported.contains("\"unit\": \"kOhm\""));
        assert!(json_exported.contains("\"footprint\": \"SOT-23\""));
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }

    #[test]
    fn exports_stock_table_as_csv() {
        let root = std::env::temp_dir().join(format!("partnest-stock-csv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("temporary directory");
        let connection = open_database(&database_path(&root)).expect("database");
        apply_migrations(&connection).expect("migrations");
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-1".to_owned(),
                company_part_number: "CMP-1".to_owned(),
                manufacturer: "ACME".to_owned(),
                manufacturer_part_number: "MPN-1".to_owned(),
                description: "Part".to_owned(),
                category: None,
                value: Some("10".to_owned()),
                unit: Some("kOhm".to_owned()),
                footprint: None,
                symbol: None,
            },
        )
        .expect("part should be added");
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "PART-1".to_owned(),
                quantity: 2.0,
                location: "Drawer A".to_owned(),
                lot: None,
                unit_cost: None,
                source: "test".to_owned(),
            },
        )
        .expect("stock should be received");

        let output = root.join("stock.csv");
        export_stock_csv(&root, &output).expect("stock CSV export should work");
        let exported = fs::read_to_string(&output).expect("CSV should be readable");
        assert!(exported.starts_with(
            "part_number,location,quantity_on_hand,quantity_reserved,quantity_available,company_part_number,manufacturer_part_number,value,unit\n"
        ));
        assert!(exported.contains("PART-1,Drawer A,2,0,2,CMP-1,MPN-1,10,kOhm"));
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }

    #[test]
    fn creates_one_daily_backup_per_day_and_lists_them() {
        let root =
            std::env::temp_dir().join(format!("partnest-daily-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("temporary directory");
        let connection = open_database(&database_path(&root)).expect("database");
        apply_migrations(&connection).expect("migrations");
        add_part(
            &connection,
            &PartInput {
                part_number: "DAILY-1".to_owned(),
                company_part_number: "DAILY-CMP-1".to_owned(),
                manufacturer: "Acme".to_owned(),
                manufacturer_part_number: "DAILY-MPN-1".to_owned(),
                description: "Daily backup part".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("part should be added");
        drop(connection);

        let first = ensure_daily_backup(&root)
            .expect("daily backup should work")
            .expect("first daily backup should be created");
        assert!(first.exists());
        assert!(
            first
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("partnest-")
                        && std::path::Path::new(name)
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("db"))
                })
        );
        let copied = open_database(&first).expect("backup should be a database");
        let exported_part: String = copied
            .query_row("SELECT part_number FROM parts", [], |row| row.get(0))
            .expect("backup should contain the part");
        assert_eq!(exported_part, "DAILY-1");
        assert!(
            ensure_daily_backup(&root)
                .expect("second check should work")
                .is_none()
        );
        let backups = daily_backups(&root);
        assert_eq!(backups, vec![first]);
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }

    #[test]
    fn restore_creates_automatic_backup_of_previous_database() {
        let root =
            std::env::temp_dir().join(format!("partnest-restore-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir_all(&source).expect("source directory");
        fs::create_dir_all(&target).expect("target directory");

        let source_connection = open_database(&database_path(&source)).expect("source database");
        apply_migrations(&source_connection).expect("source migrations");
        add_part(
            &source_connection,
            &PartInput {
                part_number: "SOURCE-1".to_owned(),
                company_part_number: "SRC-1".to_owned(),
                manufacturer: "Acme".to_owned(),
                manufacturer_part_number: "SRC-MPN".to_owned(),
                description: "Source part".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("source part");
        let backup_file = root.join("source-backup.db");
        backup(&source, &backup_file).expect("backup should be created");
        drop(source_connection);

        let target_connection = open_database(&database_path(&target)).expect("target database");
        apply_migrations(&target_connection).expect("target migrations");
        add_part(
            &target_connection,
            &PartInput {
                part_number: "TARGET-1".to_owned(),
                company_part_number: "TGT-1".to_owned(),
                manufacturer: "Acme".to_owned(),
                manufacturer_part_number: "TGT-MPN".to_owned(),
                description: "Target part".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("target part");
        drop(target_connection);

        let result = restore(&target, &backup_file).expect("restore should succeed");
        assert!(
            result.contains("previous database backed up to"),
            "{result}"
        );
        let restored = open_database(&database_path(&target)).expect("restored database");
        let restored_part: String = restored
            .query_row("SELECT part_number FROM parts", [], |row| row.get(0))
            .expect("restored part should exist");
        assert_eq!(restored_part, "SOURCE-1");

        let automatic_backup = fs::read_dir(&target)
            .expect("target directory should be readable")
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("partnest.pre-restore-"))
            })
            .expect("automatic backup should exist");
        let previous = open_database(&automatic_backup).expect("backup database");
        let previous_part: String = previous
            .query_row("SELECT part_number FROM parts", [], |row| row.get(0))
            .expect("previous part should exist");
        assert_eq!(previous_part, "TARGET-1");
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }
}
