//! Durable receipt adapter for signed board records (#19709,
//! prerequisite slice of #19603).
//!
//! [`BoardGraph`] is an in-memory verified set: it checks signatures,
//! canonical references and board scope, but nothing about it survives
//! a restart, and it records no first-receipt time. The #19603
//! navigation projection orders board nodes by first durable receipt
//! (canonical ID tie-break), so the board path needs the same
//! receipt-plus-record store the event store already has for events
//! (`id-events`' `first_receipts`): one durable local store where each
//! accepted record and its first local receipt timestamp commit in a
//! single transaction — never a best-effort sidecar with a crash gap
//! between the record and its receipt.
//!
//! Acceptance is the existing board validation: a record is stored
//! only if [`SignedBoardObject::from_artifact`] verifies its
//! signature, kind and canonical typed shape. Graph-link validation
//! stays with [`BoardGraph`], which a caller rebuilds from
//! [`BoardReceiptStore::records_in_receipt_order`]. A rejected record
//! gains no receipt and no row. Replays and reimports preserve the
//! first receipt: the stored row is written only when none exists.
//! The receipt is local metadata, not a signed global ordering claim;
//! for a replica with no receipt history the first durable import
//! time is recorded, never an earlier signer-clock time.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::*;

/// The store table holding accepted board records and their first
/// receipts, by artifact hash.
pub const BOARD_RECEIPTS_TABLE: &str = "board_receipts";

/// The outcome of one [`BoardReceiptStore::ingest`] call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardIngestOutcome {
    /// The record was not present and is now stored with the given
    /// first receipt.
    Stored {
        /// The first durable receipt time recorded for the record.
        first_receipt_ms: u64,
    },
    /// The record was already stored; nothing changed and its first
    /// receipt did not move.
    Replayed {
        /// The first durable receipt time recorded earlier.
        first_receipt_ms: u64,
    },
}

impl BoardIngestOutcome {
    /// The record's first durable receipt time, whichever arm.
    #[must_use]
    pub fn first_receipt_ms(&self) -> u64 {
        match self {
            Self::Stored { first_receipt_ms } | Self::Replayed { first_receipt_ms } => {
                *first_receipt_ms
            }
        }
    }

    /// True when this ingest wrote a new record.
    #[must_use]
    pub fn is_new(&self) -> bool {
        matches!(self, Self::Stored { .. })
    }
}

/// One durable local store of accepted [`SignedBoardObject`] records
/// and their first local receipts, backed by a single SQLite file.
pub struct BoardReceiptStore {
    conn: Connection,
}

impl BoardReceiptStore {
    /// Open (creating if needed) the receipt store at `path` and
    /// ensure its schema exists.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot be opened or the
    /// schema cannot be created.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path).context("open board receipt store")?;
        Self::with_connection(conn)
    }

    /// Open an in-memory receipt store (tests and ephemeral callers).
    ///
    /// # Errors
    ///
    /// Returns an error if the schema cannot be created.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().context("open in-memory board receipt store")?;
        Self::with_connection(conn)
    }

    fn with_connection(conn: Connection) -> Result<Self> {
        conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {BOARD_RECEIPTS_TABLE} (\
                hash TEXT PRIMARY KEY, \
                record_json TEXT NOT NULL, \
                first_receipt_ms INTEGER NOT NULL\
            );"
        ))
        .context("create board receipt store schema")?;
        Ok(Self { conn })
    }

    /// Verify and durably store one signed board record with its
    /// first local receipt.
    ///
    /// The record is verified through the existing board validation
    /// ([`SignedBoardObject::from_artifact`]) before any write: a
    /// rejected record returns an error and gains no receipt and no
    /// row. An accepted record's row — the canonical artifact JSON
    /// and `now_ms` — is written in a single transaction, and only
    /// when no row for its hash exists, so a replay or reimport
    /// reports [`BoardIngestOutcome::Replayed`] with the original
    /// receipt instead of moving it.
    ///
    /// # Errors
    ///
    /// Returns an error if the record fails verification or the
    /// write fails.
    pub fn ingest(
        &mut self,
        object: &SignedBoardObject,
        now_ms: u64,
    ) -> Result<BoardIngestOutcome> {
        let checked = SignedBoardObject::from_artifact(object.artifact.clone())?;
        ensure!(
            checked.object == object.object,
            "typed board object differs from signed body"
        );
        let hash = checked.hash()?;
        let record_json =
            serde_json::to_string(&checked.artifact).context("encode board record for store")?;
        let receipt = i64::try_from(now_ms).context("receipt time does not fit the store")?;
        let tx = self.conn.transaction().context("begin board ingest")?;
        let inserted = tx
            .execute(
                &format!(
                    "INSERT OR IGNORE INTO {BOARD_RECEIPTS_TABLE} \
                     (hash, record_json, first_receipt_ms) VALUES (?1, ?2, ?3)"
                ),
                params![hash.as_str(), record_json, receipt],
            )
            .context("store board record and receipt")?;
        let first_receipt_ms = if inserted == 1 {
            now_ms
        } else {
            read_receipt(&tx, &hash)?.context("stored board record has no receipt row")?
        };
        tx.commit().context("commit board ingest")?;
        Ok(if inserted == 1 {
            BoardIngestOutcome::Stored { first_receipt_ms }
        } else {
            BoardIngestOutcome::Replayed { first_receipt_ms }
        })
    }

    /// The first durable receipt of `hash`, when the store holds the
    /// record.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails or a stored receipt is
    /// corrupt.
    pub fn first_receipt(&self, hash: &ArtifactHash) -> Result<Option<u64>> {
        read_receipt(&self.conn, hash)
    }

    /// One stored record and its first receipt, by hash.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails or the stored record no
    /// longer verifies.
    pub fn get(&self, hash: &ArtifactHash) -> Result<Option<(SignedBoardObject, u64)>> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                &format!(
                    "SELECT record_json, first_receipt_ms FROM {BOARD_RECEIPTS_TABLE} \
                     WHERE hash = ?1"
                ),
                params![hash.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .context("read board record")?;
        match row {
            None => Ok(None),
            Some((record_json, receipt)) => {
                let object = decode_record(hash, &record_json)?;
                Ok(Some((object, decode_receipt(hash, receipt)?)))
            }
        }
    }

    /// True when the store holds a record for `hash`.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails.
    pub fn contains(&self, hash: &ArtifactHash) -> Result<bool> {
        Ok(self.first_receipt(hash)?.is_some())
    }

    /// How many records the store holds.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails.
    pub fn len(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {BOARD_RECEIPTS_TABLE}"),
                [],
                |row| row.get(0),
            )
            .context("count board records")?;
        usize::try_from(count).context("board record count does not fit")
    }

    /// True when the store holds no records.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails.
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }

    /// Every stored hash with its first receipt, ordered for the
    /// navigation projection: first durable receipt ascending, with
    /// the canonical ID as the tie-break for equal receipts — never
    /// insertion order.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails or a stored receipt is
    /// corrupt.
    pub fn hashes_in_receipt_order(&self) -> Result<Vec<(ArtifactHash, u64)>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT hash, first_receipt_ms FROM {BOARD_RECEIPTS_TABLE} \
                 ORDER BY first_receipt_ms ASC, hash ASC"
            ))
            .context("prepare board receipt order")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .context("read board receipt order")?;
        let mut ordered = Vec::new();
        for row in rows {
            let (hash, receipt) = row.context("read board receipt order row")?;
            let hash = ArtifactHash::new(hash)?;
            ordered.push((hash.clone(), decode_receipt(&hash, receipt)?));
        }
        Ok(ordered)
    }

    /// Every stored record with its first receipt, in
    /// [`BoardReceiptStore::hashes_in_receipt_order`] order — the
    /// sequence a caller feeds to [`BoardGraph`] or the #19603
    /// projection.
    ///
    /// # Errors
    ///
    /// Returns an error if a read fails or a stored record no longer
    /// verifies.
    pub fn records_in_receipt_order(&self) -> Result<Vec<(SignedBoardObject, u64)>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT hash, record_json, first_receipt_ms FROM {BOARD_RECEIPTS_TABLE} \
                 ORDER BY first_receipt_ms ASC, hash ASC"
            ))
            .context("prepare board records in receipt order")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .context("read board records in receipt order")?;
        let mut ordered = Vec::new();
        for row in rows {
            let (hash, record_json, receipt) = row.context("read board record order row")?;
            let hash = ArtifactHash::new(hash)?;
            let object = decode_record(&hash, &record_json)?;
            let first_receipt_ms = decode_receipt(&hash, receipt)?;
            ordered.push((object, first_receipt_ms));
        }
        Ok(ordered)
    }
}

/// Reads one receipt row through anything that can run a query (the
/// store connection or an open ingest transaction).
fn read_receipt(source: &Connection, hash: &ArtifactHash) -> Result<Option<u64>> {
    let row: Option<i64> = source
        .query_row(
            &format!("SELECT first_receipt_ms FROM {BOARD_RECEIPTS_TABLE} WHERE hash = ?1"),
            params![hash.as_str()],
            |row| row.get(0),
        )
        .optional()
        .context("read board receipt")?;
    row.map(|receipt| decode_receipt(hash, receipt)).transpose()
}

fn decode_receipt(hash: &ArtifactHash, stored: i64) -> Result<u64> {
    u64::try_from(stored)
        .with_context(|| format!("the first receipt of {} is negative", hash.as_str()))
}

fn decode_record(expected_hash: &ArtifactHash, record_json: &str) -> Result<SignedBoardObject> {
    let artifact: SignedArtifact =
        serde_json::from_str(record_json).context("stored board record is malformed")?;
    let object = SignedBoardObject::from_artifact(artifact)?;
    let actual_hash = object.hash()?;
    ensure!(
        actual_hash == *expected_hash,
        "stored board record hash {} does not match row key {}",
        actual_hash.as_str(),
        expected_hash.as_str()
    );
    Ok(object)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn board(board_id: &str) -> SignedBoardObject {
        SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Board(Board {
                board_id: board_id.to_owned(),
                forked_from: None,
                theme_ref: None,
                foreign_theme_mode: None,
            }),
        )
        .unwrap()
    }

    fn forum(board: &ArtifactHash, name: &str) -> SignedBoardObject {
        SignedBoardObject::sign(
            &key(7),
            1,
            "",
            BoardObject::Forum(Forum {
                board: board.clone(),
                name: name.to_owned(),
            }),
        )
        .unwrap()
    }

    fn temp_store_path(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-board-receipts-{tag}-{}-{unique}.sqlite",
            std::process::id()
        ))
    }

    #[test]
    fn ingest_reopen_records_and_receipts_survive_together() {
        let path = temp_store_path("reopen");
        let board = board("retro-games");
        let board_hash = board.hash().unwrap();
        let forum = forum(&board_hash, "general");
        let forum_hash = forum.hash().unwrap();
        {
            let mut store = BoardReceiptStore::open(&path).unwrap();
            // Ingest in reverse canonical-ID order under one equal
            // receipt: the stored order must still be the canonical
            // (receipt, ID) order, not insertion order.
            let mut pair = [(board_hash.clone(), &board), (forum_hash.clone(), &forum)];
            pair.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, object) in &pair {
                let outcome = store.ingest(object, 1_000).unwrap();
                assert_eq!(
                    outcome,
                    BoardIngestOutcome::Stored {
                        first_receipt_ms: 1_000
                    }
                );
            }
        }
        let store = BoardReceiptStore::open(&path).unwrap();
        assert_eq!(store.len().unwrap(), 2);
        let (stored_board, board_receipt) = store.get(&board_hash).unwrap().unwrap();
        assert_eq!(stored_board, board);
        assert_eq!(board_receipt, 1_000);
        let (stored_forum, forum_receipt) = store.get(&forum_hash).unwrap().unwrap();
        assert_eq!(stored_forum, forum);
        assert_eq!(forum_receipt, 1_000);
        let mut expected = vec![(board_hash, 1_000), (forum_hash, 1_000)];
        expected.sort();
        assert_eq!(store.hashes_in_receipt_order().unwrap(), expected);
        let records = store.records_in_receipt_order().unwrap();
        assert_eq!(
            records
                .iter()
                .map(|(object, _)| object.hash().unwrap())
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|(hash, _)| hash.clone())
                .collect::<Vec<_>>()
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn replay_preserves_the_first_receipt() {
        let path = temp_store_path("replay");
        let board = board("retro-games");
        let board_hash = board.hash().unwrap();
        {
            let mut store = BoardReceiptStore::open(&path).unwrap();
            assert!(store.ingest(&board, 1_000).unwrap().is_new());
            let replay = store.ingest(&board, 2_000).unwrap();
            assert_eq!(
                replay,
                BoardIngestOutcome::Replayed {
                    first_receipt_ms: 1_000
                }
            );
            assert_eq!(store.len().unwrap(), 1);
        }
        let store = BoardReceiptStore::open(&path).unwrap();
        assert_eq!(store.first_receipt(&board_hash).unwrap(), Some(1_000));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn rejected_record_gains_no_receipt() {
        let path = temp_store_path("rejected");
        let board = board("retro-games");
        let board_hash = board.hash().unwrap();
        let mut tampered = board.clone();
        tampered.artifact.body = serde_json::json!({
            "type": "board",
            "data": { "board_id": "forged-games" }
        });
        {
            let mut store = BoardReceiptStore::open(&path).unwrap();
            assert!(store.ingest(&tampered, 1_000).is_err());
            assert_eq!(store.len().unwrap(), 0);
            // The genuine record still ingests afterwards, with its
            // own receipt.
            assert!(store.ingest(&board, 1_500).unwrap().is_new());
        }
        let store = BoardReceiptStore::open(&path).unwrap();
        assert_eq!(store.first_receipt(&board_hash).unwrap(), Some(1_500));
        assert_eq!(store.len().unwrap(), 1);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn receipt_order_uses_receipt_time_before_canonical_id() {
        let mut store = BoardReceiptStore::open_in_memory().unwrap();
        let first = board("alpha-games");
        let second = board("beta-games");
        store.ingest(&second, 2_000).unwrap();
        store.ingest(&first, 1_000).unwrap();
        let ordered = store.hashes_in_receipt_order().unwrap();
        assert_eq!(
            ordered,
            vec![
                (first.hash().unwrap(), 1_000),
                (second.hash().unwrap(), 2_000)
            ]
        );
    }

    #[test]
    fn tampered_row_substituting_another_valid_record_is_rejected() {
        let mut store = BoardReceiptStore::open_in_memory().unwrap();
        let board_a = board("alpha");
        let board_b = board("beta");
        let hash_a = board_a.hash().unwrap();
        store.ingest(&board_a, 1_000).unwrap();
        store.ingest(&board_b, 2_000).unwrap();

        // Replace row `hash_a`'s payload with `board_b`'s validly signed JSON.
        let swapped_json = serde_json::to_string(&board_b.artifact).unwrap();
        store
            .conn
            .execute(
                &format!("UPDATE {BOARD_RECEIPTS_TABLE} SET record_json = ?1 WHERE hash = ?2"),
                params![swapped_json, hash_a.as_str()],
            )
            .unwrap();

        let get_err = store
            .get(&hash_a)
            .expect_err("get must reject a row whose signed body hash differs from its primary key");
        assert!(
            get_err.to_string().contains("does not match row key"),
            "unexpected get error: {get_err}"
        );

        let replay_err = store
            .records_in_receipt_order()
            .expect_err("ordered replay must reject a row with a mismatched primary key");
        assert!(
            replay_err.to_string().contains("does not match row key"),
            "unexpected replay error: {replay_err}"
        );
    }
}
