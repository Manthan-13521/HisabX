//! Opt-in synthetic QA telemetry. Not compiled into the default release.
use crate::error::{AppError, AppResult};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{Connection, StatementStatus};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static SINK: OnceLock<Mutex<File>> = OnceLock::new();

pub fn initialize(data_dir: &Path) -> AppResult<()> {
    if std::env::var("HISAB_QA_TRACE").as_deref() != Ok("1") {
        return Ok(());
    }
    if !crate::state::is_fail_closed_isolation_enabled() {
        return Err(AppError::Forbidden(
            "QA tracing requires fail-closed synthetic isolation".into(),
        ));
    }
    let logs = data_dir.join("logs");
    crate::db::ensure_real_dir(&logs)?;
    if std::fs::symlink_metadata(&logs)?.file_type().is_symlink() {
        return Err(AppError::Forbidden(
            "QA trace log directory must not be linked".into(),
        ));
    }
    let log = logs.join(format!("qa-trace-{}.jsonl", std::process::id()));
    let file = OpenOptions::new().create_new(true).write(true).open(log)?;
    SINK.set(Mutex::new(file))
        .map_err(|_| AppError::Conflict("QA tracing already initialized".into()))?;
    event(serde_json::json!({"kind":"trace_start"}));
    Ok(())
}

pub fn event(mut value: serde_json::Value) {
    let Some(sink) = SINK.get() else {
        return;
    };
    value["utc"] = chrono::Utc::now().to_rfc3339().into();
    value["thread"] = format!("{:?}", std::thread::current().id()).into();
    let result = sink
        .lock()
        .map_err(|_| "QA trace mutex poisoned".to_string())
        .and_then(|mut file| {
            serde_json::to_writer(&mut *file, &value).map_err(|e| e.to_string())?;
            file.write_all(b"\n").map_err(|e| e.to_string())
        });
    if let Err(error) = result {
        eprintln!("HISAB_QA_TRACE_ERROR: {error}");
    }
}

pub fn attach(conn: &mut Connection) -> AppResult<()> {
    if SINK.get().is_none() {
        return Ok(());
    }
    conn.trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(|event_: TraceEvent<'_>| {
        if let TraceEvent::Profile(stmt, elapsed) = event_ {
            let sql = stmt.sql();
            // No bound values, credentials or returned data are recorded.
            event(serde_json::json!({"kind":"sql_profile", "operation":sql.split_whitespace().next().unwrap_or(""),
                "statement_sha256":hex::encode(Sha256::digest(sql.as_bytes())), "elapsed_ns":elapsed.as_nanos().min(u64::MAX as u128) as u64,
                "fullscan_steps":stmt.get_status(StatementStatus::FullscanStep), "vm_steps":stmt.get_status(StatementStatus::VmStep)}));
        }
    }))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sql_profiles_preserve_results_and_do_not_expose_bound_values() {
        let dir = tempfile::tempdir().unwrap();
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(dir.path().join("trace"))
            .unwrap();
        SINK.set(Mutex::new(file)).unwrap();
        let mut db = Connection::open_in_memory().unwrap();
        attach(&mut db).unwrap();
        db.execute_batch("CREATE TABLE fixture(value TEXT)")
            .unwrap();
        db.execute(
            "INSERT INTO fixture VALUES (?)",
            ["synthetic-secret-marker"],
        )
        .unwrap();
        let actual: String = db
            .query_row("SELECT value FROM fixture", [], |r| r.get(0))
            .unwrap();
        assert_eq!(actual, "synthetic-secret-marker");
        let text = std::fs::read_to_string(dir.path().join("trace")).unwrap();
        assert!(!text.contains("synthetic-secret-marker"));
        let rows: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(rows.iter().any(|r| r["operation"] == "INSERT"));
        assert!(rows.iter().any(|r| r["operation"] == "SELECT"));
    }
}
