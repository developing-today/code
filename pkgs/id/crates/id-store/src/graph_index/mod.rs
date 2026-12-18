//! Rebuildable ordered triple indexes, secondary covering indexes,
//! incremental retractions, and bounded continuation scans
//! (slice A-GRAPH-9125-02, issue #10234; Track C §1.4 / IDEA-0568, issue #18437).
//!
//! A redb materialization of graph assertions and derived secondary projections:
//!
//! - Primary triple orders (`graph_spo`, `graph_pos`, `graph_osp`), keyed by
//!   `id_core::tuple` encodings of `(graph, a, b, c, record, index)`. Every
//!   pattern with a fixed graph has a leading-component prefix in one of the
//!   three tables.
//! - Covering type/time feed index (`graph_type_time`), keyed by
//!   `(graph, type_tag, created_or_seq_be64, subject_id, record, index)` with
//!   projected summary bytes as value.
//! - Writer-set index (`graph_author_seq`), keyed by
//!   `(graph, author_pk, seq_be64, record, index)`.
//! - Willow 3D coordinate index (`graph_willow_3d`), keyed by
//!   `(namespace_id, subspace_id, path, timestamp_be64, record)` with a fixed
//!   72-byte `(payload_digest, payload_len_be64, auth_ref)` value.
//! - Incremental retraction log (`graph_retractions`), keyed by
//!   `(graph, target_record, target_index_or_null, retraction_record)`.
//!
//! The index is strictly derived data. It holds no signature and is never the
//! authority for a triple: signed record bytes are, and [`GraphIndex::rebuild`]
//! / [`GraphIndex::rebuild_all`] recreate all tables from them. A meta table
//! (`graph_index_meta`) records the schema version (`INDEX_SCHEMA = 2`) plus
//! the row count and order-independent XOR-BLAKE3 set digest for every table
//! family. [`GraphIndex::verify`] and [`GraphIndex::verify_all`] recompute
//! counts and digests across all seven data tables so missing, extra, altered,
//! value-tampered, or undecodable rows are always reported as corruption, never
//! served as truth; any missing table or meta row makes the index unavailable.
//!
//! Exported publicly by `id_store::graph_index` and depends only on `redb`,
//! `id_core::tuple`, and `blake3`.

mod codec;
mod secondary;
mod types;

use std::ops::Bound;
use std::path::Path;

use id_core::tuple::TupleEncoder;
use redb::{
    Database, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, TableDefinition, TableError, WriteTransaction,
};

pub use codec::{
    author_seq_key, decode_author_seq, decode_retraction, decode_row, decode_type_time,
    decode_willow_3d, plan, retraction_key, row_key, type_time_key, willow_3d_key, willow_3d_value,
};
pub use types::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, FullIndexState, INDEX_SCHEMA,
    IndexBatch, IndexError, IndexState, IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Order, Pattern, ROW_CEILING, RetractionEntry, RetractionFilter,
    RetractionQuery, ScanCost, ScanDirection, ScanOptions, ScanPage, SecondaryScanPage,
    TypeTimeEntry, TypeTimeQuery, WILLOW_VALUE_BYTES, Willow3dQuery, WillowEntry,
};

use codec::{
    RAW_ORDER_TAG_OFFSET, bound_as_ref, bounds_are_empty, encode_continuation, fingerprint,
    prefix_upper_bound, resume_primary, row_digest, xor_into,
};
use types::{check_limit, corrupt, storage};

const SPO: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_spo");
const POS: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_pos");
const OSP: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_osp");
const TYPE_TIME: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_type_time");
const AUTHOR_SEQ: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_author_seq");
const WILLOW_3D: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_willow_3d");
const RETRACTIONS: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_retractions");
const META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("graph_index_meta");

const META_SCHEMA: &str = "schema";
const META_COUNT: &str = "count";
const META_DIGEST: &str = "digest";
const META_TYPE_TIME_COUNT: &str = "type_time_count";
const META_TYPE_TIME_DIGEST: &str = "type_time_digest";
const META_AUTHOR_SEQ_COUNT: &str = "author_seq_count";
const META_AUTHOR_SEQ_DIGEST: &str = "author_seq_digest";
const META_WILLOW_3D_COUNT: &str = "willow_3d_count";
const META_WILLOW_3D_DIGEST: &str = "willow_3d_digest";
const META_RETRACTIONS_COUNT: &str = "retractions_count";
const META_RETRACTIONS_DIGEST: &str = "retractions_digest";

/// A redb-backed SPO/POS/OSP, secondary covering, and retraction graph index.
#[derive(Debug)]
pub struct GraphIndex {
    db: Database,
}

impl GraphIndex {
    /// Opens or creates the index file. A new file has no tables until
    /// [`GraphIndex::rebuild`] or [`GraphIndex::rebuild_all`] runs, so it
    /// reports unavailable.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        Ok(Self {
            db: Database::create(path).map_err(storage)?,
        })
    }

    /// Reads the primary triple-index count and XOR digest from metadata.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`] or
    /// [`IndexError::Storage`].
    pub fn state(&self) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn).map(|full| full.triples)
    }

    /// Replaces the whole index with `assertions` (leaving secondary and
    /// retraction tables initialized and empty), in one transaction.
    /// Duplicate assertions are indexed once.
    pub fn rebuild(
        &self,
        assertions: impl IntoIterator<Item = IndexedTriple>,
    ) -> Result<IndexState, IndexError> {
        let batch = IndexBatch {
            triples: assertions.into_iter().collect(),
            ..IndexBatch::default()
        };
        self.rebuild_all(batch).map(|full| full.triples)
    }

    /// Adds primary triple assertions to an available index, in one transaction.
    /// Assertions already present are skipped.
    pub fn append(
        &self,
        assertions: impl IntoIterator<Item = IndexedTriple>,
    ) -> Result<IndexState, IndexError> {
        // Check the index is built (and of a known schema) without
        // creating tables, then take the count and digest from inside
        // the write transaction so concurrent appends serialize (#12011).
        self.precheck_available()?;
        let txn = self.db.begin_write().map_err(storage)?;
        let mut state = {
            let meta = txn.open_table(META).map_err(storage)?;
            Self::full_state_from(&meta)?
        };
        Self::write_primary_rows(&txn, assertions, &mut state.triples)?;
        Self::write_primary_meta(&txn, &state.triples)?;
        txn.commit().map_err(storage)?;
        Ok(state.triples)
    }

    /// Reads one live-filtered page of `pattern`, after `after` if given, of at
    /// most `limit` rows, from a single read snapshot.
    pub fn scan(
        &self,
        pattern: &Pattern,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<ScanPage, IndexError> {
        self.scan_with_options(pattern, after, limit, ScanOptions::default())
    }

    /// Reads one page of `pattern` with explicit [`ScanOptions`] (live-filtered
    /// or raw including retracted assertions), from a single read snapshot.
    pub fn scan_with_options(
        &self,
        pattern: &Pattern,
        after: Option<&Continuation>,
        limit: usize,
        options: ScanOptions,
    ) -> Result<ScanPage, IndexError> {
        check_limit(limit)?;
        let (order, prefix) = plan(pattern);
        let last = after
            .map(|c| resume_primary(c, order, pattern, &prefix, options))
            .transpose()?;
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_unit(&txn, order.table(), order.name())?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        let check_retractions =
            !options.include_retracted && !retractions.is_empty().map_err(storage)?;

        let lower = last
            .as_deref()
            .map_or(Bound::Included(prefix.as_slice()), Bound::Excluded);
        let upper_owned = prefix_upper_bound(&prefix);
        let upper = bound_as_ref(&upper_owned);

        let mut rows = Vec::new();
        let mut cost = ScanCost::default();
        let mut last_key = None;
        let mut more = false;
        if !bounds_are_empty(lower, upper) {
            for entry in table.range((lower, upper)).map_err(storage)? {
                let (key_guard, _) = entry.map_err(storage)?;
                let key = key_guard.value();
                if !key.starts_with(&prefix) {
                    break;
                }
                cost.scanned_rows += 1;
                cost.scanned_bytes += key.len() as u64;
                let row = decode_row(key, order)?;
                if check_retractions
                    && Self::is_assertion_retracted_in_txn(&retractions, row.graph, row.key)?
                {
                    continue;
                }
                if rows.len() == limit {
                    more = true;
                    break;
                }
                rows.push(row);
                last_key = Some(key.to_vec());
            }
        }
        let tag = if options.include_retracted {
            order.tag() + RAW_ORDER_TAG_OFFSET
        } else {
            order.tag()
        };
        let next = match (more, last_key) {
            (true, Some(last)) => Some(encode_continuation(tag, &fingerprint(pattern), &last)),
            _ => None,
        };
        Ok(ScanPage {
            order,
            rows,
            next,
            cost,
        })
    }

    /// Checks all seven data tables and all eleven metadata rows, returning the
    /// primary triple [`IndexState`].
    pub fn verify(&self) -> Result<IndexState, IndexError> {
        self.verify_all().map(|full| full.triples)
    }

    fn precheck_available(&self) -> Result<(), IndexError> {
        let read = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&read)?;
        Ok(())
    }

    fn write_primary_rows(
        txn: &WriteTransaction,
        assertions: impl IntoIterator<Item = IndexedTriple>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut spo = txn.open_table(SPO).map_err(storage)?;
        let mut pos = txn.open_table(POS).map_err(storage)?;
        let mut osp = txn.open_table(OSP).map_err(storage)?;
        for t in assertions {
            let fresh = spo
                .insert(row_key(&t, Order::Spo).as_slice(), ())
                .map_err(storage)?
                .is_none();
            if !fresh {
                continue;
            }
            pos.insert(row_key(&t, Order::Pos).as_slice(), ())
                .map_err(storage)?;
            osp.insert(row_key(&t, Order::Osp).as_slice(), ())
                .map_err(storage)?;
            state.count += 1;
            xor_into(&mut state.digest, &row_digest(&t));
        }
        Ok(())
    }

    fn write_primary_meta(txn: &WriteTransaction, state: &IndexState) -> Result<(), IndexError> {
        let mut meta = txn.open_table(META).map_err(storage)?;
        meta.insert(META_SCHEMA, INDEX_SCHEMA.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_COUNT, state.count.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_DIGEST, state.digest.as_slice())
            .map_err(storage)?;
        Ok(())
    }

    fn write_meta_pair(
        txn: &WriteTransaction,
        count_key: &'static str,
        digest_key: &'static str,
        state: &IndexState,
    ) -> Result<(), IndexError> {
        let mut meta = txn.open_table(META).map_err(storage)?;
        meta.insert(count_key, state.count.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(digest_key, state.digest.as_slice())
            .map_err(storage)?;
        Ok(())
    }

    fn write_all_meta(txn: &WriteTransaction, state: &FullIndexState) -> Result<(), IndexError> {
        let mut meta = txn.open_table(META).map_err(storage)?;
        meta.insert(META_SCHEMA, INDEX_SCHEMA.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_COUNT, state.triples.count.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_DIGEST, state.triples.digest.as_slice())
            .map_err(storage)?;
        meta.insert(
            META_TYPE_TIME_COUNT,
            state.type_time.count.to_be_bytes().as_slice(),
        )
        .map_err(storage)?;
        meta.insert(META_TYPE_TIME_DIGEST, state.type_time.digest.as_slice())
            .map_err(storage)?;
        meta.insert(
            META_AUTHOR_SEQ_COUNT,
            state.author_seq.count.to_be_bytes().as_slice(),
        )
        .map_err(storage)?;
        meta.insert(META_AUTHOR_SEQ_DIGEST, state.author_seq.digest.as_slice())
            .map_err(storage)?;
        meta.insert(
            META_WILLOW_3D_COUNT,
            state.willow_3d.count.to_be_bytes().as_slice(),
        )
        .map_err(storage)?;
        meta.insert(META_WILLOW_3D_DIGEST, state.willow_3d.digest.as_slice())
            .map_err(storage)?;
        meta.insert(
            META_RETRACTIONS_COUNT,
            state.retractions.count.to_be_bytes().as_slice(),
        )
        .map_err(storage)?;
        meta.insert(META_RETRACTIONS_DIGEST, state.retractions.digest.as_slice())
            .map_err(storage)?;
        Ok(())
    }

    fn open_read_unit(
        txn: &ReadTransaction,
        def: TableDefinition<'static, &'static [u8], ()>,
        name: &'static str,
    ) -> Result<ReadOnlyTable<&'static [u8], ()>, IndexError> {
        match txn.open_table(def) {
            Ok(table) => Ok(table),
            Err(TableError::TableDoesNotExist(_)) => Err(IndexError::Unavailable(name)),
            Err(err) => Err(storage(err)),
        }
    }

    fn open_read_bytes(
        txn: &ReadTransaction,
        def: TableDefinition<'static, &'static [u8], &'static [u8]>,
        name: &'static str,
    ) -> Result<ReadOnlyTable<&'static [u8], &'static [u8]>, IndexError> {
        match txn.open_table(def) {
            Ok(table) => Ok(table),
            Err(TableError::TableDoesNotExist(_)) => Err(IndexError::Unavailable(name)),
            Err(err) => Err(storage(err)),
        }
    }

    fn read_state_pair<T: ReadableTable<&'static str, &'static [u8]>>(
        meta: &T,
        count_key: &'static str,
        digest_key: &'static str,
    ) -> Result<IndexState, IndexError> {
        let count_bytes = meta
            .get(count_key)
            .map_err(storage)?
            .map(|v| v.value().to_vec())
            .ok_or(IndexError::Unavailable(count_key))?;
        let Ok(count) = <[u8; 8]>::try_from(count_bytes) else {
            return Err(corrupt("meta", "count is not 8 bytes"));
        };
        let digest_bytes = meta
            .get(digest_key)
            .map_err(storage)?
            .map(|v| v.value().to_vec())
            .ok_or(IndexError::Unavailable(digest_key))?;
        let Ok(digest) = <[u8; 32]>::try_from(digest_bytes) else {
            return Err(corrupt("meta", "digest is not 32 bytes"));
        };
        Ok(IndexState {
            count: u64::from_be_bytes(count),
            digest,
        })
    }

    fn primary_state_from<T: ReadableTable<&'static str, &'static [u8]>>(
        meta: &T,
    ) -> Result<IndexState, IndexError> {
        let schema_bytes = meta
            .get(META_SCHEMA)
            .map_err(storage)?
            .map(|v| v.value().to_vec())
            .ok_or(IndexError::Unavailable(META_SCHEMA))?;
        let Ok(schema_arr) = <[u8; 8]>::try_from(schema_bytes) else {
            return Err(corrupt("meta", "schema is not 8 bytes"));
        };
        let schema = u64::from_be_bytes(schema_arr);
        if schema != INDEX_SCHEMA {
            return Err(IndexError::UnsupportedSchema(schema));
        }
        Self::read_state_pair(meta, META_COUNT, META_DIGEST)
    }

    fn full_state_from<T: ReadableTable<&'static str, &'static [u8]>>(
        meta: &T,
    ) -> Result<FullIndexState, IndexError> {
        let triples = Self::primary_state_from(meta)?;
        let type_time = Self::read_state_pair(meta, META_TYPE_TIME_COUNT, META_TYPE_TIME_DIGEST)?;
        let author_seq =
            Self::read_state_pair(meta, META_AUTHOR_SEQ_COUNT, META_AUTHOR_SEQ_DIGEST)?;
        let willow_3d = Self::read_state_pair(meta, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST)?;
        let retractions =
            Self::read_state_pair(meta, META_RETRACTIONS_COUNT, META_RETRACTIONS_DIGEST)?;
        Ok(FullIndexState {
            triples,
            type_time,
            author_seq,
            willow_3d,
            retractions,
        })
    }

    /// Reads and validates all meta rows and verifies all eight tables exist.
    /// Primary meta keys and `SPO`/`POS`/`OSP` are checked first to preserve
    /// exact `Unavailable` error diagnostics.
    fn full_meta(txn: &ReadTransaction) -> Result<FullIndexState, IndexError> {
        let meta = match txn.open_table(META) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => {
                return Err(IndexError::Unavailable("meta"));
            }
            Err(err) => return Err(storage(err)),
        };
        let triples = Self::primary_state_from(&meta)?;
        for order in Order::ALL {
            Self::open_read_unit(txn, order.table(), order.name())?;
        }
        let type_time = Self::read_state_pair(&meta, META_TYPE_TIME_COUNT, META_TYPE_TIME_DIGEST)?;
        let author_seq =
            Self::read_state_pair(&meta, META_AUTHOR_SEQ_COUNT, META_AUTHOR_SEQ_DIGEST)?;
        let willow_3d = Self::read_state_pair(&meta, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST)?;
        let retractions =
            Self::read_state_pair(&meta, META_RETRACTIONS_COUNT, META_RETRACTIONS_DIGEST)?;
        Self::open_read_bytes(txn, TYPE_TIME, "type_time")?;
        Self::open_read_unit(txn, AUTHOR_SEQ, "author_seq")?;
        Self::open_read_bytes(txn, WILLOW_3D, "willow_3d")?;
        Self::open_read_unit(txn, RETRACTIONS, "retractions")?;
        Ok(FullIndexState {
            triples,
            type_time,
            author_seq,
            willow_3d,
            retractions,
        })
    }

    fn has_prefix(
        table: &ReadOnlyTable<&'static [u8], ()>,
        prefix: &[u8],
    ) -> Result<bool, IndexError> {
        let mut iter = table
            .range((Bound::Included(prefix), Bound::Unbounded))
            .map_err(storage)?;
        match iter.next() {
            Some(entry) => {
                let (key, _) = entry.map_err(storage)?;
                Ok(key.value().starts_with(prefix))
            }
            None => Ok(false),
        }
    }

    fn is_record_retracted_in_txn(
        retractions: &ReadOnlyTable<&'static [u8], ()>,
        graph: [u8; 32],
        record: [u8; 32],
    ) -> Result<bool, IndexError> {
        let whole_prefix = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&record)
            .null()
            .build();
        Self::has_prefix(retractions, &whole_prefix)
    }

    fn is_assertion_retracted_in_txn(
        retractions: &ReadOnlyTable<&'static [u8], ()>,
        graph: [u8; 32],
        key: AssertionKey,
    ) -> Result<bool, IndexError> {
        if Self::is_record_retracted_in_txn(retractions, graph, key.record)? {
            return Ok(true);
        }
        let assertion_prefix = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&key.record)
            .int(i64::from(key.index))
            .build();
        Self::has_prefix(retractions, &assertion_prefix)
    }
}
