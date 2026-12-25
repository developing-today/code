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
//! Conditional writes are compare-and-swap: a `put` checks the
//! current generation before writing. A `delete` checks the expected
//! generation in the SQL predicate. A standalone mutation opens
//! its own transaction; inside a [`RecordBackend::transaction`]
//! callback, mutations and the generation counter share the outer
//! transaction with the idempotency receipt. Callback errors roll
//! back the whole operation. A mismatch is [`StoreError::Stale`];
//! transport or protocol failures are [`StoreError::Unavailable`].
//! An ambiguous transaction boundary poisons the connection: reopen
//! and consult the durable receipt rather than reuse that session.
//!
//! Oracle: **model** — the backend's observable behaviour (generations,
//! staleness, scan order) matches `MemoryBackend`'s, and committed
//! records survive a close/reopen of the database. The tests in
//! `tests/recommendation_store_turso.rs` check each clause through
//! the backend and through `RecommendationStore` itself.

use std::cell::RefCell;

use crate::recommendation_store::{
    RecordBackend, SNAPSHOT_SPACE, StoreError, Versioned, WINDOW_ROWS, pages_prefix,
};
use crate::turso::{Connection, PipelineTransport, SqlValue, Statement};
use id_core::id_shape::DIGEST_BYTES;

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
    state: TransactionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransactionState {
    Idle,
    Active,
    // A failed boundary may have committed or left the session in a transaction.
    // Reopen instead of allowing reads or writes on an ambiguous session.
    Poisoned,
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
            state: TransactionState::Idle,
        })
    }

    /// Ends a failed callback, retaining no usable ambiguous session.
    fn rollback_transaction(&mut self) -> Result<(), StoreError> {
        if self.conn.borrow_mut().rollback().is_err() {
            self.state = TransactionState::Poisoned;
            return Err(unavailable());
        }
        self.state = TransactionState::Idle;
        Ok(())
    }

    /// The record at `key` on an already-borrowed connection.
    fn current_on(conn: &mut Connection<T>, key: &str) -> Result<Option<Versioned>, StoreError> {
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
        if self.state == TransactionState::Poisoned {
            return Err(unavailable());
        }
        let mut conn = self.conn.borrow_mut();
        Self::current_on(&mut conn, key)
    }

    fn transaction<R>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        // Explicit nested transactions are not supported. Individual mutations
        // below participate in the active callback without another BEGIN.
        if self.state != TransactionState::Idle {
            return Err(unavailable());
        }
        if self.conn.borrow_mut().begin().is_err() {
            self.state = TransactionState::Poisoned;
            return Err(unavailable());
        }
        self.state = TransactionState::Active;
        // UnwindSafe justification (#25959): on panic the transaction
        // is rolled back and the payload resumed, so partially
        // mutated store state is never observed after the unwind.
        let outcome =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(self))) {
                Ok(outcome) => outcome,
                Err(payload) => {
                    let _ = self.rollback_transaction();
                    std::panic::resume_unwind(payload);
                }
            };
        match outcome {
            Ok(value) => {
                if self.conn.borrow_mut().commit().is_err() {
                    // COMMIT may have reached the server even if its response
                    // was lost. Never reuse that connection, even if cleanup
                    // succeeds; the caller must reopen and consult its receipt.
                    let _ = self.conn.borrow_mut().rollback();
                    self.state = TransactionState::Poisoned;
                    return Err(unavailable());
                }
                self.state = TransactionState::Idle;
                Ok(value)
            }
            Err(error) => {
                self.rollback_transaction()?;
                Err(error)
            }
        }
    }

    fn put(&mut self, key: &str, expected: Option<u64>, bytes: Vec<u8>) -> Result<u64, StoreError> {
        if self.state != TransactionState::Active {
            return self.transaction(|backend| backend.put(key, expected, bytes));
        }
        let mut conn = self.conn.borrow_mut();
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
    }

    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError> {
        if self.state != TransactionState::Active {
            return self.transaction(|backend| backend.delete(key, expected));
        }
        let generation = i64::try_from(expected).map_err(|_| StoreError::Stale)?;
        let result = self
            .conn
            .borrow_mut()
            .execute(&Statement::with_args(
                "DELETE FROM recommendation_records WHERE key = ? AND generation = ?",
                vec![arg_text(key), arg_int(generation)],
            ))
            .map_err(|_| unavailable())?;
        match result.affected_rows {
            1 => Ok(()),
            0 => Err(StoreError::Stale),
            _ => Err(StoreError::Corrupt("non-unique recommendation key")),
        }
    }

    fn remove_pages(
        &mut self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<usize, StoreError> {
        if self.state != TransactionState::Active {
            return self.transaction(|backend| backend.remove_pages(tenant, digest));
        }
        // The prefix ends in '/', and its fixed-width digest isolates siblings.
        // This runs inside the same transaction as the parent and hold checks.
        let prefix = pages_prefix(tenant, digest);
        let upper =
            crate::vfs_rows::prefix_successor(&prefix).ok_or(StoreError::Corrupt("page prefix"))?;
        let result = self
            .conn
            .borrow_mut()
            .execute(&Statement::with_args(
                "DELETE FROM recommendation_records WHERE key >= ? AND key < ?",
                vec![SqlValue::Text(prefix), SqlValue::Text(upper)],
            ))
            .map_err(|_| unavailable())?;
        usize::try_from(result.affected_rows).map_err(|_| StoreError::Corrupt("page count"))
    }

    fn retention_window(
        &self,
        prefix: &str,
        after: Option<&str>,
    ) -> Result<Vec<(String, Versioned)>, StoreError> {
        if self.state == TransactionState::Poisoned {
            return Err(unavailable());
        }
        let upper = crate::vfs_rows::prefix_successor(prefix)
            .ok_or(StoreError::Corrupt("retention prefix"))?;
        if after.is_some_and(|key| !key.starts_with(prefix)) {
            return Err(StoreError::Corrupt("retention cursor"));
        }
        let op = if after.is_some() { ">" } else { ">=" };
        // All paths in the snapshot namespace use hex tenants. Preserve malformed
        // keys without a separator for the store's corruption check.
        let parents = if prefix == SNAPSHOT_SPACE {
            "AND (key GLOB 'rec/v1/*/s/*' OR instr(substr(key,8),'/')=0)"
        } else {
            ""
        };
        // Bound metadata first. Only join payloads for the selected keys. Leave
        // headroom below the 16 MiB pipeline limit for base64 and JSON escaping.
        // Try a large first row alone, so a transport refusal cannot look like EOF.
        let sql=format!("WITH candidates AS (
            SELECT key, 6*length(CAST(key AS BLOB))+2*length(bytes)+256 AS cost
            FROM recommendation_records WHERE key {op} ? AND key < ? {parents}
            ORDER BY key LIMIT {WINDOW_ROWS}
        ), budget AS (
            SELECT key, sum(cost) OVER (ORDER BY key) AS total, row_number() OVER (ORDER BY key) AS seq
            FROM candidates
        )
        SELECT r.key,r.generation,r.bytes FROM budget b JOIN recommendation_records r ON r.key=b.key
        WHERE b.total <= 8388608 OR b.seq=1 ORDER BY b.key");
        let result = self
            .conn
            .borrow_mut()
            .execute(&Statement::with_args(
                &sql,
                vec![arg_text(after.unwrap_or(prefix)), SqlValue::Text(upper)],
            ))
            .map_err(|_| unavailable())?;
        result
            .rows
            .iter()
            .map(|row| {
                let [SqlValue::Text(key), rest @ ..] = row.as_slice() else {
                    return Err(StoreError::Corrupt("retention key"));
                };
                Ok((key.clone(), decode_record(rest)?))
            })
            .collect()
    }

    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError> {
        if self.state == TransactionState::Poisoned {
            return Err(unavailable());
        }
        let mut conn = self.conn.borrow_mut();
        // TEXT keys use SQLite's BINARY ordering. A half-open interval
        // seeks the existing primary key and keeps all punctuation literal.
        // Empty and all-maximum-scalar prefixes have no upper bound.
        let scan = match crate::vfs_rows::prefix_successor(prefix) {
            Some(upper) => Statement::with_args(
                "SELECT key, generation, bytes FROM recommendation_records
                 WHERE key >= ? AND key < ? ORDER BY key",
                vec![arg_text(prefix), SqlValue::Text(upper)],
            ),
            None => Statement::with_args(
                "SELECT key, generation, bytes FROM recommendation_records
                 WHERE key >= ? ORDER BY key",
                vec![arg_text(prefix)],
            ),
        };
        let result = conn.execute(&scan).map_err(|_| unavailable())?;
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
