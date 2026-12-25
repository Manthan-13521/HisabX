//! Short lookup codes never replace the UUID used by accounting.
use crate::error::{AppError, AppResult};
use rand::seq::SliceRandom;
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn normalize(city: &str) -> AppResult<String> {
    let city = city.split_whitespace().collect::<Vec<_>>().join(" ");
    if city.chars().count() > 100 {
        return Err(AppError::Validation(
            "City must be at most 100 characters".into(),
        ));
    }
    Ok(city)
}

// Called inside the customer's write transaction. Prefer a city prefix, then
// an unused prefix, then share spare capacity if all 100 are in use.
pub(super) fn assign(conn: &Connection, id: &str, city: &str) -> AppResult<()> {
    let key = city.to_lowercase();
    let preferred: Option<String> = conn
        .query_row(
            "SELECT substr(code,1,2) FROM customer_codes
         WHERE issue_city=?1 AND customer_id IS NOT NULL AND code IS NOT NULL ORDER BY rowid DESC LIMIT 1",
            [&key],
            |row| row.get(0),
        )
        .optional()?;
    let mut pool = match preferred {
        Some(prefix) => free_codes(conn, &prefix)?,
        None => Vec::new(),
    };
    if pool.is_empty() {
        let mut used = [0i64; 100];
        let mut stmt = conn.prepare_cached(
            "SELECT CAST(substr(code,1,2) AS INTEGER), count(*) FROM customer_codes WHERE code IS NOT NULL GROUP BY 1",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            used[row.get::<_, u8>(0)? as usize] = row.get(1)?;
        }
        let prefix = (10..100)
            .chain(0..10)
            .filter(|&p| used[p] < 1000)
            .min_by_key(|&p| used[p])
            .ok_or_else(|| {
                AppError::Validation("All five-digit customer IDs have been issued.".into())
            })?;
        pool = free_codes(conn, &format!("{prefix:02}"))?;
    }
    let code = pool
        .pop()
        .ok_or_else(|| AppError::Conflict("Customer ID unavailable".into()))?;
    conn.execute(
        "INSERT INTO customer_codes(code,customer_id,city,issue_city) VALUES (?1,?2,?3,?4)",
        params![code, id, city, key],
    )?;
    Ok(())
}

fn free_codes(conn: &Connection, prefix: &str) -> AppResult<Vec<String>> {
    let mut taken = [false; 1000];
    let mut stmt = conn.prepare_cached(
        "SELECT CAST(substr(code,3) AS INTEGER) FROM customer_codes WHERE code BETWEEN ?1 AND ?2",
    )?;
    let mut rows = stmt.query([format!("{prefix}000"), format!("{prefix}999")])?;
    while let Some(row) = rows.next()? {
        taken[row.get::<_, u16>(0)? as usize] = true;
    }
    let mut pool: Vec<_> = (0..1000)
        .filter(|&s| !taken[s])
        .map(|s| format!("{prefix}{s:03}"))
        .collect();
    pool.shuffle(&mut rand::thread_rng());
    Ok(pool)
}

pub(crate) fn install(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(include_str!("../../migrations/024_customer_codes.sql"))?;
    // Older records have no verified city. Shuffle once per block, never per row.
    let mut stmt = conn.prepare(
        "SELECT id FROM customers WHERE NOT EXISTS
        (SELECT 1 FROM customer_codes WHERE customer_id=customers.id) ORDER BY id",
    )?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut insert =
        conn.prepare("INSERT INTO customer_codes(code, customer_id) VALUES (?1, ?2)")?;
    let mut pending = ids.iter();
    for prefix in (10..100).chain(0..10) {
        if pending.len() == 0 {
            break;
        }
        for code in free_codes(conn, &format!("{prefix:02}"))? {
            let Some(id) = pending.next() else { break };
            insert.execute(params![code, id])?;
        }
    }
    // Keep overflow legacy customers editable even when all codes have been issued.
    for id in pending {
        insert.execute(params![Option::<String>::None, id])?;
    }
    Ok(())
}
