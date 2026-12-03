//! SQLite schema helpers for Hirari offline dictionaries.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::DictError;

pub fn open_readonly(path: &Path) -> Result<Connection, DictError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA cache_size = -16000;")?;
    Ok(conn)
}

pub fn open_writable_with_schema(path: &Path) -> Result<Connection, DictError> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS entries (
            id INTEGER PRIMARY KEY,
            source TEXT NOT NULL,
            lang TEXT NOT NULL,
            expression TEXT NOT NULL,
            reading TEXT NOT NULL,
            alt_readings TEXT NOT NULL,
            pos TEXT NOT NULL,
            glosses TEXT NOT NULL,
            pitch TEXT,
            priority INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_entries_expr ON entries(expression);
        CREATE INDEX IF NOT EXISTS idx_entries_reading ON entries(reading);
        "#,
    )?;
    Ok(conn)
}
