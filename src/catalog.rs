use std::fmt::Write as _;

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

pub(crate) fn update_alias(connection: &Connection, input: &AliasUpdateInput) -> Result<String> {
    let part_id = find_part_id(connection, &input.part_identifier)?;
    let updated = connection
        .execute(
            "UPDATE part_aliases SET value = ?1, kind = ?2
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
             SET name = ?1, value = ?2, unit = ?3, tolerance = ?4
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
pub(crate) struct PartUpdateInput {
    pub(crate) identifier: String,
    pub(crate) company_part_number: String,
    pub(crate) manufacturer: String,
    pub(crate) manufacturer_part_number: String,
    pub(crate) description: String,
    pub(crate) category: Option<String>,
    pub(crate) value: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) currency: String,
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
            "INSERT INTO part_tags (part_id, tag) VALUES (?1, ?2)",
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
    transaction
        .execute(
            "INSERT INTO manufacturers (name) VALUES (?1)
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
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, COALESCE(?9, 'BRL'), ?10, ?11)",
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
                 VALUES (?1, ?2, ?3, ?4, ?5)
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
    transaction.commit().map_err(operation_error)?;

    Ok(format!(
        "Created part {} ({})",
        input.part.part_number, input.part.company_part_number
    ))
}

pub(crate) fn update_part(connection: &Connection, input: &PartUpdateInput) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    transaction
        .execute(
            "INSERT INTO manufacturers (name) VALUES (?1)
             ON CONFLICT(name) DO NOTHING",
            params![input.manufacturer],
        )
        .map_err(operation_error)?;
    let manufacturer_id: i64 = transaction
        .query_row(
            "SELECT id FROM manufacturers WHERE name = ?1",
            params![input.manufacturer],
            |row| row.get(0),
        )
        .map_err(operation_error)?;
    let updated = transaction
        .execute(
            "UPDATE parts
             SET company_part_number = ?1,
                 manufacturer_id = ?2,
                 manufacturer_part_number = ?3,
                 description = ?4,
                 category = ?5,
                 value = ?6,
                 unit = ?7,
                 currency = ?8,
                 updated_at = CURRENT_TIMESTAMP
             WHERE part_number = ?9
                OR company_part_number = ?9
                OR manufacturer_part_number = ?9",
            params![
                input.company_part_number,
                manufacturer_id,
                input.manufacturer_part_number,
                input.description,
                input.category,
                input.value,
                input.unit,
                input.currency,
                input.identifier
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

pub(crate) fn list_parts(connection: &Connection) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description,
                    COALESCE(p.category, ''), COALESCE(p.value, ''),
                    COALESCE(p.unit, ''), p.currency
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             ORDER BY p.part_number",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok(format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?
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
                    COALESCE(p.unit, ''), p.currency
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             WHERE p.id = ?1",
            params![part_id],
            |row| {
                Ok(format!(
                    "part_number={}\ncompany_part_number={}\nmanufacturer={}\nmanufacturer_part_number={}\ndescription={}\ncategory={}\nvalue={}\nunit={}\ncurrency={}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?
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

pub(crate) fn search_parts(connection: &Connection, query: &SearchQuery) -> Result<String> {
    let (sql, value) = match &query.field {
        SearchField::Text => (
            "SELECT DISTINCT p.part_number, p.company_part_number, m.name,
                    p.manufacturer_part_number, p.description
             FROM parts p
             JOIN manufacturers m ON m.id = p.manufacturer_id
             LEFT JOIN part_aliases a ON a.part_id = p.id
             WHERE p.part_number LIKE ?1 OR p.company_part_number LIKE ?1
                OR p.manufacturer_part_number LIKE ?1 OR p.description LIKE ?1
                OR a.value LIKE ?1
             ORDER BY p.part_number",
            format!("%{}%", query.value),
        ),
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
    let rows = match &query.field {
        SearchField::Parameter { .. } => {
            let mut values = value.splitn(2, '\n');
            let name = values.next().unwrap_or_default();
            let parameter_value = values.next().unwrap_or_default();
            statement
                .query_map(params![name, format!("%{parameter_value}%")], row_to_line)
                .map_err(operation_error)?
        }
        _ => statement
            .query_map(params![value], row_to_line)
            .map_err(operation_error)?,
    };

    let mut output = String::new();
    for row in rows {
        output.push_str(&row.map_err(operation_error)?);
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
             SET reference_type = ?1, title = ?2, url = ?3,
                 local_path = ?4, description = ?5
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
            "INSERT INTO part_aliases (part_id, value, kind) VALUES (?1, ?2, ?3)",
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
             VALUES (?1, ?2, ?3, ?4, ?5)",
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
            "INSERT INTO part_tags (part_id, tag) VALUES (?1, ?2)",
            params![part_id, tag],
        )
        .map_err(catalog_constraint_error)?;
    Ok(format!("Added tag to {part_identifier}"))
}

pub(crate) fn find_part_id(connection: &Connection, identifier: &str) -> Result<i64> {
    find_part_id_optional(connection, identifier)?
        .ok_or_else(|| AppError::Operation(format!("part not found: {identifier}")))
}

pub(crate) fn find_part_id_optional(
    connection: &Connection,
    identifier: &str,
) -> Result<Option<i64>> {
    connection
        .query_row(
            "SELECT id FROM parts
             WHERE part_number = ?1
                OR company_part_number = ?1
                OR manufacturer_part_number = ?1
             UNION
             SELECT part_id FROM part_aliases WHERE value = ?1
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
    use rusqlite::Connection;

    use super::{
        AliasInput, ParameterInput, PartInput, ReferenceInput, SearchField, SearchQuery, add_alias,
        add_parameter, add_part, add_reference, add_tag, apply_migration, list_parts, search_parts,
        show_part,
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
    fn lists_all_component_fields() {
        let connection = connection();
        add_part(&connection, &part()).expect("part should be created");
        let listed = list_parts(&connection).expect("parts should be listed");
        let cells = listed
            .lines()
            .next()
            .expect("one part should be listed")
            .split('\t')
            .collect::<Vec<_>>();
        assert_eq!(cells.len(), 9);
        assert_eq!(cells[5], "regulator");
        assert_eq!(cells[8], "BRL");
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

        assert!(error.to_string().contains("catalog constraint failed"));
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
