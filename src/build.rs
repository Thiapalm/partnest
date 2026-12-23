use std::fmt::Write as _;

use rusqlite::{Connection, OptionalExtension, params};

use crate::{AppError, Result, bom, inventory};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BuildReserveInput {
    pub(crate) board: String,
    pub(crate) revision: String,
    pub(crate) quantity: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BuildConsumeInput {
    pub(crate) order_id: i64,
    pub(crate) quantity: f64,
    pub(crate) output_part: Option<String>,
    pub(crate) output_location: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BuildLossInput {
    pub(crate) order_id: i64,
    pub(crate) part: String,
    pub(crate) quantity: f64,
    pub(crate) reason: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Requirement {
    part_id: i64,
    identifier: String,
    installed: f64,
    expected_loss: f64,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn update_status(
    connection: &Connection,
    order_id: i64,
    status: &str,
) -> Result<String> {
    if !matches!(
        status,
        "planned" | "reserved" | "in_progress" | "completed" | "cancelled"
    ) {
        return Err(AppError::Operation(format!(
            "invalid build status: {status}"
        )));
    }
    if status == "cancelled" {
        let current: String = connection
            .query_row(
                "SELECT status FROM build_orders WHERE id = ?1",
                params![order_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(operation_error)?
            .ok_or_else(|| AppError::Operation(format!("build order {order_id} not found")))?;
        return if current == "planned" {
            connection
                .execute(
                    "UPDATE build_orders SET status = 'cancelled' WHERE id = ?1",
                    params![order_id],
                )
                .map_err(operation_error)?;
            Ok(format!(
                "Updated build order {order_id} status to cancelled"
            ))
        } else if current == "reserved" || current == "in_progress" {
            cancel(connection, order_id)
        } else if current == "cancelled" {
            Ok(format!("Build order {order_id} is already cancelled"))
        } else {
            Err(AppError::Operation(format!(
                "build order {order_id} cannot be cancelled from status {current}"
            )))
        };
    }
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let current_status: String = transaction
        .query_row(
            "SELECT status FROM build_orders WHERE id = ?1",
            params![order_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("build order {order_id} not found")))?;
    let planned: f64 = transaction
        .query_row(
            "SELECT quantity_planned FROM build_orders WHERE id = ?1",
            params![order_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("build order {order_id} not found")))?;
    let consumed = if status == "completed" {
        planned
    } else {
        let current: f64 = transaction
            .query_row(
                "SELECT quantity_consumed FROM build_orders WHERE id = ?1",
                params![order_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
        current
    };
    if status == "completed" && current_status != "completed" {
        let mut statement = transaction
            .prepare(
                "SELECT part_id, SUM(quantity_reserved - quantity_consumed - quantity_released)
                 FROM build_reservations
                 WHERE build_order_id = ?1
                 GROUP BY part_id",
            )
            .map_err(operation_error)?;
        let pending = statement
            .query_map(params![order_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
            })
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?;
        drop(statement);
        for (part_id, quantity) in pending {
            if quantity > f64::EPSILON {
                consume_reserved(&transaction, order_id, part_id, quantity)?;
            }
        }
    }
    transaction
        .execute(
            "UPDATE build_orders SET status = ?1, quantity_consumed = ?2 WHERE id = ?3",
            params![status, consumed, order_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Updated build order {order_id} status to {status}"))
}

pub(crate) fn cancel(connection: &Connection, order_id: i64) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let status: String = transaction
        .query_row(
            "SELECT status FROM build_orders
             WHERE id = ?1 AND status IN ('reserved', 'in_progress')",
            params![order_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation("build order cannot be cancelled".to_owned()))?;
    if status == "completed" {
        return Err(AppError::Operation(
            "completed build orders cannot be cancelled".to_owned(),
        ));
    }

    let mut statement = transaction
        .prepare(
            "SELECT id, part_id, location_id, quantity_reserved,
                    quantity_consumed, quantity_released
             FROM build_reservations
             WHERE build_order_id = ?1",
        )
        .map_err(operation_error)?;
    let reservations = statement
        .query_map(params![order_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
            ))
        })
        .map_err(operation_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(operation_error)?;
    for (reservation_id, part_id, location_id, reserved, consumed, released) in reservations {
        let remaining = reserved - consumed - released;
        if remaining <= f64::EPSILON {
            continue;
        }
        transaction
            .execute(
                "UPDATE stock_balances
                 SET quantity_reserved = quantity_reserved - ?1,
                     quantity_available = quantity_available + ?1,
                     updated_at = CURRENT_TIMESTAMP
                 WHERE part_id = ?2 AND location_id = ?3",
                params![remaining, part_id, location_id],
            )
            .map_err(operation_error)?;
        transaction
            .execute(
                "UPDATE build_reservations
                 SET quantity_released = quantity_released + ?1 WHERE id = ?2",
                params![remaining, reservation_id],
            )
            .map_err(operation_error)?;
    }
    drop(statement);
    transaction
        .execute(
            "UPDATE build_orders SET status = 'cancelled' WHERE id = ?1",
            params![order_id],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Cancelled build order {order_id}"))
}

pub(crate) fn delete(connection: &Connection, order_id: i64) -> Result<String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    delete_in_transaction(&transaction, order_id)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!("Deleted build order {order_id}"))
}

#[allow(clippy::too_many_lines)]
pub(crate) fn delete_in_transaction(connection: &Connection, order_id: i64) -> Result<()> {
    let (status, consumed): (String, f64) = connection
        .query_row(
            "SELECT status, quantity_consumed
             FROM build_orders
             WHERE id = ?1",
            params![order_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("build order {order_id} not found")))?;
    if status == "completed" || status == "in_progress" || consumed > f64::EPSILON {
        return Err(AppError::Operation(
            "executed build orders cannot be deleted".to_owned(),
        ));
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
                 WHERE pl.build_order_id = ?1
                 ORDER BY pl.id",
            )
            .map_err(operation_error)?;
        statement
            .query_map(params![order_id], |row| {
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
    for (list_id, list_status, has_receipts) in &purchase_lists {
        if list_status != "waiting" {
            return Err(AppError::Operation(
                "a build with an executed purchase order cannot be deleted".to_owned(),
            ));
        }
        if *has_receipts {
            return Err(AppError::Operation(format!(
                "a build with received purchase list {list_id} cannot be deleted"
            )));
        }
    }
    connection
        .execute(
            "DELETE FROM purchase_lists WHERE build_order_id = ?1",
            params![order_id],
        )
        .map_err(operation_error)?;

    let reservations = {
        let mut statement = connection
            .prepare(
                "SELECT id, part_id, location_id, quantity_reserved,
                        quantity_consumed, quantity_released
                 FROM build_reservations
                 WHERE build_order_id = ?1",
            )
            .map_err(operation_error)?;
        statement
            .query_map(params![order_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, f64>(5)?,
                ))
            })
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?
    };
    for (reservation_id, part_id, location_id, reserved, consumed, released) in reservations {
        let remaining = reserved - consumed - released;
        if remaining <= f64::EPSILON {
            continue;
        }
        connection
            .execute(
                "UPDATE stock_balances
                 SET quantity_reserved = quantity_reserved - ?1,
                     quantity_available = quantity_available + ?1,
                     updated_at = CURRENT_TIMESTAMP
                 WHERE part_id = ?2 AND location_id = ?3",
                params![remaining, part_id, location_id],
            )
            .map_err(operation_error)?;
        connection
            .execute(
                "UPDATE build_reservations
                 SET quantity_released = quantity_released + ?1 WHERE id = ?2",
                params![remaining, reservation_id],
            )
            .map_err(operation_error)?;
    }
    connection
        .execute("DELETE FROM build_orders WHERE id = ?1", params![order_id])
        .map_err(operation_error)?;
    Ok(())
}

pub(crate) fn apply_migration(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(
            "
            CREATE TABLE IF NOT EXISTS build_orders (
                id INTEGER PRIMARY KEY,
                revision_id INTEGER NOT NULL REFERENCES board_revisions(id),
                quantity_planned REAL NOT NULL CHECK(quantity_planned > 0),
                quantity_consumed REAL NOT NULL DEFAULT 0 CHECK(quantity_consumed >= 0),
                status TEXT NOT NULL DEFAULT 'planned',
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS build_reservations (
                id INTEGER PRIMARY KEY,
                build_order_id INTEGER NOT NULL REFERENCES build_orders(id) ON DELETE CASCADE,
                part_id INTEGER NOT NULL REFERENCES parts(id),
                location_id INTEGER NOT NULL REFERENCES locations(id),
                quantity_reserved REAL NOT NULL CHECK(quantity_reserved > 0),
                quantity_consumed REAL NOT NULL DEFAULT 0 CHECK(quantity_consumed >= 0),
                quantity_released REAL NOT NULL DEFAULT 0 CHECK(quantity_released >= 0)
            );

            CREATE TABLE IF NOT EXISTS build_consumptions (
                id INTEGER PRIMARY KEY,
                build_order_id INTEGER NOT NULL REFERENCES build_orders(id) ON DELETE CASCADE,
                part_id INTEGER NOT NULL REFERENCES parts(id),
                quantity_installed REAL NOT NULL DEFAULT 0 CHECK(quantity_installed >= 0),
                quantity_lost REAL NOT NULL DEFAULT 0 CHECK(quantity_lost >= 0),
                loss_reason TEXT,
                note TEXT,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE INDEX IF NOT EXISTS idx_build_reservations_order
                ON build_reservations(build_order_id, part_id);
            CREATE INDEX IF NOT EXISTS idx_build_consumptions_order
                ON build_consumptions(build_order_id, part_id);
            ",
        )
        .map_err(operation_error)
}

pub(crate) fn plan(connection: &Connection, board: &str, revision: &str) -> Result<String> {
    let buildable = available_quantity(connection, board, revision)?;
    Ok(format!(
        "board={board}\trevision={revision}\tbuildable={buildable:.0}"
    ))
}

pub(crate) fn prepare(
    connection: &Connection,
    board: &str,
    revision: &str,
    quantity: f64,
) -> Result<String> {
    inventory::validate_quantity(quantity)?;
    let available = available_quantity(connection, board, revision)?;
    if available + f64::EPSILON >= quantity {
        let order_id = reserve_with_id(
            connection,
            &BuildReserveInput {
                board: board.to_owned(),
                revision: revision.to_owned(),
                quantity,
            },
        )?;
        Ok(format!("reserved build order {order_id}"))
    } else {
        let order_id = create_planned_order_id(connection, board, revision, quantity)?;
        let purchase_message = bom::create_purchase_list_for_order(
            connection,
            board,
            revision,
            quantity,
            Some(order_id),
        )?;
        Ok(format!("planned order {order_id}; {purchase_message}"))
    }
}

pub(crate) fn create_planned_order_id(
    connection: &Connection,
    board: &str,
    revision: &str,
    quantity: f64,
) -> Result<i64> {
    inventory::validate_quantity(quantity)?;
    let revision_id = find_revision_id(connection, board, revision)?;
    let order_id = connection
        .query_row(
            "INSERT INTO build_orders (revision_id, quantity_planned, status)
             VALUES (?1, ?2, 'planned') RETURNING id",
            params![revision_id, quantity],
            |row| row.get::<_, i64>(0),
        )
        .map_err(operation_error)?;
    Ok(order_id)
}

pub(crate) fn available_quantity(
    connection: &Connection,
    board: &str,
    revision: &str,
) -> Result<f64> {
    let revision_id = find_revision_id(connection, board, revision)?;
    let requirements = requirements(connection, revision_id)?;
    let mut buildable = f64::INFINITY;
    for requirement in requirements {
        let needed = requirement.installed + requirement.expected_loss;
        if needed <= 0.0 {
            continue;
        }
        let available: f64 = connection
            .query_row(
                "SELECT COALESCE(SUM(quantity_available), 0)
                 FROM stock_balances WHERE part_id = ?1",
                params![requirement.part_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
        buildable = buildable.min((available / needed).floor());
    }
    if buildable.is_infinite() {
        buildable = 0.0;
    }
    Ok(buildable)
}

pub(crate) fn report(connection: &Connection) -> Result<String> {
    let mut statement = connection
        .prepare(
            "SELECT bo.id, b.name, br.name, bo.status,
                    bo.quantity_planned, bo.quantity_consumed,
                    COALESCE(SUM(bc.quantity_installed), 0),
                    COALESCE(SUM(bc.quantity_lost), 0),
                    COALESCE(pl.id, 0),
                    COALESCE((
                        SELECT SUM(sm.quantity * COALESCE(sm.unit_cost, 0))
                        FROM stock_movements sm
                        WHERE sm.movement_type = 'build-consumption'
                          AND sm.reason = 'build-order:' || bo.id
                    ), 0)
             FROM build_orders bo
             JOIN board_revisions br ON br.id = bo.revision_id
             JOIN boards b ON b.id = br.board_id
             LEFT JOIN build_consumptions bc ON bc.build_order_id = bo.id
             LEFT JOIN purchase_lists pl ON pl.build_order_id = bo.id
             GROUP BY bo.id, b.name, br.name, bo.status,
                      bo.quantity_planned, bo.quantity_consumed
             ORDER BY bo.id",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, f64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, f64>(9)?,
            ))
        })
        .map_err(operation_error)?;
    let mut output = String::new();
    let mut count = 0;
    for row in rows {
        let (id, board, revision, status, planned, consumed, installed, lost, purchase_list, cost) =
            row.map_err(operation_error)?;
        count += 1;
        writeln!(
            output,
            "{id}\t{board}\t{revision}\t{status}\t{planned:.0}\t{consumed:.0}\t{installed:.0}\t{lost:.0}\tpurchase_list={purchase_list}\t{cost:.2}"
        )
        .map_err(operation_error)?;
    }
    if count == 0 {
        return Ok("No build orders to report".to_owned());
    }
    Ok(output.trim_end().to_owned())
}

pub(crate) fn reserve(connection: &Connection, input: &BuildReserveInput) -> Result<String> {
    let order_id = reserve_with_id(connection, input)?;
    Ok(format!(
        "Reserved build order {order_id} for {:.0} board(s)",
        input.quantity
    ))
}

fn reserve_with_id(connection: &Connection, input: &BuildReserveInput) -> Result<i64> {
    inventory::validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let revision_id = find_revision_id(&transaction, &input.board, &input.revision)?;
    let requirements = requirements(&transaction, revision_id)?;
    for requirement in &requirements {
        let needed = (requirement.installed + requirement.expected_loss) * input.quantity;
        let available: f64 = transaction
            .query_row(
                "SELECT COALESCE(SUM(quantity_available), 0)
                 FROM stock_balances WHERE part_id = ?1",
                params![requirement.part_id],
                |row| row.get(0),
            )
            .map_err(operation_error)?;
        if available + f64::EPSILON < needed {
            return Err(AppError::Operation(format!(
                "insufficient stock for {}: requested {needed:.3}, available {available:.3}",
                requirement.identifier
            )));
        }
    }
    let order_id = transaction
        .query_row(
            "INSERT INTO build_orders (revision_id, quantity_planned, status)
             VALUES (?1, ?2, 'reserved') RETURNING id",
            params![revision_id, input.quantity],
            |row| row.get::<_, i64>(0),
        )
        .map_err(operation_error)?;
    for requirement in requirements {
        let mut remaining = (requirement.installed + requirement.expected_loss) * input.quantity;
        let mut statement = transaction
            .prepare(
                "SELECT part_id, location_id, quantity_available
                 FROM stock_balances
                 WHERE part_id = ?1 AND quantity_available > 0
                 ORDER BY location_id",
            )
            .map_err(operation_error)?;
        let balances = statement
            .query_map(params![requirement.part_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, f64>(2)?,
                ))
            })
            .map_err(operation_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(operation_error)?;
        for (part_id, location_id, available) in balances {
            if remaining <= f64::EPSILON {
                break;
            }
            let reserved = remaining.min(available);
            transaction
                .execute(
                    "UPDATE stock_balances
                     SET quantity_reserved = quantity_reserved + ?1,
                         quantity_available = quantity_available - ?1,
                         updated_at = CURRENT_TIMESTAMP
                     WHERE part_id = ?2 AND location_id = ?3",
                    params![reserved, part_id, location_id],
                )
                .map_err(operation_error)?;
            transaction
                .execute(
                    "INSERT INTO build_reservations
                        (build_order_id, part_id, location_id, quantity_reserved)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![order_id, part_id, location_id, reserved],
                )
                .map_err(operation_error)?;
            remaining -= reserved;
        }
    }
    transaction.commit().map_err(operation_error)?;
    Ok(order_id)
}

pub(crate) fn consume(connection: &Connection, input: &BuildConsumeInput) -> Result<String> {
    inventory::validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let (revision_id, planned, consumed): (i64, f64, f64) = transaction
        .query_row(
            "SELECT revision_id, quantity_planned, quantity_consumed
             FROM build_orders WHERE id = ?1 AND status IN ('reserved', 'in_progress')",
            params![input.order_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation("build order is not available".to_owned()))?;
    if consumed + input.quantity > planned + f64::EPSILON {
        return Err(AppError::Operation(
            "consumption exceeds planned build quantity".to_owned(),
        ));
    }
    let requirements = requirements(&transaction, revision_id)?;
    for requirement in requirements {
        let total = (requirement.installed + requirement.expected_loss) * input.quantity;
        consume_reserved(&transaction, input.order_id, requirement.part_id, total)?;
        transaction
            .execute(
                "INSERT INTO build_consumptions
                    (build_order_id, part_id, quantity_installed, quantity_lost, loss_reason)
                 VALUES (?1, ?2, ?3, ?4, 'expected-loss')",
                params![
                    input.order_id,
                    requirement.part_id,
                    requirement.installed * input.quantity,
                    requirement.expected_loss * input.quantity
                ],
            )
            .map_err(operation_error)?;
    }
    let new_consumed = consumed + input.quantity;
    let status = if new_consumed + f64::EPSILON >= planned {
        "completed"
    } else {
        "in_progress"
    };
    transaction
        .execute(
            "UPDATE build_orders SET quantity_consumed = ?1, status = ?2 WHERE id = ?3",
            params![new_consumed, status, input.order_id],
        )
        .map_err(operation_error)?;
    match (&input.output_part, &input.output_location) {
        (Some(part), Some(location)) => {
            inventory::stock_in_transaction(
                &transaction,
                &inventory::StockInInput {
                    part_identifier: part.clone(),
                    quantity: input.quantity,
                    location: location.clone(),
                    lot: None,
                    unit_cost: None,
                    source: format!("build-order:{}", input.order_id),
                },
            )?;
        }
        (None, None) => {}
        _ => {
            return Err(AppError::InvalidArguments(
                "assembled board and output location must be provided together".to_owned(),
            ));
        }
    }
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Consumed {:.3} board(s) from build order {}",
        input.quantity, input.order_id
    ))
}

pub(crate) fn loss(connection: &Connection, input: &BuildLossInput) -> Result<String> {
    inventory::validate_quantity(input.quantity)?;
    let transaction = connection
        .unchecked_transaction()
        .map_err(operation_error)?;
    let part_id = crate::catalog::find_part_id(&transaction, &input.part)?;
    let revision_id: i64 = transaction
        .query_row(
            "SELECT revision_id FROM build_orders WHERE id = ?1",
            params![input.order_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("build order {} not found", input.order_id)))?;
    let allowed = requirements(&transaction, revision_id)?
        .into_iter()
        .any(|requirement| requirement.part_id == part_id);
    if !allowed {
        return Err(AppError::Operation(format!(
            "component {} is not part of build order {} BOM",
            input.part, input.order_id
        )));
    }
    consume_reserved(&transaction, input.order_id, part_id, input.quantity)?;
    transaction
        .execute(
            "INSERT INTO build_consumptions
                (build_order_id, part_id, quantity_lost, loss_reason)
             VALUES (?1, ?2, ?3, ?4)",
            params![input.order_id, part_id, input.quantity, input.reason],
        )
        .map_err(operation_error)?;
    transaction.commit().map_err(operation_error)?;
    Ok(format!(
        "Registered {:.3} lost unit(s) for build order {}",
        input.quantity, input.order_id
    ))
}

fn consume_reserved(
    connection: &Connection,
    order_id: i64,
    part_id: i64,
    mut quantity: f64,
) -> Result<()> {
    let mut statement = connection
        .prepare(
            "SELECT id, location_id, quantity_reserved, quantity_consumed, quantity_released
             FROM build_reservations
             WHERE build_order_id = ?1 AND part_id = ?2
             ORDER BY id",
        )
        .map_err(operation_error)?;
    let reservations = statement
        .query_map(params![order_id, part_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })
        .map_err(operation_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(operation_error)?;
    for (reservation_id, location_id, reserved, consumed, released) in reservations {
        if quantity <= f64::EPSILON {
            break;
        }
        let remaining = reserved - consumed - released;
        let used = quantity.min(remaining);
        if used <= f64::EPSILON {
            continue;
        }
        let unit_cost = inventory::consume_lots(connection, part_id, location_id, used)?;
        connection
            .execute(
                "UPDATE stock_balances
                 SET quantity_on_hand = quantity_on_hand - ?1,
                     quantity_reserved = quantity_reserved - ?1,
                     updated_at = CURRENT_TIMESTAMP
                 WHERE part_id = ?2 AND location_id = ?3",
                params![used, part_id, location_id],
            )
            .map_err(operation_error)?;
        connection
            .execute(
                "UPDATE build_reservations
                 SET quantity_consumed = quantity_consumed + ?1 WHERE id = ?2",
                params![used, reservation_id],
            )
            .map_err(operation_error)?;
        connection
            .execute(
                "INSERT INTO stock_movements
                    (part_id, source_location_id, quantity, movement_type, reason, unit_cost)
                 VALUES (?1, ?2, ?3, 'build-consumption', ?4, ?5)",
                params![
                    part_id,
                    location_id,
                    used,
                    format!("build-order:{order_id}"),
                    unit_cost
                ],
            )
            .map_err(operation_error)?;
        quantity -= used;
    }
    if quantity > f64::EPSILON {
        return Err(AppError::Operation(
            "build order does not have enough reserved stock".to_owned(),
        ));
    }
    Ok(())
}

fn requirements(connection: &Connection, revision_id: i64) -> Result<Vec<Requirement>> {
    let mut statement = connection
        .prepare(
            "SELECT part_id, MIN(identifier),
                    SUM(CASE WHEN dnp = 0 THEN quantity ELSE 0 END),
                    SUM(CASE WHEN dnp = 0 THEN expected_loss ELSE 0 END)
             FROM bom_lines
             WHERE revision_id = ?1 AND part_id IS NOT NULL
             GROUP BY part_id",
        )
        .map_err(operation_error)?;
    let rows = statement
        .query_map(params![revision_id], |row| {
            Ok(Requirement {
                part_id: row.get(0)?,
                identifier: row.get(1)?,
                installed: row.get(2)?,
                expected_loss: row.get(3)?,
            })
        })
        .map_err(operation_error)?;
    rows.map(|row| row.map_err(operation_error))
        .collect::<Result<Vec<_>>>()
}

fn find_revision_id(connection: &Connection, board: &str, revision: &str) -> Result<i64> {
    connection
        .query_row(
            "SELECT br.id FROM board_revisions br
             JOIN boards b ON b.id = br.board_id
             WHERE b.name = ?1 AND br.name = ?2",
            params![board, revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(operation_error)?
        .ok_or_else(|| AppError::Operation(format!("revision not found: {board} {revision}")))
}

fn operation_error(error: impl std::fmt::Display) -> AppError {
    AppError::Operation(error.to_string())
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{
        BuildConsumeInput, BuildLossInput, BuildReserveInput, apply_migration, cancel, consume,
        create_planned_order_id, delete, loss, plan, prepare, report, reserve, update_status,
    };
    use crate::{
        bom::{
            BoardInput, BomImportInput, apply_migration as apply_bom_migration,
            apply_purchase_receiving_migration, create_board, import_bom,
        },
        catalog::{PartInput, add_part, apply_migration as apply_catalog_migration},
        inventory::{StockInInput, apply_migration as apply_inventory_migration, stock_in},
    };

    fn connection() -> Connection {
        let connection = Connection::open_in_memory().expect("database should open");
        apply_catalog_migration(&connection).expect("catalog schema should exist");
        apply_inventory_migration(&connection).expect("inventory schema should exist");
        apply_bom_migration(&connection).expect("BOM schema should exist");
        apply_purchase_receiving_migration(&connection)
            .expect("purchase receiving schema should exist");
        apply_migration(&connection).expect("build schema should exist");
        add_part(
            &connection,
            &PartInput {
                part_number: "PART-1".to_owned(),
                company_part_number: "CMP-1".to_owned(),
                manufacturer: "TI".to_owned(),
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
        create_board(
            &connection,
            &BoardInput {
                name: "controller".to_owned(),
                description: None,
            },
        )
        .expect("board should exist");
        let path = std::env::temp_dir().join(format!(
            "partnest-build-test-{}-{}.csv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock should be after epoch")
                .as_nanos()
        ));
        std::fs::write(&path, "Reference,Quantity,MPN\nU1,1,LM7805\n").expect("fixture");
        import_bom(
            &connection,
            &BomImportInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                file: path.clone(),
            },
        )
        .expect("BOM should import");
        std::fs::remove_file(path).expect("fixture should be removed");
        stock_in(
            &connection,
            &StockInInput {
                part_identifier: "LM7805".to_owned(),
                quantity: 3.0,
                location: "Drawer".to_owned(),
                lot: None,
                unit_cost: Some(0.50),
                source: "test".to_owned(),
            },
        )
        .expect("stock should exist");
        connection
    }

    #[test]
    fn reserves_and_consumes_build() {
        let connection = connection();
        assert!(
            plan(&connection, "controller", "A")
                .expect("plan should work")
                .contains("buildable=3")
        );
        let message = reserve(
            &connection,
            &BuildReserveInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                quantity: 2.0,
            },
        )
        .expect("reserve should work");
        assert!(message.contains("order 1"));
        let purchase_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM purchase_lists", [], |row| row.get(0))
            .expect("purchase list count should be available");
        assert_eq!(purchase_count, 0);
        consume(
            &connection,
            &BuildConsumeInput {
                order_id: 1,
                quantity: 1.0,
                output_part: None,
                output_location: None,
            },
        )
        .expect("consume should work");
        let linked_list_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM purchase_lists WHERE build_order_id = 1",
                [],
                |row| row.get(0),
            )
            .expect("reserved build should have a purchase list");
        assert_eq!(linked_list_count, 0);
        let report = report(&connection).expect("build report should work");
        assert!(report.contains("1\tcontroller\tA\tin_progress"));
        assert!(report.contains("purchase_list=0"));
        assert!(report.contains("\t0.50"));
        let stock = crate::inventory::stock(&connection, None).expect("stock should work");
        assert!(stock.contains("\t2\t1\t1\t"));
        cancel(&connection, 1).expect("cancel should work");
        let stock = crate::inventory::stock(&connection, None).expect("stock should work");
        assert!(stock.contains("\t2\t0\t2\t"));
    }

    #[test]
    fn creates_planned_order_when_stock_is_insufficient() {
        let connection = connection();
        let message = prepare(&connection, "controller", "A", 10.0)
            .expect("prepare should create a purchase-backed order");
        assert!(message.contains("planned order 1"));
        let purchase_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM purchase_lists", [], |row| row.get(0))
            .expect("purchase list should be created");
        assert_eq!(purchase_count, 1);
        let (status, build_order_id): (String, Option<i64>) = connection
            .query_row(
                "SELECT build_orders.status, purchase_lists.build_order_id
                 FROM build_orders
                 JOIN purchase_lists ON purchase_lists.build_order_id = build_orders.id",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("planned order and purchase list should be linked");
        assert_eq!(status, "planned");
        assert_eq!(build_order_id, Some(1));
    }

    #[test]
    fn deletes_unexecuted_build_and_waiting_purchase_list() {
        let connection = connection();
        prepare(&connection, "controller", "A", 10.0).expect("planned order should be created");

        delete(&connection, 1).expect("unexecuted order should be deleted");

        let build_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM build_orders", [], |row| row.get(0))
            .expect("build count should be available");
        let purchase_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM purchase_lists", [], |row| row.get(0))
            .expect("purchase count should be available");
        assert_eq!(build_count, 0);
        assert_eq!(purchase_count, 0);
    }

    #[test]
    fn deletes_reserved_build_and_releases_stock() {
        let connection = connection();
        reserve(
            &connection,
            &BuildReserveInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                quantity: 2.0,
            },
        )
        .expect("build should be reserved");

        delete(&connection, 1).expect("reserved order should be deleted");

        let (available, reserved): (f64, f64) = connection
            .query_row(
                "SELECT quantity_available, quantity_reserved FROM stock_balances",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("stock balance should be available");
        assert_eq!(available, 3.0);
        assert_eq!(reserved, 0.0);
    }

    #[test]
    fn rejects_deleting_executed_build() {
        let connection = connection();
        reserve(
            &connection,
            &BuildReserveInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                quantity: 1.0,
            },
        )
        .expect("build should be reserved");
        consume(
            &connection,
            &BuildConsumeInput {
                order_id: 1,
                quantity: 1.0,
                output_part: None,
                output_location: None,
            },
        )
        .expect("build should be consumed");

        let error = delete(&connection, 1).expect_err("executed order must be retained");
        assert!(error.to_string().contains("executed"));
    }

    #[test]
    fn deletes_all_waiting_purchase_lists_for_build() {
        let connection = connection();
        prepare(&connection, "controller", "A", 10.0).expect("planned order should be created");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, build_order_id, status)
                 SELECT revision_id, id, 'waiting' FROM build_orders WHERE id = 1",
                [],
            )
            .expect("second purchase list should be inserted");

        delete(&connection, 1).expect("build with waiting lists should be deleted");

        let purchase_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM purchase_lists", [], |row| row.get(0))
            .expect("purchase count should be available");
        assert_eq!(purchase_count, 0);
    }

    #[test]
    fn refuses_deleting_build_when_any_purchase_list_is_executed() {
        let connection = connection();
        prepare(&connection, "controller", "A", 10.0).expect("planned order should be created");
        connection
            .execute(
                "INSERT INTO purchase_lists (revision_id, build_order_id, status)
                 SELECT revision_id, id, 'executed' FROM build_orders WHERE id = 1",
                [],
            )
            .expect("executed purchase list should be inserted");

        let error = delete(&connection, 1).expect_err("executed list should block deletion");
        assert!(error.to_string().contains("executed purchase order"));

        let (build_count, purchase_count): (i64, i64) = connection
            .query_row(
                "SELECT (SELECT COUNT(*) FROM build_orders),
                        (SELECT COUNT(*) FROM purchase_lists)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("counts should be available");
        assert_eq!(build_count, 1);
        assert_eq!(purchase_count, 2);
    }

    #[test]
    fn rejects_loss_component_outside_bom() {
        let connection = connection();
        add_part(
            &connection,
            &crate::catalog::PartInput {
                part_number: "PART-ALT".to_owned(),
                company_part_number: "CMP-ALT".to_owned(),
                manufacturer: "TI".to_owned(),
                manufacturer_part_number: "LM7805-ALT".to_owned(),
                description: "Outside BOM".to_owned(),
                category: None,
                value: None,
                unit: None,
                footprint: None,
                symbol: None,
            },
        )
        .expect("outside component should be created");
        reserve(
            &connection,
            &BuildReserveInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                quantity: 1.0,
            },
        )
        .expect("build should be reserved");
        let error = loss(
            &connection,
            &BuildLossInput {
                order_id: 1,
                part: "LM7805-ALT".to_owned(),
                quantity: 1.0,
                reason: "test".to_owned(),
            },
        )
        .expect_err("outside BOM loss should fail");
        assert!(error.to_string().contains("not part of build order"));
    }

    #[test]
    fn updates_build_status_directly() {
        let connection = connection();
        reserve(
            &connection,
            &BuildReserveInput {
                board: "controller".to_owned(),
                revision: "A".to_owned(),
                quantity: 2.0,
            },
        )
        .expect("build should be reserved");
        let order_id = 1;
        update_status(&connection, order_id, "in_progress").expect("status should be updated");
        let status: String = connection
            .query_row(
                "SELECT status FROM build_orders WHERE id = ?1",
                [order_id],
                |row| row.get(0),
            )
            .expect("status should exist");
        assert_eq!(status, "in_progress");
        update_status(&connection, order_id, "completed").expect("completion should update status");
        let (status, consumed): (String, f64) = connection
            .query_row(
                "SELECT status, quantity_consumed FROM build_orders WHERE id = ?1",
                [order_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("completed build should exist");
        assert_eq!(status, "completed");
        assert_eq!(consumed, 2.0);
        let (on_hand, reserved, available): (f64, f64, f64) = connection
            .query_row(
                "SELECT quantity_on_hand, quantity_reserved, quantity_available
                 FROM stock_balances",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("stock balances should exist");
        assert_eq!(on_hand, 1.0);
        assert_eq!(reserved, 0.0);
        assert_eq!(available, 1.0);
    }

    #[test]
    fn creates_planned_order_directly() {
        let connection = connection();
        let order_id = create_planned_order_id(&connection, "controller", "A", 10.0)
            .expect("planned order should be created");
        assert_eq!(order_id, 1);
        let row: (String, f64) = connection
            .query_row(
                "SELECT status, quantity_planned FROM build_orders WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("planned order should be persisted");
        assert_eq!(row.0, "planned");
        assert_eq!(row.1, 10.0);
    }
}
