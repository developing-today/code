//! Public constants, entry types, query types, scan pages, and error types for
//! [`super::GraphIndex`].

use std::fmt;

use redb::{Durability, TableDefinition};

use super::{OSP, POS, SPO};

/// Version of this index's key layout, table set, and meta rows.
pub const INDEX_SCHEMA: u64 = 2;

/// Largest page a scan may ask for (the design's initial row ceiling).
pub const ROW_CEILING: usize = 1_000;

/// Maximum byte length of a `graph_type_time` `type_tag`.
pub const MAX_TYPE_TAG_BYTES: usize = 4 * 1024;

/// Maximum byte length of a `graph_type_time` `subject_id` or `summary_bytes`.
pub const MAX_SUMMARY_BYTES: usize = 64 * 1024;

/// Maximum byte length of a `graph_willow_3d` `path`.
pub const MAX_WILLOW_PATH_BYTES: usize = 4 * 1024;

/// Fixed encoded byte length of a `graph_willow_3d` value:
/// `payload_digest[32] || payload_len_be[8] || auth_ref[32]`.
pub const WILLOW_VALUE_BYTES: usize = 72;

/// One of the three stored primary triple orders.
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

    pub(super) const fn table(self) -> TableDefinition<'static, &'static [u8], ()> {
        match self {
            Self::Spo => SPO,
            Self::Pos => POS,
            Self::Osp => OSP,
        }
    }

    pub(super) const fn tag(self) -> i64 {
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

/// One assertion as the primary triple index stores it.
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

/// Covering secondary index entry stored in `graph_type_time`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypeTimeEntry {
    /// The logical graph.
    pub graph: [u8; 32],
    /// Type tag bytes (e.g. canonical type IRI/identifier, `<= MAX_TYPE_TAG_BYTES`).
    pub type_tag: Vec<u8>,
    /// Creation timestamp or monotonic sequence number (full `u64` domain).
    pub created_or_seq: u64,
    /// Canonical subject identifier bytes (`<= MAX_SUMMARY_BYTES`).
    pub subject_id: Vec<u8>,
    /// Producing assertion `(record, index)`.
    pub key: AssertionKey,
    /// Projected summary bytes (e.g. canonical CBOR; `<= MAX_SUMMARY_BYTES`, empty allowed).
    pub summary_bytes: Vec<u8>,
}

/// Writer-set secondary index entry stored in `graph_author_seq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AuthorSeqEntry {
    /// The logical graph.
    pub graph: [u8; 32],
    /// Author's 32-byte verifying key.
    pub author_pk: [u8; 32],
    /// Per-author monotonic sequence number (full `u64` domain).
    pub seq: u64,
    /// Producing assertion `(record, index)`.
    pub key: AssertionKey,
}

/// 3D coordinate index entry stored in `graph_willow_3d`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WillowEntry {
    /// Willow namespace ID (logical graph / space address).
    pub namespace_id: [u8; 32],
    /// Willow subspace ID (author verifying key).
    pub subspace_id: [u8; 32],
    /// Canonical Willow path bytes (`<= MAX_WILLOW_PATH_BYTES`).
    pub path: Vec<u8>,
    /// Willow entry timestamp (full `u64` domain).
    pub timestamp: u64,
    /// Signed record envelope ID digest.
    pub record: [u8; 32],
    /// Payload content digest.
    pub payload_digest: [u8; 32],
    /// Payload byte length.
    pub payload_len: u64,
    /// Authorizing grant/capability reference digest (`[0; 32]` if none).
    pub auth_ref: [u8; 32],
}

/// Incremental tombstone entry stored in `graph_retractions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RetractionEntry {
    /// Logical graph (or Willow `namespace_id`) containing the retracted target.
    pub graph: [u8; 32],
    /// Envelope ID digest of the retracted record.
    pub target_record: [u8; 32],
    /// Specific assertion index (`Some(idx)`), or `None` for whole-record retraction.
    pub target_index: Option<u32>,
    /// Envelope ID digest of the signed retraction/supersession/deletion record.
    pub retraction_record: [u8; 32],
}

impl RetractionEntry {
    /// Retracts one specific assertion `(target.record, target.index)` in `graph`.
    #[must_use]
    pub const fn assertion(
        graph: [u8; 32],
        target: AssertionKey,
        retraction_record: [u8; 32],
    ) -> Self {
        Self {
            graph,
            target_record: target.record,
            target_index: Some(target.index),
            retraction_record,
        }
    }

    /// Retracts every assertion and `graph_willow_3d` entry of `target_record` in `graph`.
    #[must_use]
    pub const fn whole_record(
        graph: [u8; 32],
        target_record: [u8; 32],
        retraction_record: [u8; 32],
    ) -> Self {
        Self {
            graph,
            target_record,
            target_index: None,
            retraction_record,
        }
    }
}

/// Atomic write bundle for [`super::GraphIndex::rebuild_all`] and
/// [`super::GraphIndex::append_batch`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexBatch {
    /// Primary triple assertions.
    pub triples: Vec<IndexedTriple>,
    /// Covering `graph_type_time` entries.
    pub type_time: Vec<TypeTimeEntry>,
    /// Writer-set `graph_author_seq` entries.
    pub author_seq: Vec<AuthorSeqEntry>,
    /// Willow 3D coordinate `graph_willow_3d` entries.
    pub willow_3d: Vec<WillowEntry>,
    /// Incremental `graph_retractions` tombstones.
    pub retractions: Vec<RetractionEntry>,
}

/// Counts and order-independent digests written by a rebuild or append.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndexState {
    /// Distinct rows indexed.
    pub count: u64,
    /// Order-independent digest of the indexed set.
    pub digest: [u8; 32],
}

/// Counts and order-independent digests across primary and all four secondary tables.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FullIndexState {
    /// Primary `graph_spo` / `graph_pos` / `graph_osp` state.
    pub triples: IndexState,
    /// `graph_type_time` state.
    pub type_time: IndexState,
    /// `graph_author_seq` state.
    pub author_seq: IndexState,
    /// `graph_willow_3d` state.
    pub willow_3d: IndexState,
    /// `graph_retractions` state.
    pub retractions: IndexState,
}

/// Per-graph live count, XOR digest, and monotonic graph epoch (`graph_frontiers`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GraphFrontier {
    /// Active non-retracted assertions in this graph.
    pub count: u64,
    /// Order-independent XOR digest of active assertions in this graph.
    pub digest: [u8; 32],
    /// Monotonic mutation counter for this graph.
    pub graph_epoch: u64,
}

/// Commit durability mode for [`super::GraphIndex::commit_batch`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IndexDurability {
    /// Flush durably to disk before returning (`redb::Durability::Immediate`).
    #[default]
    Immediate,
    /// Defer fsync until a subsequent immediate commit or [`super::GraphIndex::flush_durable`].
    Eventual,
}

impl IndexDurability {
    pub(super) const fn as_redb(self) -> Durability {
        match self {
            Self::Immediate => Durability::Immediate,
            Self::Eventual => Durability::None,
        }
    }
}

/// Outcome of [`super::GraphIndex::commit_batch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexCommitResult {
    /// Monotonic index epoch before commit.
    pub prev_epoch: u64,
    /// Monotonic index epoch after commit.
    pub new_epoch: u64,
    /// Full index state after commit.
    pub state: FullIndexState,
    /// Newly inserted active assertions.
    pub applied: Vec<IndexedTriple>,
    /// Assertions newly hidden/retracted by this commit's tombstones.
    pub retracted: Vec<IndexedTriple>,
}

/// Scan direction for ordered secondary range queries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScanDirection {
    /// Ascending key order (oldest/lowest first).
    #[default]
    Asc,
    /// Descending key order (newest/highest first).
    Desc,
}

impl ScanDirection {
    pub(super) const fn tag(self) -> i64 {
        match self {
            Self::Asc => 0,
            Self::Desc => 1,
        }
    }
}

/// Options controlling primary triple scans via [`super::GraphIndex::scan_with_options`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ScanOptions {
    /// When `false` (default), retracted assertions are filtered out.
    /// When `true`, raw rows including retracted assertions are returned.
    pub include_retracted: bool,
}

/// What one scan read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanCost {
    /// Index rows read, including lookahead and skipped rows.
    pub scanned_rows: u64,
    /// Index key (and value, for value-carrying tables) bytes read.
    pub scanned_bytes: u64,
}

/// One page of a primary triple scan.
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

/// One bounded page returned by a secondary or retraction index scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondaryScanPage<T> {
    /// Matching rows in deterministic key order.
    pub rows: Vec<T>,
    /// Opaque continuation for the next page; `None` when complete.
    pub next: Option<Continuation>,
    /// Underlying index rows and bytes read.
    pub cost: ScanCost,
}

impl<T> SecondaryScanPage<T> {
    /// Whether the scan has no further rows.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.next.is_none()
    }
}

/// Bounded half-open `[time_start, time_end)` range query over `graph_type_time`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypeTimeQuery {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Exact type tag bytes.
    pub type_tag: Vec<u8>,
    /// Inclusive lower bound on `created_or_seq`, if any.
    pub time_start: Option<u64>,
    /// Exclusive upper bound on `created_or_seq`, if any.
    pub time_end: Option<u64>,
    /// Ordering direction (`Asc` default; `Desc` for newest-first feeds).
    pub direction: ScanDirection,
    /// Whether to include retracted assertions (`false` = live-filtered default).
    pub include_retracted: bool,
}

/// Bounded half-open `[seq_start, seq_end)` range query over `graph_author_seq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuthorSeqQuery {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Author's 32-byte verifying key.
    pub author_pk: [u8; 32],
    /// Inclusive lower bound on `seq`, if any.
    pub seq_start: Option<u64>,
    /// Exclusive upper bound on `seq`, if any.
    pub seq_end: Option<u64>,
    /// Ordering direction (`Asc` default).
    pub direction: ScanDirection,
    /// Whether to include retracted assertions (`false` = live-filtered default).
    pub include_retracted: bool,
}

/// Bounded 3D Area query over `graph_willow_3d` (half-open `[time_start, time_end)`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Willow3dQuery {
    /// Fixed Willow namespace ID.
    pub namespace_id: [u8; 32],
    /// Specific subspace (`Some(pk)`), or `None` for any subspace.
    pub subspace_id: Option<[u8; 32]>,
    /// Path byte prefix (or exact path when `exact_path == true`).
    pub path_prefix: Vec<u8>,
    /// When `true`, matches only `entry.path == path_prefix`; when `false`, matches `starts_with`.
    pub exact_path: bool,
    /// Inclusive lower bound on `timestamp`, if any.
    pub time_start: Option<u64>,
    /// Exclusive upper bound on `timestamp`, if any.
    pub time_end: Option<u64>,
    /// Whether to include whole-record retracted entries (`false` = live-filtered default).
    pub include_retracted: bool,
}

/// Narrowing filter for [`RetractionQuery`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RetractionFilter {
    /// All retractions in `graph`.
    #[default]
    All,
    /// All retractions targeting `target_record` (both whole-record and per-assertion).
    Record([u8; 32]),
    /// Only whole-record retractions targeting `target_record`.
    WholeRecord([u8; 32]),
    /// Only retractions targeting one specific assertion `(record, index)`.
    Assertion(AssertionKey),
}

/// Bounded query over `graph_retractions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RetractionQuery {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Narrowing scope within `graph`.
    pub filter: RetractionFilter,
}

/// An opaque position inside one scan.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Continuation(pub(super) Vec<u8>);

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
    /// The continuation does not belong to this scan, query, or schema.
    CursorMismatch,
    /// The page size is zero or above [`ROW_CEILING`].
    LimitOutOfRange(usize),
    /// The query specifies inverted range bounds (`start > end`).
    InvalidRange,
    /// An input field exceeded its configured byte cap.
    ValueTooLarge {
        /// Which field exceeded its cap.
        field: &'static str,
        /// Actual byte length supplied.
        len: usize,
        /// Maximum permitted byte length.
        max: usize,
    },
    /// An insert collided with an existing key carrying different value bytes.
    Conflict {
        /// The table where the value conflict occurred.
        table: &'static str,
        /// Description of the conflict.
        problem: &'static str,
    },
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
            Self::InvalidRange => "invalid_range",
            Self::ValueTooLarge { .. } => "value_too_large",
            Self::Conflict { .. } => "index_conflict",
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
            Self::InvalidRange => f.write_str("query range lower bound exceeds upper bound"),
            Self::ValueTooLarge { field, len, max } => {
                write!(f, "graph index {field} length {len} exceeds maximum {max}")
            }
            Self::Conflict { table, problem } => {
                write!(f, "graph index {table} conflict: {problem}")
            }
        }
    }
}

impl std::error::Error for IndexError {}

pub(super) fn storage(err: impl fmt::Display) -> IndexError {
    IndexError::Storage(err.to_string())
}

pub(super) const fn corrupt(table: &'static str, problem: &'static str) -> IndexError {
    IndexError::Corrupt { table, problem }
}

pub(super) const fn check_limit(limit: usize) -> Result<(), IndexError> {
    if limit == 0 || limit > ROW_CEILING {
        return Err(IndexError::LimitOutOfRange(limit));
    }
    Ok(())
}

pub(super) const fn check_range(start: Option<u64>, end: Option<u64>) -> Result<(), IndexError> {
    if let (Some(lo), Some(hi)) = (start, end)
        && lo > hi
    {
        return Err(IndexError::InvalidRange);
    }
    Ok(())
}

pub(super) const fn validate_type_time(entry: &TypeTimeEntry) -> Result<(), IndexError> {
    if entry.type_tag.len() > MAX_TYPE_TAG_BYTES {
        return Err(IndexError::ValueTooLarge {
            field: "type_tag",
            len: entry.type_tag.len(),
            max: MAX_TYPE_TAG_BYTES,
        });
    }
    if entry.subject_id.len() > MAX_SUMMARY_BYTES {
        return Err(IndexError::ValueTooLarge {
            field: "subject_id",
            len: entry.subject_id.len(),
            max: MAX_SUMMARY_BYTES,
        });
    }
    if entry.summary_bytes.len() > MAX_SUMMARY_BYTES {
        return Err(IndexError::ValueTooLarge {
            field: "summary_bytes",
            len: entry.summary_bytes.len(),
            max: MAX_SUMMARY_BYTES,
        });
    }
    Ok(())
}

pub(super) const fn validate_willow(entry: &WillowEntry) -> Result<(), IndexError> {
    if entry.path.len() > MAX_WILLOW_PATH_BYTES {
        return Err(IndexError::ValueTooLarge {
            field: "willow_path",
            len: entry.path.len(),
            max: MAX_WILLOW_PATH_BYTES,
        });
    }
    Ok(())
}
