use std::fmt::Write as _;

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
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE INDEX IF NOT EXISTS idx_stock_lots_part_location
                ON stock_lots(part_id, location_id, received_at);
            CREATE INDEX IF NOT EXISTS idx_stock_movements_part_created
                ON stock_movements(part_id, created_at);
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

pub(crate) fn stock(connection: &Connection, search: Option<&str>) -> Result<String> {
    let pattern = search.map(|value| format!("%{value}%"));
    let mut statement = connection
        .prepare(
            "SELECT p.part_number, l.name, b.quantity_on_hand,
                    b.quantity_reserved, b.quantity_available,
                    p.company_part_number, p.manufacturer_part_number
             FROM stock_balances b
             JOIN parts p ON p.id = b.part_id
             JOIN locations l ON l.id = b.location_id
             WHERE (?1 IS NULL OR p.part_number LIKE ?1
                    OR p.company_part_number LIKE ?1
                    OR p.manufacturer_part_number LIKE ?1)
             ORDER BY p.part_number, l.name",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![pattern], |row| {
            Ok(format!(
                "{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?
            ))
        })
        .map_err(operation_error)?;

    let mut output = String::new();
    for row in rows {
        output.push_str(&row.map_err(operation_error)?);
        output.push('\n');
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
            "{part}\t{on_hand:.3}\t{reserved:.3}\t{available:.3}\t{value:.2}"
        )
        .map_err(operation_error)?;
    }
    if count == 0 {
        return Ok("No stock to report".to_owned());
    }
    writeln!(
        output,
        "TOTAL\t{total_on_hand:.3}\t{total_reserved:.3}\t{total_available:.3}\t{total_value:.2}"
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
                    COALESCE(sm.reason, ''), sm.created_at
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
                "{}\t{:.3}\t{}\t{}\t{}\t{}",
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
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
                "{part}\t{location}\tbalance_on_hand={on_hand:.3}\tlot_total={lot_total:.3}\
                 \treserved={reserved:.3}\tavailable={available:.3}"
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
    use rusqlite::Connection;

    use super::{
        StockInInput, StockMoveInput, StockOutInput, apply_migration, history, reconcile, report,
        stock, stock_in, stock_move, stock_out,
    };
    use crate::catalog::{PartInput, add_part, apply_migration as apply_catalog_migration};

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
                value: None,
                unit: None,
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
        assert!(result.contains("7.000"));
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
                .contains("issue")
        );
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
        assert!(result.contains("PART-0001\t10.000\t0.000\t10.000\t2.50"));
        assert!(result.contains("TOTAL\t10.000\t0.000\t10.000\t2.50"));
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
                .contains("2.000")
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
        assert!(result.contains("Drawer A1\t3.000"));
        assert!(result.contains("Bench\t2.000"));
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
}
