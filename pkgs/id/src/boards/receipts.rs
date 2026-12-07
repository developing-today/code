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

use redb::{
    Database, ReadableDatabase as _, ReadableTable as _, ReadableTableMetadata as _,
    TableDefinition,
};

use super::*;

/// The store table holding accepted board records and their first
/// receipts, by artifact hash.
pub const BOARD_RECEIPTS_TABLE: &str = "board_receipts";

/// Artifact hash to `(first_receipt_ms, canonical record JSON)`.
const RECEIPTS: TableDefinition<'static, &str, (u64, &str)> =
    TableDefinition::new(BOARD_RECEIPTS_TABLE);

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
/// and their first local receipts, backed by a single redb file (the
/// store engine the rest of ID uses; the shipped build carries no
/// SQLite, see `vendor/README.md`).
pub struct BoardReceiptStore {
    db: Database,
}

impl BoardReceiptStore {
    /// Open (creating if needed) the receipt store at `path` and
    /// ensure its table exists.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot be opened or the
    /// table cannot be created.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let db = Database::create(path).context("open board receipt store")?;
        Self::with_database(db)
    }

    /// Open an in-memory receipt store (tests and ephemeral callers).
    ///
    /// # Errors
    ///
    /// Returns an error if the table cannot be created.
    pub fn open_in_memory() -> Result<Self> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .context("open in-memory board receipt store")?;
        Self::with_database(db)
    }

    fn with_database(db: Database) -> Result<Self> {
        let tx = db.begin_write().context("begin board receipt schema")?;
        tx.open_table(RECEIPTS)
            .context("create board receipt table")?;
        tx.commit().context("commit board receipt schema")?;
        Ok(Self { db })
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
        let tx = self.db.begin_write().context("begin board ingest")?;
        let existing = {
            let mut table = tx.open_table(RECEIPTS).context("open board receipts")?;
            let existing = table
                .get(hash.as_str())
                .context("read board receipt")?
                .map(|row| row.value().0);
            if existing.is_none() {
                table
                    .insert(hash.as_str(), (now_ms, record_json.as_str()))
                    .context("store board record and receipt")?;
            }
            existing
        };
        tx.commit().context("commit board ingest")?;
        Ok(match existing {
            None => BoardIngestOutcome::Stored {
                first_receipt_ms: now_ms,
            },
            Some(first_receipt_ms) => BoardIngestOutcome::Replayed { first_receipt_ms },
        })
    }

    /// The first durable receipt of `hash`, when the store holds the
    /// record.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails.
    pub fn first_receipt(&self, hash: &ArtifactHash) -> Result<Option<u64>> {
        let tx = self.db.begin_read().context("begin board receipt read")?;
        let table = tx.open_table(RECEIPTS).context("open board receipts")?;
        Ok(table
            .get(hash.as_str())
            .context("read board receipt")?
            .map(|row| row.value().0))
    }

    /// One stored record and its first receipt, by hash.
    ///
    /// # Errors
    ///
    /// Returns an error if the read fails or the stored record no
    /// longer verifies.
    pub fn get(&self, hash: &ArtifactHash) -> Result<Option<(SignedBoardObject, u64)>> {
        let tx = self.db.begin_read().context("begin board record read")?;
        let table = tx.open_table(RECEIPTS).context("open board receipts")?;
        let Some(row) = table.get(hash.as_str()).context("read board record")? else {
            return Ok(None);
        };
        let (receipt, record_json) = row.value();
        Ok(Some((decode_record(record_json)?, receipt)))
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
        let tx = self.db.begin_read().context("begin board record count")?;
        let table = tx.open_table(RECEIPTS).context("open board receipts")?;
        let count = table.len().context("count board records")?;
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
    /// Returns an error if the read fails or a stored hash is
    /// malformed.
    pub fn hashes_in_receipt_order(&self) -> Result<Vec<(ArtifactHash, u64)>> {
        self.rows_in_receipt_order()?
            .into_iter()
            .map(|(receipt, hash, _)| Ok((ArtifactHash::new(hash)?, receipt)))
            .collect()
    }

    /// Every stored record with its first receipt, in
    /// [`BoardReceiptStore::hashes_in_receipt_order`] order — the
    /// sequence a caller feeds to [`BoardGraph`] or the #19603
    /// projection. One read transaction serves the whole sequence.
    ///
    /// # Errors
    ///
    /// Returns an error if a read fails or a stored record no longer
    /// verifies.
    pub fn records_in_receipt_order(&self) -> Result<Vec<(SignedBoardObject, u64)>> {
        self.rows_in_receipt_order()?
            .into_iter()
            .map(|(receipt, _, record_json)| Ok((decode_record(&record_json)?, receipt)))
            .collect()
    }

    /// Every row as `(first_receipt_ms, hash, record JSON)`, sorted by
    /// receipt and then canonical ID.
    fn rows_in_receipt_order(&self) -> Result<Vec<(u64, String, String)>> {
        let tx = self.db.begin_read().context("begin board receipt order")?;
        let table = tx.open_table(RECEIPTS).context("open board receipts")?;
        let mut rows = Vec::new();
        for entry in table.iter().context("read board receipt order")? {
            let (hash, row) = entry.context("read board receipt order row")?;
            let (receipt, record_json) = row.value();
            rows.push((receipt, hash.value().to_owned(), record_json.to_owned()));
        }
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        Ok(rows)
    }
}

fn decode_record(record_json: &str) -> Result<SignedBoardObject> {
    let artifact: SignedArtifact =
        serde_json::from_str(record_json).context("stored board record is malformed")?;
    SignedBoardObject::from_artifact(artifact)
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
            "id-board-receipts-{tag}-{}-{unique}.redb",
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
}
