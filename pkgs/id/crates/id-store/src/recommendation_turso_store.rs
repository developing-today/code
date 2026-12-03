//! The durable [`RecordBackend`] for [`crate::recommendation_store`]:
//! the recommendation store's records held in a Turso database
//! (#18781, the #9140 closing residual).
//!
//! The adapter follows the `vfs_turso_store` pipeline-adapter
//! pattern: statements travel as pipeline protocol JSON through
//! [`crate::turso::Connection`], so no SQL library is linked into
//! the shipped graph. One table carries every record —
//! `recommendation_records(key, generation, bytes)` — and one
//! bookkeeping row in `recommendation_meta` holds the generation
//! counter, so generations increase across every key and across
//! restarts exactly as [`crate::recommendation_store::MemoryBackend`]'s
//! counter does.
//!
//! Conditional writes are compare-and-swap: a `put` or `delete`
//! runs inside one database transaction that re-reads the key's
//! current generation, compares it with the caller's expectation,
//! and only then writes, bumping the counter in the same
//! transaction. A mismatch is [`StoreError::Stale`] and nothing is
//! written; any transport or protocol failure is
//! [`StoreError::Unavailable`] and the transaction rolls back, so a
//! crash leaves either the old record or the new one, whole.
//!
//! Oracle: **model** — the backend's observable behaviour (generations,
//! staleness, scan order) matches `MemoryBackend`'s, and committed
//! records survive a close/reopen of the database. The tests in
//! `tests/recommendation_store_turso.rs` check each clause through
//! the backend and through `RecommendationStore` itself.

use std::cell::RefCell;

use crate::recommendation_store::{RecordBackend, StoreError, Versioned};
use crate::turso::{Connection, PipelineTransport, SqlValue, Statement};

/// The schema statements, executed on open. Idempotent.
const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS recommendation_records (
       key        TEXT    NOT NULL,
       generation INTEGER NOT NULL,
       bytes      BLOB    NOT NULL,
       PRIMARY KEY (key)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS recommendation_meta (
       name  TEXT    NOT NULL,
       value INTEGER NOT NULL,
       PRIMARY KEY (name)
     ) WITHOUT ROWID",
];

/// The `recommendation_meta` row holding the generation counter.
const COUNTER_ROW: &str = "next_generation";

fn unavailable() -> StoreError {
    StoreError::Unavailable
}

fn arg_text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

fn arg_int(value: i64) -> SqlValue {
    SqlValue::Integer(value)
}

/// Decodes one `(generation, bytes)` row.
fn decode_record(row: &[SqlValue]) -> Result<Versioned, StoreError> {
    let (generation, bytes) = match row {
        [SqlValue::Integer(generation), SqlValue::Blob(bytes)] => (*generation, bytes.clone()),
        _ => return Err(StoreError::Corrupt("recommendation record row shape")),
    };
    let generation = u64::try_from(generation)
        .map_err(|_| StoreError::Corrupt("recommendation record generation"))?;
    Ok(Versioned { generation, bytes })
}

/// The Turso-backed [`RecordBackend`]. Generic over the pipeline
/// transport, as the sibling adapters are: production uses
/// [`crate::turso::HttpTransport`]; tests substitute an in-process
/// SQLite endpoint speaking the same bytes.
///
/// The connection sits behind a [`RefCell`] because the backend's
/// reads take `&self` while the pipeline client is stateful (a
/// session baton); a backend is one store's, not a shared handle.
#[derive(Debug)]
pub struct TursoRecordBackend<T: PipelineTransport> {
    conn: RefCell<Connection<T>>,
}

impl<T: PipelineTransport> TursoRecordBackend<T> {
    /// Opens the backend on `transport`, creating the tables if the
    /// database does not hold them yet.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unavailable`] when the schema statements cannot
    /// be executed.
    pub fn open(transport: T) -> Result<Self, StoreError> {
        let mut conn = Connection::new(transport);
        let statements: Vec<Statement> = SCHEMA.iter().map(|sql| Statement::new(*sql)).collect();
        conn.execute_batch(&statements).map_err(|_| unavailable())?;
        Ok(Self {
            conn: RefCell::new(conn),
        })
    }

    /// The record at `key` on an already-borrowed connection.
    fn current_on(
        conn: &mut Connection<T>,
        key: &str,
    ) -> Result<Option<Versioned>, StoreError> {
        let result = conn
            .execute(&Statement::with_args(
                "SELECT generation, bytes FROM recommendation_records WHERE key = ?",
                vec![arg_text(key)],
            ))
            .map_err(|_| unavailable())?;
        match result.rows.first() {
            None => Ok(None),
            Some(row) => Ok(Some(decode_record(row)?)),
        }
    }

    /// The generation counter on an already-borrowed connection;
    /// zero before the first write.
    fn counter_on(conn: &mut Connection<T>) -> Result<i64, StoreError> {
        let result = conn
            .execute(&Statement::with_args(
                "SELECT value FROM recommendation_meta WHERE name = ?",
                vec![arg_text(COUNTER_ROW)],
            ))
            .map_err(|_| unavailable())?;
        match result.rows.first() {
            None => Ok(0),
            Some(row) => match row.as_slice() {
                [SqlValue::Integer(value)] => Ok(*value),
                _ => Err(StoreError::Corrupt("recommendation counter row shape")),
            },
        }
    }
}

impl<T: PipelineTransport> RecordBackend for TursoRecordBackend<T> {
    fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        let mut conn = self.conn.borrow_mut();
        Self::current_on(&mut conn, key)
    }

    fn put(
        &mut self,
        key: &str,
        expected: Option<u64>,
        bytes: Vec<u8>,
    ) -> Result<u64, StoreError> {
        let mut conn = self.conn.borrow_mut();
        conn.begin().map_err(|_| unavailable())?;
        let outcome = (|| {
            let current = Self::current_on(&mut conn, key)?;
            if current.map(|record| record.generation) != expected {
                return Err(StoreError::Stale);
            }
            let next = Self::counter_on(&mut conn)?
                .checked_add(1)
                .ok_or(StoreError::Corrupt("recommendation counter overflow"))?;
            conn.execute(&Statement::with_args(
                "INSERT INTO recommendation_records (key, generation, bytes) VALUES (?, ?, ?)
                 ON CONFLICT (key) DO UPDATE SET generation = excluded.generation,
                                                  bytes = excluded.bytes",
                vec![arg_text(key), arg_int(next), SqlValue::Blob(bytes)],
            ))
            .map_err(|_| unavailable())?;
            conn.execute(&Statement::with_args(
                "INSERT INTO recommendation_meta (name, value) VALUES (?, ?)
                 ON CONFLICT (name) DO UPDATE SET value = excluded.value",
                vec![arg_text(COUNTER_ROW), arg_int(next)],
            ))
            .map_err(|_| unavailable())?;
            u64::try_from(next).map_err(|_| StoreError::Corrupt("recommendation counter"))
        })();
        match outcome {
            Ok(generation) => {
                conn.commit().map_err(|_| unavailable())?;
                Ok(generation)
            }
            Err(error) => {
                let _ = conn.rollback();
                Err(error)
            }
        }
    }

    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError> {
        let mut conn = self.conn.borrow_mut();
        conn.begin().map_err(|_| unavailable())?;
        let outcome = (|| {
            let current = Self::current_on(&mut conn, key)?;
            if current.map(|record| record.generation) != Some(expected) {
                return Err(StoreError::Stale);
            }
            conn.execute(&Statement::with_args(
                "DELETE FROM recommendation_records WHERE key = ?",
                vec![arg_text(key)],
            ))
            .map_err(|_| unavailable())?;
            Ok(())
        })();
        match outcome {
            Ok(()) => conn.commit().map_err(|_| unavailable()),
            Err(error) => {
                let _ = conn.rollback();
                Err(error)
            }
        }
    }

    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError> {
        let mut conn = self.conn.borrow_mut();
        let width = i64::try_from(prefix.chars().count())
            .map_err(|_| StoreError::Corrupt("recommendation scan prefix"))?;
        let result = conn
            .execute(&Statement::with_args(
                "SELECT key, generation, bytes FROM recommendation_records
                 WHERE substr(key, 1, ?) = ? ORDER BY key",
                vec![arg_int(width), arg_text(prefix)],
            ))
            .map_err(|_| unavailable())?;
        let mut records = Vec::with_capacity(result.rows.len());
        for row in &result.rows {
            let (key, rest) = row
                .split_first()
                .ok_or(StoreError::Corrupt("recommendation scan row shape"))?;
            let SqlValue::Text(key) = key else {
                return Err(StoreError::Corrupt("recommendation scan key shape"));
            };
            records.push((key.clone(), decode_record(rest)?));
        }
        Ok(records)
    }
}
