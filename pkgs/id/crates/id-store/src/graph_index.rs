//! Rebuildable ordered triple indexes and bounded continuation scans
//! (slice A-GRAPH-9125-02, issue #10234; design part A §4.2, statements
//! S5.4, S5.6, S5.7 and S5.11).
//!
//! An initial redb materialization of graph assertions. Each assertion is
//! one triple of a verified signed graph record, named by its record ID and
//! its position in that record. It is stored three times, in SPO, POS and
//! OSP tables, keyed by `id_core::tuple` encodings of
//!
//! ```text
//! (graph, first term, second term, third term, record, index)
//! ```
//!
//! where the terms are the canonical term bytes of slice A-GRAPH-9125-01,
//! permuted for the table's order. Every pattern with a fixed graph has a
//! leading-component prefix in one of the three tables, so a scan never
//! filters: each row it reads is a row it returns.
//!
//! The index is derived data. It holds no signature and is never the
//! authority for a triple: signed record bytes are, and [`GraphIndex::rebuild`]
//! recreates the index from them. A meta table records the index schema
//! version, the assertion count and an order-independent set digest (the XOR
//! of a BLAKE3 hash per assertion). [`GraphIndex::verify`] recomputes both
//! from each of the three tables, so a missing, extra, altered or
//! undecodable row in any table is reported as corruption, never served as
//! truth; a missing table or meta row makes the index unavailable.
//!
//! The crate root does not declare this module yet (slice 9110-09 wires
//! graph exports); `tests/graph_index_rebuild.rs` includes it by path. It
//! depends only on redb, `id_core::tuple` and BLAKE3, and takes terms as the
//! canonical bytes the caller has already verified.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Bound;
use std::path::Path;

use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::{
    Database, Durability, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable,
    TableDefinition, TableError, WriteTransaction,
};

/// Version of this index's key layout and meta rows.
pub const INDEX_SCHEMA: u64 = 1;

/// Largest page a scan may ask for (the design's initial row ceiling).
pub const ROW_CEILING: usize = 1_000;

const SPO: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_spo");
const POS: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_pos");
const OSP: TableDefinition<'static, &'static [u8], ()> = TableDefinition::new("graph_osp");
const META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("graph_index_meta");
const GRAPH_ASSERTIONS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_assertions");
const GRAPH_RETRACTION_TABLE: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_retractions");
const GRAPH_FRONTIERS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_frontiers");
const GRAPH_TYPE_TIME: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_type_time");
const GRAPH_AUTHOR_SEQ: TableDefinition<'static, &'static [u8], ()> =
    TableDefinition::new("graph_author_seq");
const GRAPH_WILLOW_3D: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_willow_3d");
const GRAPH_SECONDARY_REFS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("graph_secondary_refs");

const META_SCHEMA: &str = "schema";
const META_COUNT: &str = "count";
const META_DIGEST: &str = "digest";
const META_EPOCH: &str = "epoch";

const SEC_TAG_TYPE_TIME: u8 = 0;
const SEC_TAG_AUTHOR_SEQ: u8 = 1;
const SEC_TAG_WILLOW_3D: u8 = 2;

const FRONTIER_BYTES: usize = 8 + 32 + 8;

/// Domain separation for the per-assertion digest.
const ROW_DIGEST_CONTEXT: &str = "id graph index row v1";
/// Domain separation for a scan pattern's fingerprint.
const PATTERN_CONTEXT: &str = "id graph index pattern v1";

/// One of the three stored orders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Order {
    /// Subject, predicate, object.
    Spo,
    /// Predicate, object, subject.
    Pos,
    /// Object, subject, predicate.
    Osp,
}

impl Order {
    /// Every order, in table order.
    pub const ALL: [Self; 3] = [Self::Spo, Self::Pos, Self::Osp];

    const fn table(self) -> TableDefinition<'static, &'static [u8], ()> {
        match self {
            Self::Spo => SPO,
            Self::Pos => POS,
            Self::Osp => OSP,
        }
    }

    const fn tag(self) -> i64 {
        match self {
            Self::Spo => 0,
            Self::Pos => 1,
            Self::Osp => 2,
        }
    }

    /// The order's stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Spo => "spo",
            Self::Pos => "pos",
            Self::Osp => "osp",
        }
    }
}

/// An assertion's identity: the signed record and the triple's position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssertionKey {
    /// The record's envelope ID digest.
    pub record: [u8; 32],
    /// The triple's index in the record.
    pub index: u32,
}

/// One assertion as the index stores it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IndexedTriple {
    /// The assertion's identity.
    pub key: AssertionKey,
    /// The logical graph.
    pub graph: [u8; 32],
    /// Canonical subject term bytes.
    pub subject: Vec<u8>,
    /// Canonical predicate term bytes.
    pub predicate: Vec<u8>,
    /// Canonical object term bytes.
    pub object: Vec<u8>,
}

/// A pattern over one graph: each term is fixed or open.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pattern {
    /// The logical graph.
    pub graph: [u8; 32],
    /// Canonical subject bytes, if fixed.
    pub subject: Option<Vec<u8>>,
    /// Canonical predicate bytes, if fixed.
    pub predicate: Option<Vec<u8>>,
    /// Canonical object bytes, if fixed.
    pub object: Option<Vec<u8>>,
}

/// What one scan read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanCost {
    /// Index rows read, including the one row read past a full page to
    /// learn whether another page follows.
    pub scanned_rows: u64,
    /// Index key bytes read.
    pub scanned_bytes: u64,
}

/// One page of a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanPage {
    /// The order the rows are in.
    pub order: Order,
    /// The matching assertions, in that order.
    pub rows: Vec<IndexedTriple>,
    /// Where the next page starts; `None` when the scan is complete.
    pub next: Option<Continuation>,
    /// What this page read.
    pub cost: ScanCost,
}

impl ScanPage {
    /// Whether the scan has no further rows.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.next.is_none()
    }
}

/// An opaque position inside one pattern's scan.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Continuation(Vec<u8>);

impl Continuation {
    /// The continuation's bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Wraps bytes received from a caller; they are checked on use.
    #[must_use]
    pub const fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

/// Counts written by a rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexState {
    /// Distinct assertions indexed.
    pub count: u64,
    /// Order-independent digest of the indexed set.
    pub digest: [u8; 32],
}

/// Per-graph live count, XOR digest, and monotonic graph epoch (`GRAPH_FRONTIERS`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GraphFrontier {
    /// Active assertions currently indexed in this graph.
    pub count: u64,
    /// Order-independent XOR digest of assertions in this graph.
    pub digest: [u8; 32],
    /// Monotonic mutation counter for this graph.
    pub graph_epoch: u64,
}

/// Commit durability mode for index writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IndexDurability {
    /// Flush transaction durably to disk before commit returns (`redb::Durability::Immediate`).
    #[default]
    Immediate,
    /// Defer fsync until a subsequent immediate commit or [`GraphIndex::flush_durable`] (`redb::Durability::None`).
    Eventual,
}

impl IndexDurability {
    const fn as_redb(self) -> Durability {
        match self {
            Self::Immediate => Durability::Immediate,
            Self::Eventual => Durability::None,
        }
    }
}

/// Retraction tombstone request for a target assertion `(graph, record, index)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RetractionRequest {
    /// Logical graph of the retracted assertion.
    pub graph: [u8; 32],
    /// Identity of the target assertion being retracted.
    pub target: AssertionKey,
    /// Envelope ID digest of the signed retraction record.
    pub retraction_record: [u8; 32],
}

/// Secondary covering index row for time-ordered typed feeds (`graph_type_time`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypeTimeEntry {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Application-assigned type tag.
    pub type_tag: u64,
    /// Timestamp or logical sequence number.
    pub ts_or_seq: u64,
    /// Canonical subject term bytes.
    pub subject: Vec<u8>,
    /// Source assertion identity.
    pub key: AssertionKey,
    /// Projected summary payload bytes.
    pub summary_bytes: Vec<u8>,
}

/// Secondary covering index row for trusted-author sequence scans (`graph_author_seq`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuthorSeqEntry {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Author Ed25519 verifying key bytes.
    pub author_pk: [u8; 32],
    /// Author sequence number.
    pub seq: u64,
    /// Source assertion identity.
    pub key: AssertionKey,
}

/// Secondary covering index row for Meadowcap/Willow 3D area queries (`graph_willow_3d`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Willow3dEntry {
    /// Namespace ID (mapped to graph / capability boundary).
    pub namespace_id: [u8; 32],
    /// Subspace ID.
    pub subspace_id: [u8; 32],
    /// Hierarchical path bytes.
    pub path: Vec<u8>,
    /// Entry timestamp.
    pub timestamp: u64,
    /// Source assertion identity.
    pub key: AssertionKey,
    /// Entry metadata bytes (e.g. payload digest, length, auth ref).
    pub metadata_bytes: Vec<u8>,
}

/// Mixed assertion, retraction, and secondary-index write batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexBatch {
    /// Assertions to insert (unless already present or tombstoned).
    pub assertions: Vec<IndexedTriple>,
    /// Retractions to record and physically remove from active index tables.
    pub retractions: Vec<RetractionRequest>,
    /// Secondary `graph_type_time` entries.
    pub type_time: Vec<TypeTimeEntry>,
    /// Secondary `graph_author_seq` entries.
    pub author_seq: Vec<AuthorSeqEntry>,
    /// Secondary `graph_willow_3d` entries.
    pub willow_3d: Vec<Willow3dEntry>,
}

impl IndexBatch {
    /// Empty write batch.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an assertion to this batch.
    pub fn insert_triple(&mut self, triple: IndexedTriple) -> &mut Self {
        self.assertions.push(triple);
        self
    }

    /// Appends a retraction request to this batch.
    pub fn retract_triple(&mut self, retraction: RetractionRequest) -> &mut Self {
        self.retractions.push(retraction);
        self
    }

    /// Appends a `graph_type_time` covering entry to this batch.
    pub fn insert_type_time(&mut self, entry: TypeTimeEntry) -> &mut Self {
        self.type_time.push(entry);
        self
    }

    /// Appends a `graph_author_seq` covering entry to this batch.
    pub fn insert_author_seq(&mut self, entry: AuthorSeqEntry) -> &mut Self {
        self.author_seq.push(entry);
        self
    }

    /// Appends a `graph_willow_3d` covering entry to this batch.
    pub fn insert_willow_3d(&mut self, entry: Willow3dEntry) -> &mut Self {
        self.willow_3d.push(entry);
        self
    }
}

/// Outcome of [`GraphIndex::commit_batch`] or [`GraphIndex::retract`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexCommitResult {
    /// Monotonic index commit epoch before this commit.
    pub prev_epoch: u64,
    /// Monotonic index commit epoch after this commit.
    pub new_epoch: u64,
    /// Global index state after commit.
    pub state: IndexState,
    /// Assertions newly inserted into the active index during this commit.
    pub applied: Vec<IndexedTriple>,
    /// Active assertions physically removed by retractions during this commit.
    pub retracted: Vec<IndexedTriple>,
}

/// Why an index operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexError {
    /// The storage engine failed.
    Storage(String),
    /// A table or meta row is missing; rebuild from signed records.
    Unavailable(&'static str),
    /// The index was written under a schema this reader does not know.
    UnsupportedSchema(u64),
    /// The index disagrees with itself; rebuild from signed records.
    Corrupt {
        /// The table where the disagreement was found.
        table: &'static str,
        /// What was wrong.
        problem: &'static str,
    },
    /// The continuation does not belong to this pattern or schema.
    CursorMismatch,
    /// The page size is zero or above [`ROW_CEILING`].
    LimitOutOfRange(usize),
}

impl IndexError {
    /// A stable failure class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Storage(_) => "storage",
            Self::Unavailable(_) => "index_unavailable",
            Self::UnsupportedSchema(_) => "unsupported_schema",
            Self::Corrupt { .. } => "index_corrupt",
            Self::CursorMismatch => "cursor_mismatch",
            Self::LimitOutOfRange(_) => "limit_out_of_range",
        }
    }
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(e) => write!(f, "graph index storage error: {e}"),
            Self::Unavailable(what) => write!(f, "graph index unavailable: {what} missing"),
            Self::UnsupportedSchema(v) => write!(f, "graph index schema {v} is not supported"),
            Self::Corrupt { table, problem } => write!(f, "graph index {table} corrupt: {problem}"),
            Self::CursorMismatch => f.write_str("continuation does not belong to this scan"),
            Self::LimitOutOfRange(n) => {
                write!(f, "page size {n} is outside 1..={ROW_CEILING}")
            }
        }
    }
}

impl std::error::Error for IndexError {}

fn storage(err: impl fmt::Display) -> IndexError {
    IndexError::Storage(err.to_string())
}

const fn corrupt(table: &'static str, problem: &'static str) -> IndexError {
    IndexError::Corrupt { table, problem }
}

/// The three terms in `order`.
const fn permute(t: &IndexedTriple, order: Order) -> [&[u8]; 3] {
    let (s, p, o) = (
        t.subject.as_slice(),
        t.predicate.as_slice(),
        t.object.as_slice(),
    );
    match order {
        Order::Spo => [s, p, o],
        Order::Pos => [p, o, s],
        Order::Osp => [o, s, p],
    }
}

/// The table key for `t` in `order`.
#[must_use]
pub fn row_key(t: &IndexedTriple, order: Order) -> Vec<u8> {
    let [a, b, c] = permute(t, order);
    TupleEncoder::new()
        .bytes(&t.graph)
        .bytes(a)
        .bytes(b)
        .bytes(c)
        .bytes(&t.key.record)
        .int(i64::from(t.key.index))
        .build()
}

/// Decodes a table key written in `order`.
///
/// # Errors
///
/// [`IndexError::Corrupt`] when the key is not a well-formed row.
pub fn decode_row(key: &[u8], order: Order) -> Result<IndexedTriple, IndexError> {
    let table = order.name();
    let values = decode_tuple(key).map_err(|_| corrupt(table, "key does not decode"))?;
    let [
        TupleValue::Bytes(graph),
        TupleValue::Bytes(a),
        TupleValue::Bytes(b),
        TupleValue::Bytes(c),
        TupleValue::Bytes(record),
        TupleValue::Int(index),
    ] = <[TupleValue; 6]>::try_from(values)
        .map_err(|_| corrupt(table, "key has the wrong arity"))?
    else {
        return Err(corrupt(table, "key has the wrong element types"));
    };
    let graph = <[u8; 32]>::try_from(graph).map_err(|_| corrupt(table, "graph is not 32 bytes"))?;
    let record =
        <[u8; 32]>::try_from(record).map_err(|_| corrupt(table, "record is not 32 bytes"))?;
    let index = u32::try_from(index).map_err(|_| corrupt(table, "index is out of range"))?;
    let (subject, predicate, object) = match order {
        Order::Spo => (a, b, c),
        Order::Pos => (c, a, b),
        Order::Osp => (b, c, a),
    };
    Ok(IndexedTriple {
        key: AssertionKey { record, index },
        graph,
        subject,
        predicate,
        object,
    })
}

fn b32(bytes: Vec<u8>, table: &'static str, field: &'static str) -> Result<[u8; 32], IndexError> {
    <[u8; 32]>::try_from(bytes).map_err(|_| corrupt(table, field))
}

fn b_u32(val: i64, table: &'static str) -> Result<u32, IndexError> {
    u32::try_from(val).map_err(|_| corrupt(table, "index is out of range"))
}

fn b_u64(bytes: &[u8], table: &'static str) -> Result<u64, IndexError> {
    let arr = <[u8; 8]>::try_from(bytes).map_err(|_| corrupt(table, "u64 field is not 8 bytes"))?;
    Ok(u64::from_be_bytes(arr))
}

fn assertion_id_key(graph: &[u8; 32], key: AssertionKey) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(graph)
        .bytes(&key.record)
        .int(i64::from(key.index))
        .build()
}

fn decode_assertion_id_key(bytes: &[u8], table: &'static str) -> Result<([u8; 32], AssertionKey), IndexError> {
    let vals = decode_tuple(bytes).map_err(|_| corrupt(table, "assertion id does not decode"))?;
    let [TupleValue::Bytes(g), TupleValue::Bytes(r), TupleValue::Int(i)] =
        <[TupleValue; 3]>::try_from(vals).map_err(|_| corrupt(table, "assertion id arity"))?
    else {
        return Err(corrupt(table, "assertion id types"));
    };
    Ok((
        b32(g, table, "graph is not 32 bytes")?,
        AssertionKey { record: b32(r, table, "record is not 32 bytes")?, index: b_u32(i, table)? },
    ))
}

fn encode_assertion_terms(t: &IndexedTriple) -> Vec<u8> {
    TupleEncoder::new().bytes(&t.subject).bytes(&t.predicate).bytes(&t.object).build()
}

fn decode_assertion_terms(bytes: &[u8], table: &'static str) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), IndexError> {
    let vals = decode_tuple(bytes).map_err(|_| corrupt(table, "terms do not decode"))?;
    let [TupleValue::Bytes(s), TupleValue::Bytes(p), TupleValue::Bytes(o)] =
        <[TupleValue; 3]>::try_from(vals).map_err(|_| corrupt(table, "terms arity"))?
    else {
        return Err(corrupt(table, "terms types"));
    };
    Ok((s, p, o))
}

fn retraction_key(req: &RetractionRequest) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&req.graph)
        .bytes(&req.target.record)
        .int(i64::from(req.target.index))
        .bytes(&req.retraction_record)
        .build()
}

fn retraction_prefix(graph: &[u8; 32], key: AssertionKey) -> Vec<u8> {
    assertion_id_key(graph, key)
}

fn decode_retraction_key(bytes: &[u8]) -> Result<RetractionRequest, IndexError> {
    let t = "graph_retractions";
    let vals = decode_tuple(bytes).map_err(|_| corrupt(t, "key does not decode"))?;
    let [TupleValue::Bytes(g), TupleValue::Bytes(r), TupleValue::Int(i), TupleValue::Bytes(rr)] =
        <[TupleValue; 4]>::try_from(vals).map_err(|_| corrupt(t, "key arity"))?
    else {
        return Err(corrupt(t, "key types"));
    };
    Ok(RetractionRequest {
        graph: b32(g, t, "graph")?,
        target: AssertionKey { record: b32(r, t, "record")?, index: b_u32(i, t)? },
        retraction_record: b32(rr, t, "retraction_record")?,
    })
}

fn encode_frontier(f: &GraphFrontier) -> [u8; FRONTIER_BYTES] {
    let mut out = [0_u8; FRONTIER_BYTES];
    out[..8].copy_from_slice(&f.count.to_be_bytes());
    out[8..40].copy_from_slice(&f.digest);
    out[40..48].copy_from_slice(&f.graph_epoch.to_be_bytes());
    out
}

fn decode_frontier(bytes: &[u8]) -> Result<GraphFrontier, IndexError> {
    if bytes.len() != FRONTIER_BYTES {
        return Err(corrupt("graph_frontiers", "frontier value is not 48 bytes"));
    }
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(&bytes[8..40]);
    Ok(GraphFrontier {
        count: b_u64(&bytes[..8], "graph_frontiers")?,
        digest,
        graph_epoch: b_u64(&bytes[40..48], "graph_frontiers")?,
    })
}

fn type_time_key(e: &TypeTimeEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&e.graph)
        .bytes(&e.type_tag.to_be_bytes())
        .bytes(&e.ts_or_seq.to_be_bytes())
        .bytes(&e.subject)
        .bytes(&e.key.record)
        .int(i64::from(e.key.index))
        .build()
}

fn decode_type_time_entry(key: &[u8], value: &[u8]) -> Result<TypeTimeEntry, IndexError> {
    let t = "graph_type_time";
    let vals = decode_tuple(key).map_err(|_| corrupt(t, "key does not decode"))?;
    let [TupleValue::Bytes(g), TupleValue::Bytes(tt), TupleValue::Bytes(ts), TupleValue::Bytes(sub), TupleValue::Bytes(rec), TupleValue::Int(i)] =
        <[TupleValue; 6]>::try_from(vals).map_err(|_| corrupt(t, "key arity"))?
    else {
        return Err(corrupt(t, "key types"));
    };
    Ok(TypeTimeEntry {
        graph: b32(g, t, "graph")?,
        type_tag: b_u64(&tt, t)?,
        ts_or_seq: b_u64(&ts, t)?,
        subject: sub,
        key: AssertionKey { record: b32(rec, t, "record")?, index: b_u32(i, t)? },
        summary_bytes: value.to_vec(),
    })
}

fn author_seq_key(e: &AuthorSeqEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&e.graph)
        .bytes(&e.author_pk)
        .bytes(&e.seq.to_be_bytes())
        .bytes(&e.key.record)
        .int(i64::from(e.key.index))
        .build()
}

fn decode_author_seq_entry(key: &[u8]) -> Result<AuthorSeqEntry, IndexError> {
    let t = "graph_author_seq";
    let vals = decode_tuple(key).map_err(|_| corrupt(t, "key does not decode"))?;
    let [TupleValue::Bytes(g), TupleValue::Bytes(pk), TupleValue::Bytes(seq), TupleValue::Bytes(rec), TupleValue::Int(i)] =
        <[TupleValue; 5]>::try_from(vals).map_err(|_| corrupt(t, "key arity"))?
    else {
        return Err(corrupt(t, "key types"));
    };
    Ok(AuthorSeqEntry {
        graph: b32(g, t, "graph")?,
        author_pk: b32(pk, t, "author_pk")?,
        seq: b_u64(&seq, t)?,
        key: AssertionKey { record: b32(rec, t, "record")?, index: b_u32(i, t)? },
    })
}

fn willow_3d_key(e: &Willow3dEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&e.namespace_id)
        .bytes(&e.subspace_id)
        .bytes(&e.path)
        .bytes(&e.timestamp.to_be_bytes())
        .bytes(&e.key.record)
        .int(i64::from(e.key.index))
        .build()
}

fn decode_willow_3d_entry(key: &[u8], value: &[u8]) -> Result<Willow3dEntry, IndexError> {
    let t = "graph_willow_3d";
    let vals = decode_tuple(key).map_err(|_| corrupt(t, "key does not decode"))?;
    let [TupleValue::Bytes(ns), TupleValue::Bytes(sub), TupleValue::Bytes(path), TupleValue::Bytes(ts), TupleValue::Bytes(rec), TupleValue::Int(i)] =
        <[TupleValue; 6]>::try_from(vals).map_err(|_| corrupt(t, "key arity"))?
    else {
        return Err(corrupt(t, "key types"));
    };
    Ok(Willow3dEntry {
        namespace_id: b32(ns, t, "namespace_id")?,
        subspace_id: b32(sub, t, "subspace_id")?,
        path,
        timestamp: b_u64(&ts, t)?,
        key: AssertionKey { record: b32(rec, t, "record")?, index: b_u32(i, t)? },
        metadata_bytes: value.to_vec(),
    })
}

fn encode_sec_refs(refs: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    for (tag, raw) in refs {
        enc.int(i64::from(*tag)).bytes(raw);
    }
    enc.build()
}

fn decode_sec_refs(bytes: &[u8]) -> Result<Vec<(u8, Vec<u8>)>, IndexError> {
    let t = "graph_secondary_refs";
    let values = decode_tuple(bytes).map_err(|_| corrupt(t, "refs do not decode"))?;
    if values.len() % 2 != 0 {
        return Err(corrupt(t, "refs arity is odd"));
    }
    values
        .chunks_exact(2)
        .map(|pair| match pair {
            [TupleValue::Int(tag), TupleValue::Bytes(raw)] => {
                Ok((u8::try_from(*tag).map_err(|_| corrupt(t, "tag out of range"))?, raw.clone()))
            }
            _ => Err(corrupt(t, "refs types")),
        })
        .collect()
}

/// A hash of one assertion, the same whichever table it was read from.
fn row_digest(t: &IndexedTriple) -> [u8; 32] {
    blake3::derive_key(ROW_DIGEST_CONTEXT, &row_key(t, Order::Spo))
}

fn xor_into(acc: &mut [u8; 32], digest: &[u8; 32]) {
    for (a, d) in acc.iter_mut().zip(digest) {
        *a ^= d;
    }
}

/// The table and key prefix that answer `pattern`, every fixed term
/// leading.
#[must_use]
pub fn plan(pattern: &Pattern) -> (Order, Vec<u8>) {
    let (s, p, o) = (
        pattern.subject.as_deref(),
        pattern.predicate.as_deref(),
        pattern.object.as_deref(),
    );
    let (order, lead): (Order, Vec<&[u8]>) = match (s, p, o) {
        (Some(s), Some(p), Some(o)) => (Order::Spo, vec![s, p, o]),
        (Some(s), Some(p), None) => (Order::Spo, vec![s, p]),
        (Some(s), None, None) => (Order::Spo, vec![s]),
        (None, Some(p), Some(o)) => (Order::Pos, vec![p, o]),
        (None, Some(p), None) => (Order::Pos, vec![p]),
        (Some(s), None, Some(o)) => (Order::Osp, vec![o, s]),
        (None, None, Some(o)) => (Order::Osp, vec![o]),
        (None, None, None) => (Order::Spo, vec![]),
    };
    let mut encoder = TupleEncoder::new();
    encoder.bytes(&pattern.graph);
    for term in lead {
        encoder.bytes(term);
    }
    (order, encoder.build())
}

fn fingerprint(pattern: &Pattern) -> Vec<u8> {
    let mut encoder = TupleEncoder::new();
    encoder.bytes(&pattern.graph);
    for term in [&pattern.subject, &pattern.predicate, &pattern.object] {
        match term {
            Some(bytes) => encoder.bytes(bytes),
            None => encoder.null(),
        };
    }
    blake3::derive_key(PATTERN_CONTEXT, &encoder.build()).to_vec()
}

fn continuation(order: Order, pattern: &Pattern, last: &[u8]) -> Continuation {
    Continuation(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap_or(i64::MAX))
            .int(order.tag())
            .bytes(&fingerprint(pattern))
            .bytes(last)
            .build(),
    )
}

/// The last key the continuation names, if it belongs to this scan.
fn resume(
    cont: &Continuation,
    order: Order,
    pattern: &Pattern,
    prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let values = decode_tuple(&cont.0).map_err(|_| IndexError::CursorMismatch)?;
    let [
        TupleValue::Int(schema),
        TupleValue::Int(tag),
        TupleValue::Bytes(print),
        TupleValue::Bytes(last),
    ] = <[TupleValue; 4]>::try_from(values).map_err(|_| IndexError::CursorMismatch)?
    else {
        return Err(IndexError::CursorMismatch);
    };
    if u64::try_from(schema).ok() != Some(INDEX_SCHEMA)
        || tag != order.tag()
        || print != fingerprint(pattern)
        || !last.starts_with(prefix)
    {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

/// Snapshot-isolated read session holding one `redb` read transaction and opened tables.
pub struct GraphReadSession<'a> {
    state: IndexState,
    epoch: u64,
    spo: ReadOnlyTable<&'static [u8], ()>,
    pos: ReadOnlyTable<&'static [u8], ()>,
    osp: ReadOnlyTable<&'static [u8], ()>,
    assertions: ReadOnlyTable<&'static [u8], &'static [u8]>,
    retractions: ReadOnlyTable<&'static [u8], ()>,
    frontiers: ReadOnlyTable<&'static [u8], &'static [u8]>,
    type_time: ReadOnlyTable<&'static [u8], &'static [u8]>,
    author_seq: ReadOnlyTable<&'static [u8], ()>,
    willow_3d: ReadOnlyTable<&'static [u8], &'static [u8]>,
    _txn: ReadTransaction,
    _marker: PhantomData<&'a GraphIndex>,
}

impl fmt::Debug for GraphReadSession<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphReadSession")
            .field("state", &self.state)
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

impl GraphReadSession<'_> {
    /// Index count and XOR digest at the session's read snapshot.
    #[must_use]
    pub const fn state(&self) -> IndexState {
        self.state
    }

    /// Monotonic index commit epoch at the session's read snapshot.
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

    /// Enumerates non-empty graphs readable under `policy` in ascending graph-ID order.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, IndexError> {
        let mut out = Vec::new();
        for entry in self.frontiers.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let graph = <[u8; 32]>::try_from(k.value())
                .map_err(|_| corrupt("graph_frontiers", "graph key is not 32 bytes"))?;
            let frontier = decode_frontier(v.value())?;
            if frontier.count > 0 && policy.may_read(&LogicalGraphId::new(graph)) {
                out.push(graph);
            }
        }
        Ok(out)
    }

    /// Returns the per-graph frontier for `graph`, if any mutations touched `graph`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn per_graph_frontier(&self, graph: &[u8; 32]) -> Result<Option<GraphFrontier>, IndexError> {
        match self.frontiers.get(graph.as_slice()).map_err(storage)? {
            Some(v) => Ok(Some(decode_frontier(v.value())?)),
            None => Ok(None),
        }
    }

    /// Looks up one active assertion by `(graph, key)` in `O(log N)` via `GRAPH_ASSERTIONS`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn lookup_assertion(
        &self,
        graph: &[u8; 32],
        key: AssertionKey,
    ) -> Result<Option<IndexedTriple>, IndexError> {
        let aid = assertion_id_key(graph, key);
        let Some(val) = self.assertions.get(aid.as_slice()).map_err(storage)? else {
            return Ok(None);
        };
        let (subject, predicate, object) = decode_assertion_terms(val.value(), "graph_assertions")?;
        Ok(Some(IndexedTriple {
            key,
            graph: *graph,
            subject,
            predicate,
            object,
        }))
    }

    /// Checks whether `(graph, key)` has a retraction tombstone in `GRAPH_RETRACTION_TABLE`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn is_retracted(&self, graph: &[u8; 32], key: AssertionKey) -> Result<bool, IndexError> {
        let prefix = retraction_prefix(graph, key);
        let mut iter = self
            .retractions
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage)?;
        match iter.next().transpose().map_err(storage)? {
            Some((k, _)) => Ok(k.value().starts_with(&prefix)),
            None => Ok(false),
        }
    }

    /// Seeks `order` table within `prefix` starting at `lower_bound`, returning up to `limit`
    /// `(raw_key, IndexedTriple)` pairs, `more` flag, and `ScanCost`.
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
        if limit == 0 {
            return Err(IndexError::LimitOutOfRange(limit));
        }
        let table = self.order_table(order);
        let mut rows = Vec::new();
        let mut cost = ScanCost::default();
        let mut more = false;
        for entry in table.range((lower_bound, Bound::Unbounded)).map_err(storage)? {
            let (key, _) = entry.map_err(storage)?;
            let key = key.value();
            if !key.starts_with(prefix) {
                break;
            }
            cost.scanned_rows += 1;
            cost.scanned_bytes += key.len() as u64;
            if rows.len() == limit {
                more = true;
                break;
            }
            let row = decode_row(key, order)?;
            rows.push((key.to_vec(), row));
        }
        Ok((rows, more, cost))
    }

    /// Point/prefix existence probe in `order` returning `(exists, ScanCost)`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn prefix_exists(&self, order: Order, prefix: &[u8]) -> Result<(bool, ScanCost), IndexError> {
        let table = self.order_table(order);
        let mut iter = table
            .range((Bound::Included(prefix), Bound::Unbounded))
            .map_err(storage)?;
        match iter.next().transpose().map_err(storage)? {
            Some((k, _)) if k.value().starts_with(prefix) => Ok((
                true,
                ScanCost {
                    scanned_rows: 1,
                    scanned_bytes: k.value().len() as u64,
                },
            )),
            _ => Ok((false, ScanCost::default())),
        }
    }

    /// Bounded keyset scan on `graph_type_time` within `[from_ts, to_ts]`.
    ///
    /// # Errors
    ///
    /// [`IndexError::LimitOutOfRange`], [`IndexError::CursorMismatch`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn scan_type_time(
        &self,
        graph: [u8; 32],
        type_tag: u64,
        from_ts: u64,
        to_ts: u64,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<(Vec<(Vec<u8>, TypeTimeEntry)>, bool, ScanCost), IndexError> {
        let prefix = TupleEncoder::new().bytes(&graph).bytes(&type_tag.to_be_bytes()).build();
        let start = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&type_tag.to_be_bytes())
            .bytes(&from_ts.to_be_bytes())
            .build();
        scan_bounded_range(
            &self.type_time,
            &prefix,
            &start,
            from_ts > to_ts,
            after_key,
            limit,
            decode_type_time_entry,
            |e| e.ts_or_seq <= to_ts,
        )
    }

    /// Bounded keyset scan on `graph_author_seq` within `[from_seq, to_seq]`.
    ///
    /// # Errors
    ///
    /// [`IndexError::LimitOutOfRange`], [`IndexError::CursorMismatch`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn scan_author_seq(
        &self,
        graph: [u8; 32],
        author_pk: [u8; 32],
        from_seq: u64,
        to_seq: u64,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<(Vec<(Vec<u8>, AuthorSeqEntry)>, bool, ScanCost), IndexError> {
        let prefix = TupleEncoder::new().bytes(&graph).bytes(&author_pk).build();
        let start = TupleEncoder::new()
            .bytes(&graph)
            .bytes(&author_pk)
            .bytes(&from_seq.to_be_bytes())
            .build();
        scan_bounded_range(
            &self.author_seq,
            &prefix,
            &start,
            from_seq > to_seq,
            after_key,
            limit,
            |k, ()| decode_author_seq_entry(k),
            |e| e.seq <= to_seq,
        )
    }

    /// Bounded keyset scan on `graph_willow_3d` for a namespace, optional subspace, and optional path prefix.
    ///
    /// # Errors
    ///
    /// [`IndexError::LimitOutOfRange`], [`IndexError::CursorMismatch`], [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn scan_willow_3d(
        &self,
        namespace_id: [u8; 32],
        subspace_id: Option<[u8; 32]>,
        path_prefix: Option<&[u8]>,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<(Vec<(Vec<u8>, Willow3dEntry)>, bool, ScanCost), IndexError> {
        if limit == 0 {
            return Err(IndexError::LimitOutOfRange(limit));
        }
        let mut enc = TupleEncoder::new();
        enc.bytes(&namespace_id);
        if let Some(sub) = subspace_id {
            enc.bytes(&sub);
            if let Some(path) = path_prefix {
                enc.bytes_prefix(path);
            }
        }
        let prefix = enc.build();
        let lower = match after_key {
            Some(k) if !k.starts_with(&prefix) => return Err(IndexError::CursorMismatch),
            Some(k) => Bound::Excluded(k),
            None => Bound::Included(prefix.as_slice()),
        };
        let (mut rows, mut cost, mut more) = (Vec::new(), ScanCost::default(), false);
        for entry in self.willow_3d.range((lower, Bound::Unbounded)).map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let kb = k.value();
            if !kb.starts_with(&prefix) {
                break;
            }
            let decoded = decode_willow_3d_entry(kb, v.value())?;
            if let Some(path) = path_prefix && !decoded.path.starts_with(path) {
                if subspace_id.is_some() { break; }
                continue;
            }
            cost.scanned_rows += 1;
            cost.scanned_bytes += kb.len() as u64;
            if rows.len() == limit {
                more = true;
                break;
            }
            rows.push((kb.to_vec(), decoded));
        }
        Ok((rows, more, cost))
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_bounded_range<V: redb::Value, T>(
    table: &ReadOnlyTable<&'static [u8], V>,
    prefix: &[u8],
    start: &[u8],
    empty_range: bool,
    after_key: Option<&[u8]>,
    limit: usize,
    decode: fn(&[u8], V::SelfType<'_>) -> Result<T, IndexError>,
    in_bounds: impl Fn(&T) -> bool,
) -> Result<(Vec<(Vec<u8>, T)>, bool, ScanCost), IndexError> {
    if limit == 0 {
        return Err(IndexError::LimitOutOfRange(limit));
    }
    if empty_range {
        return Ok((Vec::new(), false, ScanCost::default()));
    }
    let lower = match after_key {
        Some(k) if !k.starts_with(prefix) => return Err(IndexError::CursorMismatch),
        Some(k) => Bound::Excluded(k),
        None => Bound::Included(start),
    };
    let (mut rows, mut cost, mut more) = (Vec::new(), ScanCost::default(), false);
    for entry in table.range((lower, Bound::Unbounded)).map_err(storage)? {
        let (k, v) = entry.map_err(storage)?;
        let kb = k.value();
        if !kb.starts_with(prefix) {
            break;
        }
        let decoded = decode(kb, v.value())?;
        if !in_bounds(&decoded) {
            break;
        }
        cost.scanned_rows += 1;
        cost.scanned_bytes += kb.len() as u64;
        if rows.len() == limit {
            more = true;
            break;
        }
        rows.push((kb.to_vec(), decoded));
    }
    Ok((rows, more, cost))
}

/// A redb-backed SPO/POS/OSP index over graph assertions.
#[derive(Debug)]
pub struct GraphIndex {
    db: Database,
}

impl GraphIndex {
    /// Opens or creates the index file. A new file has no tables until
    /// [`GraphIndex::rebuild`] runs, so it reports unavailable.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn open(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        Ok(Self {
            db: Database::create(path).map_err(storage)?,
        })
    }

    /// Reads the index's recorded state without walking its rows.
    ///
    /// The returned digest is the anchor used by query cursors. Call
    /// [`GraphIndex::verify`] at trust boundaries that need to validate
    /// every materialized row against that metadata.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`] or
    /// [`IndexError::Storage`].
    pub fn state(&self) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let (state, _) = Self::meta(&txn)?;
        Ok(state)
    }

    /// Reads the monotonic index commit epoch.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn epoch(&self) -> Result<u64, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let (_, epoch) = Self::meta(&txn)?;
        Ok(epoch)
    }

    /// Reads a single graph's frontier entry (`count`, `digest`, `graph_epoch`).
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn per_graph_frontier(&self, graph: &[u8; 32]) -> Result<Option<GraphFrontier>, IndexError> {
        let session = self.open_read_session()?;
        session.per_graph_frontier(graph)
    }

    /// Opens a snapshot-isolated read session holding a single `redb::ReadTransaction`.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`] or [`IndexError::Storage`].
    pub fn open_read_session(&self) -> Result<GraphReadSession<'_>, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let (state, epoch) = Self::meta(&txn)?;
        let spo = Self::open_read(&txn, SPO, Order::Spo.name())?;
        let pos = Self::open_read(&txn, POS, Order::Pos.name())?;
        let osp = Self::open_read(&txn, OSP, Order::Osp.name())?;
        let assertions = Self::open_read_kv(&txn, GRAPH_ASSERTIONS, "graph_assertions")?;
        let retractions = Self::open_read(&txn, GRAPH_RETRACTION_TABLE, "graph_retractions")?;
        let frontiers = Self::open_read_kv(&txn, GRAPH_FRONTIERS, "graph_frontiers")?;
        let type_time = Self::open_read_kv(&txn, GRAPH_TYPE_TIME, "graph_type_time")?;
        let author_seq = Self::open_read(&txn, GRAPH_AUTHOR_SEQ, "graph_author_seq")?;
        let willow_3d = Self::open_read_kv(&txn, GRAPH_WILLOW_3D, "graph_willow_3d")?;
        Ok(GraphReadSession {
            state,
            epoch,
            spo,
            pos,
            osp,
            assertions,
            retractions,
            frontiers,
            type_time,
            author_seq,
            willow_3d,
            _txn: txn,
            _marker: PhantomData,
        })
    }

    /// Replaces the whole index with `assertions`, in one transaction.
    /// Duplicate assertions are indexed once.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn rebuild(
        &self,
        assertions: impl IntoIterator<Item = IndexedTriple>,
    ) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_write().map_err(storage)?;
        for order in Order::ALL {
            txn.delete_table(order.table()).map_err(storage)?;
        }
        txn.delete_table(META).map_err(storage)?;
        txn.delete_table(GRAPH_ASSERTIONS).map_err(storage)?;
        txn.delete_table(GRAPH_RETRACTION_TABLE).map_err(storage)?;
        txn.delete_table(GRAPH_FRONTIERS).map_err(storage)?;
        txn.delete_table(GRAPH_TYPE_TIME).map_err(storage)?;
        txn.delete_table(GRAPH_AUTHOR_SEQ).map_err(storage)?;
        txn.delete_table(GRAPH_WILLOW_3D).map_err(storage)?;
        txn.delete_table(GRAPH_SECONDARY_REFS).map_err(storage)?;

        // Ensure auxiliary tables exist even when empty.
        let _ = txn.open_table(GRAPH_RETRACTION_TABLE).map_err(storage)?;
        let _ = txn.open_table(GRAPH_TYPE_TIME).map_err(storage)?;
        let _ = txn.open_table(GRAPH_AUTHOR_SEQ).map_err(storage)?;
        let _ = txn.open_table(GRAPH_WILLOW_3D).map_err(storage)?;
        let _ = txn.open_table(GRAPH_SECONDARY_REFS).map_err(storage)?;

        let mut state = IndexState {
            count: 0,
            digest: [0; 32],
        };
        Self::write_rows(&txn, assertions, &mut state, 1)?;
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Adds assertions to an available index, in one transaction.
    /// Assertions already present or previously retracted are skipped.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`] or [`IndexError::UnsupportedSchema`]
    /// when the index has not been built, and [`IndexError::Storage`].
    pub fn append(
        &self,
        assertions: impl IntoIterator<Item = IndexedTriple>,
    ) -> Result<IndexState, IndexError> {
        let batch = IndexBatch {
            assertions: assertions.into_iter().collect(),
            ..IndexBatch::default()
        };
        let committed = self.commit_batch(batch, IndexDurability::Immediate)?;
        Ok(committed.state)
    }

    /// Retracts target assertions, removing them from active tables and recording tombstones.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn retract(
        &self,
        retractions: impl IntoIterator<Item = RetractionRequest>,
    ) -> Result<IndexCommitResult, IndexError> {
        let batch = IndexBatch {
            retractions: retractions.into_iter().collect(),
            ..IndexBatch::default()
        };
        self.commit_batch(batch, IndexDurability::Immediate)
    }

    /// Commits a mixed batch of retractions, assertions, and secondary covering entries atomically.
    ///
    /// Retractions are applied first and recorded in `GRAPH_RETRACTION_TABLE` so retracted
    /// `(graph, record, index)` assertions are never resurrected by subsequent or same-batch replays.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`], or [`IndexError::Storage`].
    pub fn commit_batch(
        &self,
        batch: IndexBatch,
        durability: IndexDurability,
    ) -> Result<IndexCommitResult, IndexError> {
        {
            let read = self.db.begin_read().map_err(storage)?;
            Self::meta(&read)?;
        }
        let mut txn = self.db.begin_write().map_err(storage)?;
        txn.set_durability(durability.as_redb()).map_err(storage)?;
        let (mut state, prev_epoch) = {
            let meta = txn.open_table(META).map_err(storage)?;
            (Self::state_from(&meta)?, Self::epoch_from(&meta)?)
        };

        let mut applied = Vec::new();
        let mut retracted = Vec::new();
        let mut changed = false;

        {
            let mut spo = txn.open_table(SPO).map_err(storage)?;
            let mut pos = txn.open_table(POS).map_err(storage)?;
            let mut osp = txn.open_table(OSP).map_err(storage)?;
            let mut assertions = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
            let mut retractions = txn.open_table(GRAPH_RETRACTION_TABLE).map_err(storage)?;
            let mut frontiers = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;
            let mut type_time = txn.open_table(GRAPH_TYPE_TIME).map_err(storage)?;
            let mut author_seq = txn.open_table(GRAPH_AUTHOR_SEQ).map_err(storage)?;
            let mut willow_3d = txn.open_table(GRAPH_WILLOW_3D).map_err(storage)?;
            let mut sec_refs = txn.open_table(GRAPH_SECONDARY_REFS).map_err(storage)?;

            for req in batch.retractions {
                let rkey = retraction_key(&req);
                if retractions
                    .insert(rkey.as_slice(), ())
                    .map_err(storage)?
                    .is_none()
                {
                    changed = true;
                }
                let aid = assertion_id_key(&req.graph, req.target);
                let removed_terms = assertions
                    .remove(aid.as_slice())
                    .map_err(storage)?
                    .map(|v| decode_assertion_terms(v.value(), "graph_assertions"))
                    .transpose()?;
                if let Some((subject, predicate, object)) = removed_terms {
                    let triple = IndexedTriple {
                        key: req.target,
                        graph: req.graph,
                        subject,
                        predicate,
                        object,
                    };
                    let _ = spo.remove(row_key(&triple, Order::Spo).as_slice()).map_err(storage)?;
                    let _ = pos.remove(row_key(&triple, Order::Pos).as_slice()).map_err(storage)?;
                    let _ = osp.remove(row_key(&triple, Order::Osp).as_slice()).map_err(storage)?;
                    let digest = row_digest(&triple);
                    state.count = state.count.saturating_sub(1);
                    xor_into(&mut state.digest, &digest);

                    let mut gf = frontiers
                        .get(req.graph.as_slice())
                        .map_err(storage)?
                        .map(|v| decode_frontier(v.value()))
                        .transpose()?
                        .unwrap_or_default();
                    gf.count = gf.count.saturating_sub(1);
                    xor_into(&mut gf.digest, &digest);
                    gf.graph_epoch += 1;
                    frontiers
                        .insert(req.graph.as_slice(), encode_frontier(&gf).as_slice())
                        .map_err(storage)?;
                    retracted.push(triple);
                    changed = true;
                }
                if let Some(sec_val) = sec_refs.remove(aid.as_slice()).map_err(storage)? {
                    for (tag, raw_key) in decode_sec_refs(sec_val.value())? {
                        match tag {
                            SEC_TAG_TYPE_TIME => {
                                let _ = type_time.remove(raw_key.as_slice()).map_err(storage)?;
                            }
                            SEC_TAG_AUTHOR_SEQ => {
                                let _ = author_seq.remove(raw_key.as_slice()).map_err(storage)?;
                            }
                            SEC_TAG_WILLOW_3D => {
                                let _ = willow_3d.remove(raw_key.as_slice()).map_err(storage)?;
                            }
                            _ => return Err(corrupt("graph_secondary_refs", "unknown table tag")),
                        }
                    }
                    changed = true;
                }
            }

            for t in batch.assertions {
                if Self::is_retracted_in_table(&retractions, &t.graph, t.key)? {
                    continue;
                }
                let aid = assertion_id_key(&t.graph, t.key);
                if assertions.get(aid.as_slice()).map_err(storage)?.is_some() {
                    continue;
                }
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
                assertions
                    .insert(aid.as_slice(), encode_assertion_terms(&t).as_slice())
                    .map_err(storage)?;

                let digest = row_digest(&t);
                state.count += 1;
                xor_into(&mut state.digest, &digest);
                let mut gf = frontiers
                    .get(t.graph.as_slice())
                    .map_err(storage)?
                    .map(|v| decode_frontier(v.value()))
                    .transpose()?
                    .unwrap_or_default();
                gf.count += 1;
                xor_into(&mut gf.digest, &digest);
                gf.graph_epoch += 1;
                frontiers
                    .insert(t.graph.as_slice(), encode_frontier(&gf).as_slice())
                    .map_err(storage)?;
                applied.push(t);
                changed = true;
            }

            for e in batch.type_time {
                if Self::is_retracted_in_table(&retractions, &e.graph, e.key)? {
                    continue;
                }
                let raw_key = type_time_key(&e);
                type_time
                    .insert(raw_key.as_slice(), e.summary_bytes.as_slice())
                    .map_err(storage)?;
                Self::record_sec_ref(&mut sec_refs, &e.graph, e.key, SEC_TAG_TYPE_TIME, raw_key)?;
                changed = true;
            }

            for e in batch.author_seq {
                if Self::is_retracted_in_table(&retractions, &e.graph, e.key)? {
                    continue;
                }
                let raw_key = author_seq_key(&e);
                author_seq
                    .insert(raw_key.as_slice(), ())
                    .map_err(storage)?;
                Self::record_sec_ref(&mut sec_refs, &e.graph, e.key, SEC_TAG_AUTHOR_SEQ, raw_key)?;
                changed = true;
            }

            for e in batch.willow_3d {
                if Self::is_retracted_in_table(&retractions, &e.namespace_id, e.key)? {
                    continue;
                }
                let raw_key = willow_3d_key(&e);
                willow_3d
                    .insert(raw_key.as_slice(), e.metadata_bytes.as_slice())
                    .map_err(storage)?;
                Self::record_sec_ref(
                    &mut sec_refs,
                    &e.namespace_id,
                    e.key,
                    SEC_TAG_WILLOW_3D,
                    raw_key,
                )?;
                changed = true;
            }
        }

        let new_epoch = if changed { prev_epoch + 1 } else { prev_epoch };
        {
            let mut meta = txn.open_table(META).map_err(storage)?;
            meta.insert(META_SCHEMA, INDEX_SCHEMA.to_be_bytes().as_slice())
                .map_err(storage)?;
            meta.insert(META_COUNT, state.count.to_be_bytes().as_slice())
                .map_err(storage)?;
            meta.insert(META_DIGEST, state.digest.as_slice())
                .map_err(storage)?;
            meta.insert(META_EPOCH, new_epoch.to_be_bytes().as_slice())
                .map_err(storage)?;
        }
        txn.commit().map_err(storage)?;

        Ok(IndexCommitResult {
            prev_epoch,
            new_epoch,
            state,
            applied,
            retracted,
        })
    }

    /// Forces all prior [`IndexDurability::Eventual`] commits to durable disk storage.
    ///
    /// # Errors
    ///
    /// [`IndexError::Storage`].
    pub fn flush_durable(&self) -> Result<(), IndexError> {
        let mut txn = self.db.begin_write().map_err(storage)?;
        txn.set_durability(Durability::Immediate)
            .map_err(storage)?;
        txn.commit().map_err(storage)?;
        Ok(())
    }

    fn record_sec_ref(
        sec_refs: &mut redb::Table<'_, &'static [u8], &'static [u8]>,
        graph: &[u8; 32],
        key: AssertionKey,
        tag: u8,
        raw_key: Vec<u8>,
    ) -> Result<(), IndexError> {
        let aid = assertion_id_key(graph, key);
        let mut existing = match sec_refs.get(aid.as_slice()).map_err(storage)? {
            Some(v) => decode_sec_refs(v.value())?,
            None => Vec::new(),
        };
        let entry = (tag, raw_key);
        if !existing.contains(&entry) {
            existing.push(entry);
            sec_refs
                .insert(aid.as_slice(), encode_sec_refs(&existing).as_slice())
                .map_err(storage)?;
        }
        Ok(())
    }

    fn is_retracted_in_table<T: ReadableTable<&'static [u8], ()>>(
        retractions: &T,
        graph: &[u8; 32],
        key: AssertionKey,
    ) -> Result<bool, IndexError> {
        let prefix = retraction_prefix(graph, key);
        let mut iter = retractions
            .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
            .map_err(storage)?;
        match iter.next().transpose().map_err(storage)? {
            Some((k, _)) => Ok(k.value().starts_with(&prefix)),
            None => Ok(false),
        }
    }

    fn write_rows(
        txn: &WriteTransaction,
        assertions: impl IntoIterator<Item = IndexedTriple>,
        state: &mut IndexState,
        epoch: u64,
    ) -> Result<(), IndexError> {
        let mut spo = txn.open_table(SPO).map_err(storage)?;
        let mut pos = txn.open_table(POS).map_err(storage)?;
        let mut osp = txn.open_table(OSP).map_err(storage)?;
        let mut assertion_ids = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
        let mut frontiers = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;
        for t in assertions {
            let aid = assertion_id_key(&t.graph, t.key);
            if assertion_ids.get(aid.as_slice()).map_err(storage)?.is_some() {
                continue;
            }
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
            assertion_ids
                .insert(aid.as_slice(), encode_assertion_terms(&t).as_slice())
                .map_err(storage)?;
            let digest = row_digest(&t);
            state.count += 1;
            xor_into(&mut state.digest, &digest);
            let mut gf = frontiers
                .get(t.graph.as_slice())
                .map_err(storage)?
                .map(|v| decode_frontier(v.value()))
                .transpose()?
                .unwrap_or_default();
            gf.count += 1;
            xor_into(&mut gf.digest, &digest);
            gf.graph_epoch += 1;
            frontiers
                .insert(t.graph.as_slice(), encode_frontier(&gf).as_slice())
                .map_err(storage)?;
        }
        let mut meta = txn.open_table(META).map_err(storage)?;
        meta.insert(META_SCHEMA, INDEX_SCHEMA.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_COUNT, state.count.to_be_bytes().as_slice())
            .map_err(storage)?;
        meta.insert(META_DIGEST, state.digest.as_slice())
            .map_err(storage)?;
        meta.insert(META_EPOCH, epoch.to_be_bytes().as_slice())
            .map_err(storage)?;
        Ok(())
    }

    fn open_read(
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

    fn open_read_kv(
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

    /// The recorded state and epoch, after checking that every table exists and the
    /// schema is known.
    fn meta(txn: &ReadTransaction) -> Result<(IndexState, u64), IndexError> {
        let meta = match txn.open_table(META) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => {
                return Err(IndexError::Unavailable("meta"));
            }
            Err(err) => return Err(storage(err)),
        };
        let state = Self::state_from(&meta)?;
        let epoch = Self::epoch_from(&meta)?;
        for order in Order::ALL {
            Self::open_read(txn, order.table(), order.name())?;
        }
        Self::open_read_kv(txn, GRAPH_ASSERTIONS, "graph_assertions")?;
        Self::open_read(txn, GRAPH_RETRACTION_TABLE, "graph_retractions")?;
        Self::open_read_kv(txn, GRAPH_FRONTIERS, "graph_frontiers")?;
        Self::open_read_kv(txn, GRAPH_TYPE_TIME, "graph_type_time")?;
        Self::open_read(txn, GRAPH_AUTHOR_SEQ, "graph_author_seq")?;
        Self::open_read_kv(txn, GRAPH_WILLOW_3D, "graph_willow_3d")?;
        Self::open_read_kv(txn, GRAPH_SECONDARY_REFS, "graph_secondary_refs")?;
        Ok((state, epoch))
    }

    /// The schema-checked count and digest from a meta table, read-only
    /// or inside a write transaction.
    fn state_from<T: ReadableTable<&'static str, &'static [u8]>>(
        meta: &T,
    ) -> Result<IndexState, IndexError> {
        let read = |key: &'static str| -> Result<Vec<u8>, IndexError> {
            meta.get(key)
                .map_err(storage)?
                .map(|v| v.value().to_vec())
                .ok_or(IndexError::Unavailable(key))
        };
        let schema = <[u8; 8]>::try_from(read(META_SCHEMA)?)
            .map_err(|_| corrupt("meta", "schema is not 8 bytes"))?;
        let schema = u64::from_be_bytes(schema);
        if schema != INDEX_SCHEMA {
            return Err(IndexError::UnsupportedSchema(schema));
        }
        let count = <[u8; 8]>::try_from(read(META_COUNT)?)
            .map_err(|_| corrupt("meta", "count is not 8 bytes"))?;
        let digest = <[u8; 32]>::try_from(read(META_DIGEST)?)
            .map_err(|_| corrupt("meta", "digest is not 32 bytes"))?;
        Ok(IndexState {
            count: u64::from_be_bytes(count),
            digest,
        })
    }

    fn epoch_from<T: ReadableTable<&'static str, &'static [u8]>>(meta: &T) -> Result<u64, IndexError> {
        let raw = meta
            .get(META_EPOCH)
            .map_err(storage)?
            .map(|v| v.value().to_vec())
            .ok_or(IndexError::Unavailable(META_EPOCH))?;
        let bytes =
            <[u8; 8]>::try_from(raw).map_err(|_| corrupt("meta", "epoch is not 8 bytes"))?;
        Ok(u64::from_be_bytes(bytes))
    }

    /// Reads one page of `pattern`, after `after` if given, of at most
    /// `limit` rows, from a single read snapshot.
    ///
    /// # Errors
    ///
    /// [`IndexError::LimitOutOfRange`], [`IndexError::CursorMismatch`],
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`] for a row that does not decode or does not
    /// match its prefix, and [`IndexError::Storage`].
    pub fn scan(
        &self,
        pattern: &Pattern,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<ScanPage, IndexError> {
        if limit == 0 || limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit));
        }
        let (order, prefix) = plan(pattern);
        let last = after
            .map(|c| resume(c, order, pattern, &prefix))
            .transpose()?;
        let session = self.open_read_session()?;
        let lower = last
            .as_deref()
            .map_or(Bound::Included(prefix.as_slice()), Bound::Excluded);
        let (pairs, more, cost) = session.seek_after(order, &prefix, lower, limit)?;
        let last_key = pairs.last().map(|(k, _)| k.clone());
        let rows = pairs.into_iter().map(|(_, row)| row).collect();
        let next = match (more, last_key) {
            (true, Some(last)) => Some(continuation(order, pattern, &last)),
            _ => None,
        };
        Ok(ScanPage {
            order,
            rows,
            next,
            cost,
        })
    }

    /// Checks that every table holds exactly the recorded set: each row
    /// decodes, each table's count and set digest equal the meta rows,
    /// per-graph frontiers match active assertions, and no retracted assertion
    /// remains active.
    ///
    /// # Errors
    ///
    /// [`IndexError::Unavailable`], [`IndexError::UnsupportedSchema`],
    /// [`IndexError::Corrupt`] and [`IndexError::Storage`].
    pub fn verify(&self) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let (state, _) = Self::meta(&txn)?;
        for order in Order::ALL {
            let table = Self::open_read(&txn, order.table(), order.name())?;
            let mut found = IndexState {
                count: 0,
                digest: [0; 32],
            };
            for entry in table.iter().map_err(storage)? {
                let (key, _) = entry.map_err(storage)?;
                let row = decode_row(key.value(), order)?;
                if row_key(&row, order) != key.value() {
                    return Err(corrupt(order.name(), "key is not in canonical form"));
                }
                found.count += 1;
                xor_into(&mut found.digest, &row_digest(&row));
            }
            if found.count != state.count {
                return Err(corrupt(order.name(), "row count differs from meta"));
            }
            if found.digest != state.digest {
                return Err(corrupt(order.name(), "row set differs from meta"));
            }
        }

        let spo = Self::open_read(&txn, SPO, Order::Spo.name())?;
        let assertions = Self::open_read_kv(&txn, GRAPH_ASSERTIONS, "graph_assertions")?;
        let retractions = Self::open_read(&txn, GRAPH_RETRACTION_TABLE, "graph_retractions")?;
        let frontiers = Self::open_read_kv(&txn, GRAPH_FRONTIERS, "graph_frontiers")?;

        let mut assertion_count = 0_u64;
        let mut assertion_digest = [0_u8; 32];
        for entry in assertions.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let (graph, key) = decode_assertion_id_key(k.value(), "graph_assertions")?;
            if assertion_id_key(&graph, key) != k.value() {
                return Err(corrupt("graph_assertions", "key is not canonical"));
            }
            if Self::is_retracted_in_table(&retractions, &graph, key)? {
                return Err(corrupt(
                    "graph_assertions",
                    "retracted assertion still present",
                ));
            }
            let (subject, predicate, object) =
                decode_assertion_terms(v.value(), "graph_assertions")?;
            let triple = IndexedTriple {
                key,
                graph,
                subject,
                predicate,
                object,
            };
            if spo
                .get(row_key(&triple, Order::Spo).as_slice())
                .map_err(storage)?
                .is_none()
            {
                return Err(corrupt("graph_assertions", "missing matching spo row"));
            }
            assertion_count += 1;
            xor_into(&mut assertion_digest, &row_digest(&triple));
        }
        if assertion_count != state.count || assertion_digest != state.digest {
            return Err(corrupt("graph_assertions", "assertion set differs from meta"));
        }

        let mut f_count = 0_u64;
        let mut f_digest = [0_u8; 32];
        for entry in frontiers.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            if k.value().len() != 32 {
                return Err(corrupt("graph_frontiers", "graph key is not 32 bytes"));
            }
            let gf = decode_frontier(v.value())?;
            f_count = f_count.saturating_add(gf.count);
            xor_into(&mut f_digest, &gf.digest);
        }
        if f_count != state.count || f_digest != state.digest {
            return Err(corrupt(
                "graph_frontiers",
                "per-graph frontiers differ from meta",
            ));
        }

        for entry in retractions.iter().map_err(storage)? {
            let (k, _) = entry.map_err(storage)?;
            let req = decode_retraction_key(k.value())?;
            if retraction_key(&req) != k.value() {
                return Err(corrupt("graph_retractions", "key is not canonical"));
            }
        }
        let type_time = Self::open_read_kv(&txn, GRAPH_TYPE_TIME, "graph_type_time")?;
        for entry in type_time.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let parsed = decode_type_time_entry(k.value(), v.value())?;
            if type_time_key(&parsed) != k.value() {
                return Err(corrupt("graph_type_time", "key is not canonical"));
            }
        }
        let author_seq = Self::open_read(&txn, GRAPH_AUTHOR_SEQ, "graph_author_seq")?;
        for entry in author_seq.iter().map_err(storage)? {
            let (k, _) = entry.map_err(storage)?;
            let parsed = decode_author_seq_entry(k.value())?;
            if author_seq_key(&parsed) != k.value() {
                return Err(corrupt("graph_author_seq", "key is not canonical"));
            }
        }
        let willow_3d = Self::open_read_kv(&txn, GRAPH_WILLOW_3D, "graph_willow_3d")?;
        for entry in willow_3d.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let parsed = decode_willow_3d_entry(k.value(), v.value())?;
            if willow_3d_key(&parsed) != k.value() {
                return Err(corrupt("graph_willow_3d", "key is not canonical"));
            }
        }
        let sec_refs = Self::open_read_kv(&txn, GRAPH_SECONDARY_REFS, "graph_secondary_refs")?;
        for entry in sec_refs.iter().map_err(storage)? {
            let (k, v) = entry.map_err(storage)?;
            let _ = decode_assertion_id_key(k.value(), "graph_secondary_refs")?;
            let _ = decode_sec_refs(v.value())?;
        }
        Ok(state)
    }
}
