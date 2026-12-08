use std::{fs, path::Path};

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use crate::{AppError, Result, apply_migrations, database_path, open_database};

pub(crate) fn export_json(data_dir: &Path, output: &Path) -> Result<String> {
    let connection = open_existing_database(data_dir)?;
    let document = json!({
        "format": "partnest-json",
        "version": 1,
        "parts": rows(&connection, "SELECT p.part_number, p.company_part_number, m.name, p.manufacturer_part_number, p.description, p.category FROM parts p JOIN manufacturers m ON m.id = p.manufacturer_id", |row| {
            Ok(json!({
                "part_number": row.get::<_, String>(0)?,
                "company_part_number": row.get::<_, String>(1)?,
                "manufacturer": row.get::<_, String>(2)?,
                "manufacturer_part_number": row.get::<_, String>(3)?,
                "description": row.get::<_, String>(4)?,
                "category": row.get::<_, Option<String>>(5)?,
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
        "boards": rows(&connection, "SELECT b.name, b.description, br.name, br.source_file FROM boards b LEFT JOIN board_revisions br ON br.board_id = b.id ORDER BY b.name, br.name", |row| {
            Ok(json!({
                "name": row.get::<_, String>(0)?,
                "description": row.get::<_, Option<String>>(1)?,
                "revision": row.get::<_, Option<String>>(2)?,
                "source_file": row.get::<_, Option<String>>(3)?,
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
    fs::copy(&database, output).map_err(operation_error)?;
    Ok(format!("Created database backup at {}", output.display()))
}

pub(crate) fn restore(data_dir: &Path, input: &Path) -> Result<String> {
    validate_database(input)?;
    fs::create_dir_all(data_dir).map_err(operation_error)?;
    let database = database_path(data_dir);
    fs::copy(input, &database).map_err(operation_error)?;
    let connection = open_database(&database)?;
    apply_migrations(&connection)?;
    Ok(format!("Restored database to {}", database.display()))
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

    use super::{export_json, validate_database};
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
        assert!(
            fs::read_to_string(&output)
                .expect("export should be readable")
                .contains("\"format\": \"partnest-json\"")
        );
        let invalid = root.join("invalid.db");
        fs::write(&invalid, "not sqlite").expect("invalid file");
        assert!(validate_database(&invalid).is_err());
        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }
}
