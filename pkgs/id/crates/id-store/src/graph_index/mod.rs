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
//! the row count, monotonic epoch, and order-independent XOR-BLAKE3 set digest
//! for every table family (12 metadata rows total). [`GraphIndex::verify`] and
//! [`GraphIndex::verify_all`] recompute counts and digests across all nine data
//! tables (`graph_spo`, `graph_pos`, `graph_osp`, `graph_type_time`,
//! `graph_author_seq`, `graph_willow_3d`, `graph_retractions`, `graph_assertions`,
//! `graph_frontiers`) so missing, extra, altered, value-tampered, or undecodable
//! rows are always reported as corruption, never served as truth; any missing
//! table or meta row makes the index unavailable.
//!
//! Exported publicly by `id_store::graph_index` and depends only on `redb`,
//! `id_core::tuple`, and `blake3`.

mod codec;
mod secondary;
mod types;

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::ops::Bound;
use std::path::Path;

use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{
    Database, Durability, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, TableDefinition, TableError, TableHandle, WriteTransaction,
};

pub use codec::{
    author_seq_key, decode_author_seq, decode_retraction, decode_row, decode_type_time,
    decode_willow_3d, plan, retraction_key, row_key, type_time_key, willow_3d_key, willow_3d_value,
};
pub use types::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, FullIndexState, GraphFrontier,
    INDEX_SCHEMA, IndexBatch, IndexCommitResult, IndexDurability, IndexError, IndexState,
    IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES, MAX_WILLOW_PATH_BYTES, Order, Pattern,
    ROW_CEILING, RetractionEntry, RetractionFilter, RetractionQuery, ScanCost, ScanDirection,
    ScanOptions, ScanPage, SecondaryScanPage, TypeTimeEntry, TypeTimeQuery, WILLOW_VALUE_BYTES,
    Willow3dQuery, WillowEntry,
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
const GRAPH_ASSERTIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_assertions");
const GRAPH_FRONTIERS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_frontiers");
const META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("graph_index_meta");

const META_SCHEMA: &str = "schema";
const META_COUNT: &str = "count";
const META_DIGEST: &str = "digest";
const META_EPOCH: &str = "epoch";
const META_TYPE_TIME_COUNT: &str = "type_time_count";
const META_TYPE_TIME_DIGEST: &str = "type_time_digest";
const META_AUTHOR_SEQ_COUNT: &str = "author_seq_count";
const META_AUTHOR_SEQ_DIGEST: &str = "author_seq_digest";
const META_WILLOW_3D_COUNT: &str = "willow_3d_count";
const META_WILLOW_3D_DIGEST: &str = "willow_3d_digest";
const META_RETRACTIONS_COUNT: &str = "retractions_count";
const META_RETRACTIONS_DIGEST: &str = "retractions_digest";
const FRONTIER_BYTES: usize = 48;

/// Snapshot-isolated read session holding one `redb` read transaction across primary,
/// secondary, assertion, retraction, and per-graph frontier tables.
pub struct GraphReadSession<'a> {
    state: FullIndexState,
    epoch: u64,
    spo: ReadOnlyTable<&'static [u8], ()>,
    pos: ReadOnlyTable<&'static [u8], ()>,
    osp: ReadOnlyTable<&'static [u8], ()>,
    type_time: ReadOnlyTable<&'static [u8], &'static [u8]>,
    author_seq: ReadOnlyTable<&'static [u8], ()>,
    willow_3d: ReadOnlyTable<&'static [u8], &'static [u8]>,
    assertions: ReadOnlyTable<&'static [u8], &'static [u8]>,
    retractions: ReadOnlyTable<&'static [u8], ()>,
    frontiers: ReadOnlyTable<&'static [u8], &'static [u8]>,
    _txn: ReadTransaction,
    _marker: PhantomData<&'a GraphIndex>,
}

impl fmt::Debug for GraphReadSession<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphReadSession")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

impl GraphReadSession<'_> {
    /// Full index state at this read snapshot.
    #[must_use]
    pub const fn state(&self) -> &FullIndexState {
        &self.state
    }
    /// Monotonic commit epoch at this read snapshot.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }
    const fn order_table(&self, order: Order) -> &ReadOnlyTable<&'static [u8], ()> {
        match order {
            Order::Spo => &self.spo,
            Order::Pos => &self.pos,
            Order::Osp => &self.osp,
        }
    }

    /// Enumerates non-empty live graphs readable under `policy` in ascending graph-ID order.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn readable_graphs(
        &self,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<[u8; 32]>, IndexError> {
        let mut out = Vec::new();
        for entry in self.frontiers.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let graph = <[u8; 32]>::try_from(k.value())
                .map_err(|_| corrupt("graph_frontiers", "bad graph key"))?;
            if decode_frontier(v.value())?.count > 0 && policy.may_read(&LogicalGraphId::new(graph))
            {
                out.push(graph);
            }
        }
        Ok(out)
    }

    /// Live per-graph frontier for `graph`, if any assertions touched `graph`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn per_graph_frontier(
        &self,
        graph: &[u8; 32],
    ) -> Result<Option<GraphFrontier>, IndexError> {
        self.frontiers
            .get(graph.as_slice())
            .map_err(storage)?
            .map(|v| decode_frontier(v.value()))
            .transpose()
    }

    /// Checks whether `(graph, key)` is retracted (per-assertion or whole-record).
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn is_retracted(&self, graph: &[u8; 32], key: AssertionKey) -> Result<bool, IndexError> {
        if self.retractions.is_empty().map_err(storage)? {
            return Ok(false);
        }
        GraphIndex::is_assertion_retracted_in_txn(&self.retractions, *graph, key)
    }

    /// Looks up all active (non-retracted) assertions sharing `(graph, key)` in `O(log N + k)`,
    /// verifying each 4-tuple key digest against its decoded row digest.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn lookup_assertions(
        &self,
        graph: &[u8; 32],
        key: AssertionKey,
    ) -> Result<Vec<IndexedTriple>, IndexError> {
        if self.is_retracted(graph, key)? {
            return Ok(Vec::new());
        }
        let pfx = assertion_id_key(graph, key);
        let upper_owned = prefix_upper_bound(&pfx);
        let upper = bound_as_ref(&upper_owned);
        if bounds_are_empty(Bound::Included(pfx.as_slice()), upper) {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in self
            .assertions
            .range((Bound::Included(pfx.as_slice()), upper))
            .map_err(storage)?
        {
            let (k, v) = entry.map_err(storage)?;
            if !k.value().starts_with(&pfx) {
                break;
            }
            let (kg, kk, key_digest) = decode_assertion_id_key(k.value())?;
            if kg != *graph || kk != key {
                return Err(corrupt("graph_assertions", "row key does not match prefix"));
            }
            let (subject, predicate, object) = decode_assertion_terms(v.value())?;
            let t = IndexedTriple {
                key,
                graph: *graph,
                subject,
                predicate,
                object,
            };
            if row_digest(&t) != key_digest {
                return Err(corrupt("graph_assertions", "key digest differs from row"));
            }
            out.push(t);
        }
        Ok(out)
    }

    /// Looks up one active (non-retracted) assertion by `(graph, key)` in `O(log N)`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn lookup_assertion(
        &self,
        graph: &[u8; 32],
        key: AssertionKey,
    ) -> Result<Option<IndexedTriple>, IndexError> {
        Ok(self.lookup_assertions(graph, key)?.into_iter().next())
    }

    /// Reads one primary triple page inside this read session's single snapshot transaction.
    ///
    /// # Errors
    ///
    /// [`IndexError`] on invalid limit, bad continuation, corruption, or storage error.
    pub fn scan_with_options(
        &self,
        pattern: &Pattern,
        after: Option<&Continuation>,
        limit: usize,
        options: ScanOptions,
    ) -> Result<ScanPage, IndexError> {
        let (order, _) = plan(pattern);
        scan_primary_tables(
            self.order_table(order),
            &self.retractions,
            pattern,
            after,
            limit,
            options,
        )
    }

    /// Reads one `graph_type_time` page inside this read session's single snapshot transaction.
    ///
    /// # Errors
    ///
    /// [`IndexError`] on invalid limit/range, bad continuation, corruption, or storage error.
    pub fn scan_type_time(
        &self,
        query: &TypeTimeQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<TypeTimeEntry>, IndexError> {
        secondary::scan_type_time_tables(&self.type_time, &self.retractions, query, after, limit)
    }

    /// Reads one `graph_author_seq` page inside this read session's single snapshot transaction.
    ///
    /// # Errors
    ///
    /// [`IndexError`] on invalid limit/range, bad continuation, corruption, or storage error.
    pub fn scan_author_seq(
        &self,
        query: &AuthorSeqQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<AuthorSeqEntry>, IndexError> {
        secondary::scan_author_seq_tables(&self.author_seq, &self.retractions, query, after, limit)
    }

    /// Reads one `graph_willow_3d` page inside this read session's single snapshot transaction.
    ///
    /// # Errors
    ///
    /// [`IndexError`] on invalid limit/range, bad continuation, corruption, or storage error.
    pub fn scan_willow_3d(
        &self,
        query: &Willow3dQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<WillowEntry>, IndexError> {
        secondary::scan_willow_3d_tables(&self.willow_3d, &self.retractions, query, after, limit)
    }

    /// Seeks `order` within `prefix` starting at `lower_bound`, filtering retracted assertions.
    ///
    /// # Errors
    ///
    /// [`IndexError::LimitOutOfRange`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn seek_after(
        &self,
        order: Order,
        prefix: &[u8],
        lower_bound: Bound<&[u8]>,
        limit: usize,
    ) -> Result<(Vec<(Vec<u8>, IndexedTriple)>, bool, ScanCost), IndexError> {
        check_limit(limit)?;
        let scoped_graph = leading_graph_from_prefix(prefix);
        let check_ret = match scoped_graph {
            Some(ref g) => GraphIndex::graph_has_retractions_in_txn(&self.retractions, g)?,
            None => !self.retractions.is_empty().map_err(storage)?,
        };
        let upper_owned = prefix_upper_bound(prefix);
        let upper = bound_as_ref(&upper_owned);
        let (mut rows, mut cost, mut more) = (Vec::new(), ScanCost::default(), false);
        let mut last_ret_graph: Option<([u8; 32], bool)> = None;
        if !bounds_are_empty(lower_bound, upper) {
            for entry in self
                .order_table(order)
                .range((lower_bound, upper))
                .map_err(storage)?
            {
                let (k, _) = entry.map_err(storage)?;
                let kb = k.value();
                if !kb.starts_with(prefix) {
                    break;
                }
                cost.scanned_rows += 1;
                cost.scanned_bytes += kb.len() as u64;
                let row = decode_row(kb, order)?;
                if check_ret {
                    let graph_has_ret = if scoped_graph.is_some() {
                        true
                    } else if let Some((lg, has)) = last_ret_graph
                        && lg == row.graph
                    {
                        has
                    } else {
                        let has = GraphIndex::graph_has_retractions_in_txn(
                            &self.retractions,
                            &row.graph,
                        )?;
                        last_ret_graph = Some((row.graph, has));
                        has
                    };
                    if graph_has_ret
                        && GraphIndex::is_assertion_retracted_in_txn(
                            &self.retractions,
                            row.graph,
                            row.key,
                        )?
                    {
                        continue;
                    }
                }
                if rows.len() == limit {
                    more = true;
                    break;
                }
                rows.push((kb.to_vec(), row));
            }
        }
        Ok((rows, more, cost))
    }

    /// Bounded live existence probe in `order` within `prefix`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn prefix_exists(
        &self,
        order: Order,
        prefix: &[u8],
    ) -> Result<(bool, ScanCost), IndexError> {
        let scoped_graph = leading_graph_from_prefix(prefix);
        let check_ret = match scoped_graph {
            Some(ref g) => GraphIndex::graph_has_retractions_in_txn(&self.retractions, g)?,
            None => !self.retractions.is_empty().map_err(storage)?,
        };
        let upper_owned = prefix_upper_bound(prefix);
        let upper = bound_as_ref(&upper_owned);
        let mut cost = ScanCost::default();
        let mut last_ret_graph: Option<([u8; 32], bool)> = None;
        if !bounds_are_empty(Bound::Included(prefix), upper) {
            for entry in self
                .order_table(order)
                .range((Bound::Included(prefix), upper))
                .map_err(storage)?
            {
                let (k, _) = entry.map_err(storage)?;
                let kb = k.value();
                if !kb.starts_with(prefix) {
                    break;
                }
                cost.scanned_rows += 1;
                cost.scanned_bytes += kb.len() as u64;
                if check_ret {
                    let row = decode_row(kb, order)?;
                    let graph_has_ret = if scoped_graph.is_some() {
                        true
                    } else if let Some((lg, has)) = last_ret_graph
                        && lg == row.graph
                    {
                        has
                    } else {
                        let has = GraphIndex::graph_has_retractions_in_txn(
                            &self.retractions,
                            &row.graph,
                        )?;
                        last_ret_graph = Some((row.graph, has));
                        has
                    };
                    if graph_has_ret
                        && GraphIndex::is_assertion_retracted_in_txn(
                            &self.retractions,
                            row.graph,
                            row.key,
                        )?
                    {
                        continue;
                    }
                }
                return Ok((true, cost));
            }
        }
        Ok((false, cost))
    }
}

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

    /// Opens an in-memory graph index backed by [`redb::backends::InMemoryBackend`]
    /// and initializes all required tables as an empty index.
    ///
    /// # Errors
    ///
    /// Returns [`IndexError::Storage`] if the in-memory database cannot be
    /// initialized.
    pub fn open_in_memory() -> Result<Self, IndexError> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(storage)?;
        let index = Self { db };
        let _ = index.rebuild(std::iter::empty())?;
        Ok(index)
    }

    /// Opens or creates the index file at `path`, initializing empty tables via
    /// [`GraphIndex::rebuild`] when the file has no tables yet
    /// ([`IndexError::Unavailable`]).
    ///
    /// Existing initialized indexes are returned untouched; schema or corruption
    /// errors are propagated without overwriting existing data.
    ///
    /// # Errors
    ///
    /// Returns [`IndexError::UnsupportedSchema`], [`IndexError::Corrupt`], or
    /// [`IndexError::Storage`].
    pub fn open_or_init(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        let index = Self::open(path)?;
        match index.state() {
            Ok(_) => Ok(index),
            Err(IndexError::Unavailable(_)) => {
                let _ = index.rebuild(std::iter::empty())?;
                Ok(index)
            }
            Err(err) => Err(err),
        }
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

    /// Reads the monotonic commit epoch.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn epoch(&self) -> Result<u64, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let meta = txn.open_table(META).map_err(storage)?;
        Self::epoch_from(&meta)
    }

    /// Reads the live per-graph frontier for `graph`, if present.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn per_graph_frontier(
        &self,
        graph: &[u8; 32],
    ) -> Result<Option<GraphFrontier>, IndexError> {
        self.open_read_session()?.per_graph_frontier(graph)
    }

    /// Opens a single snapshot-isolated [`GraphReadSession`].
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn open_read_session(&self) -> Result<GraphReadSession<'_>, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let state = Self::full_meta(&txn)?;
        let epoch = {
            let meta = txn.open_table(META).map_err(storage)?;
            Self::epoch_from(&meta)?
        };
        let spo = Self::open_read_unit(&txn, SPO, Order::Spo.name())?;
        let pos = Self::open_read_unit(&txn, POS, Order::Pos.name())?;
        let osp = Self::open_read_unit(&txn, OSP, Order::Osp.name())?;
        let type_time = Self::open_read_bytes(&txn, TYPE_TIME, "type_time")?;
        let author_seq = Self::open_read_unit(&txn, AUTHOR_SEQ, "author_seq")?;
        let willow_3d = Self::open_read_bytes(&txn, WILLOW_3D, "willow_3d")?;
        let assertions = Self::open_read_bytes(&txn, GRAPH_ASSERTIONS, "graph_assertions")?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        let frontiers = Self::open_read_bytes(&txn, GRAPH_FRONTIERS, "graph_frontiers")?;
        Ok(GraphReadSession {
            state,
            epoch,
            spo,
            pos,
            osp,
            type_time,
            author_seq,
            willow_3d,
            assertions,
            retractions,
            frontiers,
            _txn: txn,
            _marker: PhantomData,
        })
    }

    /// Forces all prior [`IndexDurability::Eventual`] commits to durable disk storage.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn flush_durable(&self) -> Result<(), IndexError> {
        let mut txn = self.db.begin_write().map_err(storage)?;
        txn.set_durability(Durability::Immediate).map_err(storage)?;
        txn.commit().map_err(storage)?;
        Ok(())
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
        let txn = self.db.begin_write().map_err(storage)?;
        let (mut state, epoch) = Self::full_meta_write(&txn)?;
        let applied = Self::write_primary_rows(&txn, assertions, &mut state.triples)?;
        Self::write_primary_meta(&txn, &state.triples)?;
        if !applied.is_empty() {
            Self::write_epoch(&txn, epoch + 1)?;
        }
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
        let (order, _) = plan(pattern);
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_unit(&txn, order.table(), order.name())?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        scan_primary_tables(&table, &retractions, pattern, after, limit, options)
    }

    /// Checks all nine data tables and all twelve metadata rows, returning the
    /// primary triple [`IndexState`].
    pub fn verify(&self) -> Result<IndexState, IndexError> {
        self.verify_all().map(|full| full.triples)
    }

    /// Validates all required table names and metadata rows inside an already
    /// open write transaction, avoiding a redundant read transaction while
    /// preserving exact `Unavailable` / `UnsupportedSchema` diagnostics without
    /// creating missing tables.
    pub(super) fn full_meta_write(
        txn: &WriteTransaction,
    ) -> Result<(FullIndexState, u64), IndexError> {
        let (mut has_meta, mut has_spo, mut has_pos, mut has_osp) = (false, false, false, false);
        let (mut has_tt, mut has_as, mut has_w3, mut has_ret) = (false, false, false, false);
        for handle in txn.list_tables().map_err(storage)? {
            match handle.name() {
                "graph_index_meta" => has_meta = true,
                "graph_spo" => has_spo = true,
                "graph_pos" => has_pos = true,
                "graph_osp" => has_osp = true,
                "graph_type_time" => has_tt = true,
                "graph_author_seq" => has_as = true,
                "graph_willow_3d" => has_w3 = true,
                "graph_retractions" => has_ret = true,
                _ => {}
            }
        }
        if !has_meta {
            return Err(IndexError::Unavailable("meta"));
        }
        let meta = txn.open_table(META).map_err(storage)?;
        let triples = Self::primary_state_from(&meta)?;
        if !has_spo {
            return Err(IndexError::Unavailable(Order::Spo.name()));
        }
        if !has_pos {
            return Err(IndexError::Unavailable(Order::Pos.name()));
        }
        if !has_osp {
            return Err(IndexError::Unavailable(Order::Osp.name()));
        }
        let type_time = Self::read_state_pair(&meta, META_TYPE_TIME_COUNT, META_TYPE_TIME_DIGEST)?;
        let author_seq =
            Self::read_state_pair(&meta, META_AUTHOR_SEQ_COUNT, META_AUTHOR_SEQ_DIGEST)?;
        let willow_3d = Self::read_state_pair(&meta, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST)?;
        let retractions =
            Self::read_state_pair(&meta, META_RETRACTIONS_COUNT, META_RETRACTIONS_DIGEST)?;
        if !has_tt {
            return Err(IndexError::Unavailable("type_time"));
        }
        if !has_as {
            return Err(IndexError::Unavailable("author_seq"));
        }
        if !has_w3 {
            return Err(IndexError::Unavailable("willow_3d"));
        }
        if !has_ret {
            return Err(IndexError::Unavailable("retractions"));
        }
        let epoch = Self::epoch_from(&meta)?;
        Ok((
            FullIndexState {
                triples,
                type_time,
                author_seq,
                willow_3d,
                retractions,
            },
            epoch,
        ))
    }

    pub(super) fn write_primary_rows(
        txn: &WriteTransaction,
        assertions: impl IntoIterator<Item = IndexedTriple>,
        state: &mut IndexState,
    ) -> Result<Vec<IndexedTriple>, IndexError> {
        let mut spo = txn.open_table(SPO).map_err(storage)?;
        let mut pos = txn.open_table(POS).map_err(storage)?;
        let mut osp = txn.open_table(OSP).map_err(storage)?;
        let mut aids = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
        let mut frontiers = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;
        let retractions = txn.open_table(RETRACTIONS).map_err(storage)?;
        let ret_nonempty = !retractions.is_empty().map_err(storage)?;
        let mut graph_has_ret: BTreeMap<[u8; 32], bool> = BTreeMap::new();
        let mut deltas: BTreeMap<[u8; 32], FrontierDelta> = BTreeMap::new();
        let mut applied = Vec::new();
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
            let d = row_digest(&t);
            aids.insert(
                assertion_row_key(&t.graph, t.key, &d).as_slice(),
                encode_assertion_terms(&t).as_slice(),
            )
            .map_err(storage)?;
            state.count += 1;
            xor_into(&mut state.digest, &d);
            let retracted = if ret_nonempty {
                let has = match graph_has_ret.get(&t.graph) {
                    Some(&cached) => cached,
                    None => {
                        let probed = Self::graph_has_retractions_in_txn(&retractions, &t.graph)?;
                        graph_has_ret.insert(t.graph, probed);
                        probed
                    }
                };
                has && Self::is_assertion_retracted_write(&retractions, t.graph, t.key)?
            } else {
                false
            };
            if !retracted {
                let delta = deltas.entry(t.graph).or_default();
                delta.count += 1;
                delta.ops += 1;
                xor_into(&mut delta.digest, &d);
                applied.push(t);
            }
        }
        Self::apply_frontier_deltas(&mut frontiers, &deltas, true)?;
        Ok(applied)
    }

    /// Pre-sorts and deduplicates primary rows in memory before writing into
    /// freshly deleted `redb` tables in `rebuild_all`, maximizing sequential
    /// B-tree leaf locality while batching `GRAPH_FRONTIERS` once per graph.
    pub(super) fn write_primary_rows_sorted(
        txn: &WriteTransaction,
        assertions: Vec<IndexedTriple>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut spo_rows: Vec<(Vec<u8>, IndexedTriple)> = Vec::with_capacity(assertions.len());
        for t in assertions {
            let k = row_key(&t, Order::Spo);
            spo_rows.push((k, t));
        }
        spo_rows.sort_by(|(a, _), (b, _)| a.cmp(b));
        spo_rows.dedup_by(|(a, _), (b, _)| a == b);

        let mut pos_keys: Vec<Vec<u8>> = Vec::with_capacity(spo_rows.len());
        let mut osp_keys: Vec<Vec<u8>> = Vec::with_capacity(spo_rows.len());
        let mut aid_rows: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(spo_rows.len());
        let mut deltas: BTreeMap<[u8; 32], FrontierDelta> = BTreeMap::new();

        {
            let mut spo = txn.open_table(SPO).map_err(storage)?;
            for (spo_key, t) in &spo_rows {
                spo.insert(spo_key.as_slice(), ()).map_err(storage)?;
                let d = blake3::derive_key(codec::ROW_DIGEST_CONTEXT, spo_key);
                state.count += 1;
                xor_into(&mut state.digest, &d);
                let delta = deltas.entry(t.graph).or_default();
                delta.count += 1;
                delta.ops += 1;
                xor_into(&mut delta.digest, &d);
                pos_keys.push(row_key(t, Order::Pos));
                osp_keys.push(row_key(t, Order::Osp));
                aid_rows.push((
                    assertion_row_key(&t.graph, t.key, &d),
                    encode_assertion_terms(t),
                ));
            }
        }
        drop(spo_rows);

        pos_keys.sort();
        {
            let mut pos = txn.open_table(POS).map_err(storage)?;
            for k in &pos_keys {
                pos.insert(k.as_slice(), ()).map_err(storage)?;
            }
        }
        drop(pos_keys);

        osp_keys.sort();
        {
            let mut osp = txn.open_table(OSP).map_err(storage)?;
            for k in &osp_keys {
                osp.insert(k.as_slice(), ()).map_err(storage)?;
            }
        }
        drop(osp_keys);

        aid_rows.sort_by(|(a, _), (b, _)| a.cmp(b));
        {
            let mut aids = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
            for (k, v) in &aid_rows {
                aids.insert(k.as_slice(), v.as_slice()).map_err(storage)?;
            }
        }
        drop(aid_rows);

        let mut frontiers = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;
        Self::apply_frontier_deltas(&mut frontiers, &deltas, true)?;
        Ok(())
    }

    pub(super) fn apply_frontier_deltas(
        frontiers: &mut redb::Table<'_, &'static [u8], &'static [u8]>,
        deltas: &BTreeMap<[u8; 32], FrontierDelta>,
        add: bool,
    ) -> Result<(), IndexError> {
        for (graph, delta) in deltas {
            if delta.ops == 0 {
                continue;
            }
            let mut gf = frontiers
                .get(graph.as_slice())
                .map_err(storage)?
                .map(|v| decode_frontier(v.value()))
                .transpose()?
                .unwrap_or_default();
            gf.count = if add {
                gf.count + delta.count
            } else {
                gf.count.saturating_sub(delta.count)
            };
            xor_into(&mut gf.digest, &delta.digest);
            gf.graph_epoch += delta.ops;
            frontiers
                .insert(graph.as_slice(), encode_frontier(&gf).as_slice())
                .map_err(storage)?;
        }
        Ok(())
    }

    fn write_epoch(txn: &WriteTransaction, epoch: u64) -> Result<(), IndexError> {
        let mut meta = txn.open_table(META).map_err(storage)?;
        meta.insert(META_EPOCH, epoch.to_be_bytes().as_slice())
            .map_err(storage)?;
        Ok(())
    }

    fn epoch_from<T: ReadableTable<&'static str, &'static [u8]>>(
        meta: &T,
    ) -> Result<u64, IndexError> {
        let raw = meta
            .get(META_EPOCH)
            .map_err(storage)?
            .map(|v| v.value().to_vec())
            .ok_or(IndexError::Unavailable(META_EPOCH))?;
        let arr = <[u8; 8]>::try_from(raw).map_err(|_| corrupt("meta", "epoch is not 8 bytes"))?;
        Ok(u64::from_be_bytes(arr))
    }

    fn is_assertion_retracted_write<T: ReadableTable<&'static [u8], ()>>(
        retractions: &T,
        graph: [u8; 32],
        key: AssertionKey,
    ) -> Result<bool, IndexError> {
        let whole = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&key.record)
            .null()
            .build();
        if retractions
            .range((Bound::Included(whole.as_slice()), Bound::Unbounded))
            .map_err(storage)?
            .next()
            .transpose()
            .map_err(storage)?
            .is_some_and(|(k, _)| k.value().starts_with(&whole))
        {
            return Ok(true);
        }
        let one = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&key.record)
            .int(i64::from(key.index))
            .build();
        Ok(retractions
            .range((Bound::Included(one.as_slice()), Bound::Unbounded))
            .map_err(storage)?
            .next()
            .transpose()
            .map_err(storage)?
            .is_some_and(|(k, _)| k.value().starts_with(&one)))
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

    /// Reads and validates the 11 core state metadata rows and verifies primary/secondary/retraction tables exist.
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

    fn has_prefix<T: ReadableTable<&'static [u8], ()>>(
        table: &T,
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

    /// Probes whether `graph` has any tombstone (whole-record or per-assertion)
    /// in `graph_retractions`. Both encodings begin with `TupleEncoder::bytes(graph)`.
    pub(super) fn graph_has_retractions_in_txn<T: ReadableTable<&'static [u8], ()>>(
        retractions: &T,
        graph: &[u8; 32],
    ) -> Result<bool, IndexError> {
        let prefix = TupleEncoder::new().bytes(graph).build();
        Self::has_prefix(retractions, &prefix)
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

fn assertion_id_key(graph: &[u8; 32], key: AssertionKey) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(graph)
        .bytes(&key.record)
        .int(i64::from(key.index))
        .build()
}

fn assertion_row_key(graph: &[u8; 32], key: AssertionKey, digest: &[u8; 32]) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(graph)
        .bytes(&key.record)
        .int(i64::from(key.index))
        .bytes(digest)
        .build()
}

fn assertion_record_prefix(graph: &[u8; 32], record: &[u8; 32]) -> Vec<u8> {
    TupleEncoder::new().bytes(graph).bytes(record).build()
}

fn scan_primary_tables(
    table: &ReadOnlyTable<&'static [u8], ()>,
    retractions: &ReadOnlyTable<&'static [u8], ()>,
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
    let check_retractions = !options.include_retracted
        && GraphIndex::graph_has_retractions_in_txn(retractions, &pattern.graph)?;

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
                && GraphIndex::is_assertion_retracted_in_txn(retractions, row.graph, row.key)?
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

/// Decodes a 4-tuple `graph_assertions` key `(graph, record, index, row_digest)`.
fn decode_assertion_id_key(bytes: &[u8]) -> Result<([u8; 32], AssertionKey, [u8; 32]), IndexError> {
    let vals = decode_tuple(bytes).map_err(|_| corrupt("graph_assertions", "key decode"))?;
    let [
        TupleValue::Bytes(g),
        TupleValue::Bytes(r),
        TupleValue::Int(i),
        TupleValue::Bytes(d),
    ] = <[TupleValue; 4]>::try_from(vals).map_err(|_| corrupt("graph_assertions", "key arity"))?
    else {
        return Err(corrupt("graph_assertions", "key types"));
    };
    Ok((
        <[u8; 32]>::try_from(g).map_err(|_| corrupt("graph_assertions", "bad graph"))?,
        AssertionKey {
            record: <[u8; 32]>::try_from(r)
                .map_err(|_| corrupt("graph_assertions", "bad record"))?,
            index: u32::try_from(i).map_err(|_| corrupt("graph_assertions", "bad index"))?,
        },
        <[u8; 32]>::try_from(d).map_err(|_| corrupt("graph_assertions", "bad digest"))?,
    ))
}

fn encode_assertion_terms(t: &IndexedTriple) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&t.subject)
        .bytes(&t.predicate)
        .bytes(&t.object)
        .build()
}

fn decode_assertion_terms(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), IndexError> {
    let vals = decode_tuple(bytes).map_err(|_| corrupt("graph_assertions", "terms decode"))?;
    let [
        TupleValue::Bytes(s),
        TupleValue::Bytes(p),
        TupleValue::Bytes(o),
    ] = <[TupleValue; 3]>::try_from(vals)
        .map_err(|_| corrupt("graph_assertions", "terms arity"))?
    else {
        return Err(corrupt("graph_assertions", "terms types"));
    };
    Ok((s, p, o))
}

fn encode_frontier(f: &GraphFrontier) -> [u8; FRONTIER_BYTES] {
    let mut out = [0_u8; FRONTIER_BYTES];
    out[..8].copy_from_slice(&f.count.to_be_bytes());
    out[8..40].copy_from_slice(&f.digest);
    out[40..48].copy_from_slice(&f.graph_epoch.to_be_bytes());
    out
}

#[derive(Default)]
pub(super) struct FrontierDelta {
    pub(super) count: u64,
    pub(super) digest: [u8; 32],
    pub(super) ops: u64,
}

/// Extracts a leading complete tuple-encoded 32-byte graph ID from `prefix`, if present.
/// Used to scope retraction probes to a single graph without false negatives.
fn leading_graph_from_prefix(prefix: &[u8]) -> Option<[u8; 32]> {
    if prefix.first().copied() != Some(0x01) {
        return None;
    }
    let mut out = [0_u8; 32];
    let mut idx = 1usize;
    let mut written = 0usize;
    while idx < prefix.len() {
        let b = prefix[idx];
        if b == 0x00 {
            let next = *prefix.get(idx + 1)?;
            if next == 0x00 {
                return (written == 32).then_some(out);
            }
            if next != 0xFF || written >= 32 {
                return None;
            }
            out[written] = 0x00;
            written += 1;
            idx += 2;
        } else {
            if written >= 32 {
                return None;
            }
            out[written] = b;
            written += 1;
            idx += 1;
        }
    }
    None
}

pub(super) fn decode_frontier(bytes: &[u8]) -> Result<GraphFrontier, IndexError> {
    if bytes.len() != FRONTIER_BYTES {
        return Err(corrupt("graph_frontiers", "not 48 bytes"));
    }
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(&bytes[8..40]);
    Ok(GraphFrontier {
        count: u64::from_be_bytes(
            bytes[..8]
                .try_into()
                .map_err(|_| corrupt("graph_frontiers", "count"))?,
        ),
        digest,
        graph_epoch: u64::from_be_bytes(
            bytes[40..48]
                .try_into()
                .map_err(|_| corrupt("graph_frontiers", "epoch"))?,
        ),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod open_helpers_tests {
    use super::*;

    fn sample_triple(graph: [u8; 32], subject: &[u8], predicate: &[u8], object: &[u8]) -> IndexedTriple {
        IndexedTriple {
            graph,
            subject: subject.to_vec(),
            predicate: predicate.to_vec(),
            object: object.to_vec(),
            key: AssertionKey {
                record: [0xAB; 32],
                index: 0,
            },
        }
    }

    #[test]
    fn open_in_memory_starts_initialized_and_supports_append_scan_verify() {
        let index = GraphIndex::open_in_memory().expect("open_in_memory");
        assert_eq!(index.state().expect("state").count, 0);
        assert_eq!(index.verify().expect("verify").count, 0);

        let graph = [0x11; 32];
        let triple = sample_triple(graph, b"id.vault/v1:note:n1", b"title", b"\"Hello\"");
        let after = index.append([triple.clone()]).expect("append");
        assert_eq!(after.count, 1);

        let page = index
            .scan(
                &Pattern {
                    graph,
                    subject: None,
                    predicate: None,
                    object: None,
                },
                None,
                10,
            )
            .expect("scan");
        assert_eq!(page.rows, vec![triple]);
        assert_eq!(index.verify().expect("verify after append").count, 1);
    }

    #[test]
    fn open_or_init_initializes_fresh_file_and_preserves_existing_data_on_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("graph-index.redb");

        let graph = [0x22; 32];
        let triple = sample_triple(
            graph,
            b"id.issue-board/v1:issue:ID-99",
            b"title",
            b"\"Persist me\"",
        );

        {
            let index = GraphIndex::open_or_init(&path).expect("first open_or_init");
            assert_eq!(index.state().expect("initial state").count, 0);
            let state = index.append([triple.clone()]).expect("append");
            assert_eq!(state.count, 1);
        }

        // Reopening an already initialized index must preserve its rows rather than rebuilding empty.
        let reopened = GraphIndex::open_or_init(&path).expect("second open_or_init");
        assert_eq!(reopened.state().expect("reopened state").count, 1);
        let page = reopened
            .scan(
                &Pattern {
                    graph,
                    subject: None,
                    predicate: None,
                    object: None,
                },
                None,
                10,
            )
            .expect("scan after reopen");
        assert_eq!(page.rows, vec![triple]);
        assert_eq!(reopened.verify().expect("verify after reopen").count, 1);
    }
}
