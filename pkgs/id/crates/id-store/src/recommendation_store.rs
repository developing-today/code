//! Persistent recommendation snapshots with before/after comparison.
//!
//! Slice C9140-02, issue #10189; parent #9140; design
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md`,
//! section "#9140 recommendation objects/history", statements
//! S6.8–S6.12 and S6.16–S6.17, and the "API invariants, errors and
//! budgets" section.
//!
//! [`RecommendationStore`] keeps the signed objects of slice C9140-01
//! ([`crate::recommendation_object`]) in a [`RecordBackend`]: a keyed
//! record store with conditional writes, which any engine can
//! implement. [`MemoryBackend`] is the in-memory adapter the contract
//! tests run against.
//!
//! # What is stored
//!
//! - A parent snapshot is stored once, under its tenant and its
//!   `SnapshotId`, as the canonical bytes of its signed envelope.
//! - Each page is stored under its parent's `SnapshotId` plus its
//!   position, as its own signed envelope. A page is admitted only
//!   while its parent is stored, so the page `EnvelopeId` never enters
//!   the parent and no page is stored without one.
//! - Legal holds, before/after comparisons and idempotency receipts
//!   are small records beside them.
//! - Search-history records live under their own key space and
//!   retention, so deleting either side never touches the other.
//!
//! Every record is canonical CBOR carrying the schema
//! [`RECORD_SCHEMA`] and its kind, so a later schema can migrate it.
//!
//! # Reads verify
//!
//! Nothing is trusted because it is stored. Every read decodes the
//! stored envelope, verifies its signature under the shared profile,
//! checks that its ID matches the key it was read from and, for a
//! page, that it is exactly what its parent determines at that
//! position. Anything else is [`StoreError::Corrupt`]. Committed
//! objects survive a restart: reopening a store over the same backend
//! serves the same snapshots and pages.
//!
//! # Access and mutation
//!
//! Every call names a [`Principal`]. A principal with no tenant or no
//! ID is [`StoreError::Unauthorized`] before any lookup. Keys are
//! scoped by tenant, so another tenant's object is
//! [`StoreError::NotFound`] and its existence is not disclosed.
//! Holds, comparisons, the before/after view and deletes are admin
//! operations.
//!
//! Admitting an envelope is idempotent by content. Every other
//! mutation takes an [`IdempotencyKey`]: repeating a request under the
//! same key returns the first result without applying it again, and a
//! different request under a used key is [`StoreError::Conflict`].
//! These mutations and their receipts commit in one isolated backend
//! transaction, including all pages of an explicit deletion. A failed
//! pre-commit write leaves neither a partial mutation nor a success receipt.
//! A lost commit acknowledgement is resolved by retrying after reconnect.
//! A legal hold also carries the generation it was read at, and a
//! write against a moved generation is [`StoreError::Stale`].
//!
//! # Retention
//!
//! [`RecommendationStore::sweep`] removes snapshots whose class TTL has
//! run out, unless they are under legal hold or named by a recorded
//! comparison, and search-history records past their own TTL. A
//! snapshot's pages are removed before the snapshot, so an
//! interrupted delete never leaves a page without its parent.
//!
//! Oracle: **model** — parent and page envelopes stay distinct and
//! immutable, the page `EnvelopeId` never enters the parent
//! `SnapshotId`, a cursor binds parent plus position, and the
//! retention/hold/deletion model keeps every required snapshot. The
//! tests in `tests/recommendation_store.rs` check each clause through
//! the backend, including after a reopen.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::{Envelope, EnvelopeError, EnvelopeId};

use crate::recommendation_object::{
    Candidate, Comparison, Cursor, HistoryRecord, OBJECT_ID_PROFILE, RecommendationError,
    RecommendationPage, RecommendationSnapshot, RetentionClass, RetentionPolicy, SnapshotId, Sweep,
};

/// Schema tag of every record this store writes.
pub const RECORD_SCHEMA: &str = "id/recommendation-store-record/v1";

pub(crate) const WINDOW_ROWS: usize = 32;
pub(crate) const SNAPSHOT_SPACE: &str = "rec/v1/";
const HISTORY_SPACE: &str = "hist/v1/";

/// A storage failure, in the design's error vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// No such object for this tenant.
    NotFound,
    /// The principal may not do this.
    Unauthorized,
    /// A conditional write named a generation that has since moved.
    Stale,
    /// A different object or request is already recorded.
    Conflict,
    /// The backend is out of room.
    QuotaExceeded,
    /// The backend cannot be reached.
    Unavailable,
    /// A stored record fails decoding or verification.
    Corrupt(&'static str),
    /// A transient failure; the same request may be retried.
    Retryable,
    /// The object or request itself is refused.
    Rejected(RecommendationError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("NotFound"),
            Self::Unauthorized => f.write_str("Unauthorized"),
            Self::Stale => f.write_str("Stale"),
            Self::Conflict => f.write_str("Conflict"),
            Self::QuotaExceeded => f.write_str("QuotaExceeded"),
            Self::Unavailable => f.write_str("Unavailable"),
            Self::Corrupt(what) => write!(f, "Corrupt: {what}"),
            Self::Retryable => f.write_str("Retryable"),
            Self::Rejected(error) => write!(f, "rejected: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<RecommendationError> for StoreError {
    fn from(error: RecommendationError) -> Self {
        match error {
            RecommendationError::NotFound => Self::NotFound,
            RecommendationError::Unauthorized => Self::Unauthorized,
            RecommendationError::Conflict => Self::Conflict,
            other => Self::Rejected(other),
        }
    }
}

/// A stored record and the generation it was written at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versioned {
    /// The write generation, increasing with every write.
    pub generation: u64,
    /// The record bytes.
    pub bytes: Vec<u8>,
}

/// A keyed record store with conditional writes. Each engine adapter
/// implements this; the store above it owns every format decision.
pub trait RecordBackend {
    /// Runs an isolated atomic operation, committing all writes (including
    /// generation allocation) only on success. Errors before commit roll back
    /// every write. An ambiguous commit error may mean committed; callers must
    /// resolve it by reading their receipt, never by assuming rollback.
    ///
    /// # Errors
    ///
    /// The operation's error or a backend error. Implementations must not use
    /// a sequential non-atomic fallback. Nested calls must preserve atomicity
    /// or fail before running the nested operation.
    fn transaction<R>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<R, StoreError>,
    ) -> Result<R, StoreError>
    where
        Self: Sized;

    /// The record at `key`, if any.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unavailable`] or [`StoreError::Retryable`].
    fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError>;

    /// Writes `bytes` at `key` only if the key's current generation is
    /// `expected` (`None`: the key is absent), and returns the new
    /// generation.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`] when the generation does not match,
    /// [`StoreError::QuotaExceeded`], [`StoreError::Unavailable`] or
    /// [`StoreError::Retryable`].
    fn put(&mut self, key: &str, expected: Option<u64>, bytes: Vec<u8>) -> Result<u64, StoreError>;

    /// Deletes `key` only if its current generation is `expected`.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`] when the generation does not match or the
    /// key is absent, [`StoreError::Unavailable`] or
    /// [`StoreError::Retryable`].
    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError>;

    /// Every record whose key starts with `prefix`, in key order.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unavailable`] or [`StoreError::Retryable`].
    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError>;

    /// Ordered retention batch strictly after the cursor. For the root
    /// snapshot namespace only parent rows (and malformed keys) are needed.
    /// An empty batch terminates iteration. Adapters may return fewer than
    /// WINDOW_ROWS to fit a transport budget.
    ///
    /// # Errors
    /// Propagates backend errors without advancing the cursor.
    fn retention_window(
        &self,
        prefix: &str,
        after: Option<&str>,
    ) -> Result<Vec<(String, Versioned)>, StoreError> {
        Ok(self
            .scan(prefix)?
            .into_iter()
            .filter(|(key, _)| after.is_none_or(|cursor| key.as_str() > cursor))
            .filter(|(key, _)| {
                prefix != SNAPSHOT_SPACE
                    || key[prefix.len()..]
                        .split_once('/')
                        .is_none_or(|(_, rest)| rest.starts_with("s/"))
            })
            .take(WINDOW_ROWS)
            .collect())
    }

    /// Remove the pages of a verified parent inside the caller's transaction.
    ///
    /// # Errors
    /// Propagates scan and conditional deletion errors to the transaction.
    fn remove_pages(
        &mut self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<usize, StoreError> {
        let pages = self.scan(&pages_prefix(tenant, digest))?;
        for (key, stored) in &pages {
            self.delete(key, stored.generation)?;
        }
        Ok(pages.len())
    }
}

/// A store-local view of an already active backend transaction.
struct TransactionBackend<'a, B>(&'a mut B);

impl<B: RecordBackend> RecordBackend for TransactionBackend<'_, B> {
    fn transaction<R>(
        &mut self,
        _operation: impl FnOnce(&mut Self) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        // Inner mutation bodies never open another transaction. Reject accidental
        // nesting rather than offering a false independent commit boundary.
        Err(StoreError::Retryable)
    }

    fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        self.0.get(key)
    }

    fn put(&mut self, key: &str, expected: Option<u64>, bytes: Vec<u8>) -> Result<u64, StoreError> {
        self.0.put(key, expected, bytes)
    }

    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError> {
        self.0.delete(key, expected)
    }

    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError> {
        self.0.scan(prefix)
    }

    fn retention_window(
        &self,
        prefix: &str,
        after: Option<&str>,
    ) -> Result<Vec<(String, Versioned)>, StoreError> {
        self.0.retention_window(prefix, after)
    }

    fn remove_pages(
        &mut self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<usize, StoreError> {
        self.0.remove_pages(tenant, digest)
    }
}

/// The in-memory [`RecordBackend`]. Cloning it is how a test models a
/// restart: the clone holds exactly the committed records.
#[derive(Debug, Clone, Default)]
pub struct MemoryBackend {
    records: BTreeMap<String, Versioned>,
    next_generation: u64,
    max_records: Option<usize>,
    unavailable: bool,
}

impl MemoryBackend {
    /// An empty backend with no record limit.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty backend that holds at most `max_records` records.
    #[must_use]
    pub fn with_max_records(max_records: usize) -> Self {
        Self {
            max_records: Some(max_records),
            ..Self::default()
        }
    }

    /// Makes every call fail with [`StoreError::Unavailable`] while set.
    pub const fn set_unavailable(&mut self, unavailable: bool) {
        self.unavailable = unavailable;
    }

    /// Replaces the bytes at `key` without a generation check: fault
    /// injection for corruption tests.
    pub fn overwrite(&mut self, key: &str, bytes: Vec<u8>) {
        self.next_generation += 1;
        self.records.insert(
            key.to_owned(),
            Versioned {
                generation: self.next_generation,
                bytes,
            },
        );
    }

    /// The keys held, in order.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        self.records.keys().cloned().collect()
    }

    /// The number of records held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the backend holds no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    const fn reachable(&self) -> Result<(), StoreError> {
        if self.unavailable {
            Err(StoreError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl RecordBackend for MemoryBackend {
    fn transaction<R>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        self.reachable()?;
        let mut candidate = self.clone();
        let result = operation(&mut candidate)?;
        *self = candidate;
        Ok(result)
    }

    fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        self.reachable()?;
        Ok(self.records.get(key).cloned())
    }

    fn put(&mut self, key: &str, expected: Option<u64>, bytes: Vec<u8>) -> Result<u64, StoreError> {
        self.reachable()?;
        let current = self.records.get(key).map(|record| record.generation);
        if current != expected {
            return Err(StoreError::Stale);
        }
        if current.is_none()
            && self
                .max_records
                .is_some_and(|max| self.records.len() >= max)
        {
            return Err(StoreError::QuotaExceeded);
        }
        self.next_generation += 1;
        let generation = self.next_generation;
        self.records
            .insert(key.to_owned(), Versioned { generation, bytes });
        Ok(generation)
    }

    fn delete(&mut self, key: &str, expected: u64) -> Result<(), StoreError> {
        self.reachable()?;
        match self.records.get(key) {
            Some(record) if record.generation == expected => {
                self.records.remove(key);
                Ok(())
            }
            _ => Err(StoreError::Stale),
        }
    }

    fn retention_window(
        &self,
        prefix: &str,
        after: Option<&str>,
    ) -> Result<Vec<(String, Versioned)>, StoreError> {
        self.reachable()?;
        use std::ops::Bound::{Excluded, Included, Unbounded};
        if after.is_some_and(|key| !key.starts_with(prefix)) {
            return Err(StoreError::Corrupt("retention cursor"));
        }
        let lower = after.map_or(Included(prefix), Excluded);
        Ok(self
            .records
            .range::<str, _>((lower, Unbounded))
            .take_while(|(key, _)| key.starts_with(prefix))
            .filter(|(key, _)| {
                prefix != SNAPSHOT_SPACE
                    || key[prefix.len()..]
                        .split_once('/')
                        .is_none_or(|(_, rest)| rest.starts_with("s/"))
            })
            .take(WINDOW_ROWS)
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect())
    }

    fn scan(&self, prefix: &str) -> Result<Vec<(String, Versioned)>, StoreError> {
        self.reachable()?;
        Ok(self
            .records
            .range(prefix.to_owned()..)
            .take_while(|(key, _)| key.starts_with(prefix))
            .map(|(key, record)| (key.clone(), record.clone()))
            .collect())
    }
}

/// Who is asking: the tenant every lookup is scoped to, the
/// principal's own ID, and whether it may run admin operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    /// The tenant.
    pub tenant: String,
    /// The principal within the tenant.
    pub id: String,
    /// Whether the principal may hold, compare, view comparisons and
    /// delete.
    pub admin: bool,
}

impl Principal {
    const fn check(&self) -> Result<(), StoreError> {
        if self.tenant.is_empty() || self.id.is_empty() {
            Err(StoreError::Unauthorized)
        } else {
            Ok(())
        }
    }

    fn check_admin(&self) -> Result<(), StoreError> {
        self.check()?;
        if self.admin {
            Ok(())
        } else {
            Err(StoreError::Unauthorized)
        }
    }
}

/// The caller's key for one mutation. Repeating a request under the
/// same key returns the first result.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IdempotencyKey(pub String);

/// A snapshot's legal hold and the generation it was read at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldState {
    /// Whether the hold stands.
    pub held: bool,
    /// The generation of the hold record, `None` when none was ever
    /// written. Pass it back to change the hold.
    pub generation: Option<u64>,
}

/// One snapshot as the before/after view shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotView {
    /// The snapshot.
    pub id: SnapshotId,
    /// The algorithm it ran.
    pub algorithm: String,
    /// The model version it ran.
    pub model_version: String,
    /// When it was created, seconds since the Unix epoch.
    pub created_at: u64,
    /// Its arrival cutoff.
    pub cutoff_sequence: u64,
    /// Its retention class.
    pub retention: RetentionClass,
    /// The ranked entries of its stored pages, in order, up to the
    /// first missing page.
    pub ranked: Vec<Candidate>,
    /// Whether the stored pages reach its last page.
    pub complete: bool,
}

/// One candidate whose rank differs between the two sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankChange {
    /// The candidate.
    pub id: String,
    /// Its zero-based rank before, `None` when absent.
    pub before: Option<usize>,
    /// Its zero-based rank after, `None` when absent.
    pub after: Option<usize>,
}

/// The admin before/after view of one recorded comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeforeAfter {
    /// The earlier snapshot.
    pub before: SnapshotView,
    /// The later snapshot.
    pub after: SnapshotView,
    /// Every candidate whose rank differs, ordered by candidate ID.
    pub changes: Vec<RankChange>,
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn record(kind: &str, mut fields: Vec<(&str, Value)>) -> Result<Vec<u8>, StoreError> {
    fields.push(("schema", text(RECORD_SCHEMA)));
    fields.push(("kind", text(kind)));
    let value = Value::Map(
        fields
            .into_iter()
            .map(|(key, item)| (text(key), item))
            .collect(),
    );
    encode_canonical(&value).map_err(|error| StoreError::Rejected(error.into()))
}

/// The fields of a stored record of `kind`.
fn read_record(bytes: &[u8], kind: &str) -> Result<BTreeMap<String, Value>, StoreError> {
    let value = decode_canonical(bytes)
        .map_err(|_error: CborError| StoreError::Corrupt("record is not canonical CBOR"))?;
    let Value::Map(pairs) = value else {
        return Err(StoreError::Corrupt("record is not a map"));
    };
    let mut fields = BTreeMap::new();
    for (key, item) in pairs {
        let Value::Text(key) = key else {
            return Err(StoreError::Corrupt("record key is not text"));
        };
        fields.insert(key, item);
    }
    if fields.get("schema") != Some(&text(RECORD_SCHEMA)) {
        return Err(StoreError::Corrupt("record schema"));
    }
    if fields.get("kind") != Some(&text(kind)) {
        return Err(StoreError::Corrupt("record kind"));
    }
    Ok(fields)
}

fn bytes_field<'a>(
    fields: &'a BTreeMap<String, Value>,
    name: &'static str,
) -> Result<&'a [u8], StoreError> {
    match fields.get(name) {
        Some(Value::Bytes(bytes)) => Ok(bytes),
        _ => Err(StoreError::Corrupt(name)),
    }
}

fn uint_field(fields: &BTreeMap<String, Value>, name: &'static str) -> Result<u64, StoreError> {
    match fields.get(name) {
        Some(Value::UInt(value)) => Ok(*value),
        _ => Err(StoreError::Corrupt(name)),
    }
}

fn text_field(fields: &BTreeMap<String, Value>, name: &'static str) -> Result<String, StoreError> {
    match fields.get(name) {
        Some(Value::Text(value)) => Ok(value.clone()),
        _ => Err(StoreError::Corrupt(name)),
    }
}

fn digest_of(id: &SnapshotId) -> [u8; DIGEST_BYTES] {
    *id.content_id().digest()
}

fn digest_field(
    fields: &BTreeMap<String, Value>,
    name: &'static str,
) -> Result<[u8; DIGEST_BYTES], StoreError> {
    bytes_field(fields, name)?
        .try_into()
        .map_err(|_error| StoreError::Corrupt(name))
}

fn tenant_space(tenant: &str) -> String {
    format!("{SNAPSHOT_SPACE}{}/", hex::encode(tenant))
}

fn snapshot_key(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!("{}s/{}", tenant_space(tenant), hex::encode(digest))
}

pub(crate) fn pages_prefix(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!("{}p/{}/", tenant_space(tenant), hex::encode(digest))
}

fn page_key(tenant: &str, digest: &[u8; DIGEST_BYTES], position: u64) -> String {
    format!("{}{position:020}", pages_prefix(tenant, digest))
}

fn hold_key(tenant: &str, digest: &[u8; DIGEST_BYTES]) -> String {
    format!("{}h/{}", tenant_space(tenant), hex::encode(digest))
}

fn comparisons_prefix(tenant: &str) -> String {
    format!("{}c/", tenant_space(tenant))
}

fn comparison_key(tenant: &str, comparison: &Comparison) -> String {
    format!(
        "{}{}-{}",
        comparisons_prefix(tenant),
        hex::encode(comparison.before),
        hex::encode(comparison.after)
    )
}

fn idempotency_key(tenant: &str, key: &IdempotencyKey) -> String {
    format!("{}i/{}", tenant_space(tenant), hex::encode(&key.0))
}

fn history_key(tenant: &str, history_id: &str) -> String {
    format!(
        "{HISTORY_SPACE}{}/{}",
        hex::encode(tenant),
        hex::encode(history_id)
    )
}

fn envelope_record(kind: &str, envelope: &Envelope) -> Result<Vec<u8>, StoreError> {
    let bytes = envelope
        .canonical_bytes()
        .map_err(|error| StoreError::Rejected(error.into()))?;
    record(kind, vec![("envelope", Value::Bytes(bytes))])
}

fn stored_envelope(bytes: &[u8], kind: &str) -> Result<Envelope, StoreError> {
    let fields = read_record(bytes, kind)?;
    Envelope::decode(bytes_field(&fields, "envelope")?)
        .map_err(|_error: EnvelopeError| StoreError::Corrupt("stored envelope"))
}

/// The persistent recommendation store over a [`RecordBackend`].
#[derive(Debug, Clone)]
pub struct RecommendationStore<B> {
    backend: B,
    dispatch: ProfileDispatch,
    policy: RetentionPolicy,
}

impl<B: RecordBackend> RecommendationStore<B> {
    /// Opens a store over `backend`, which may already hold records.
    #[must_use]
    pub fn open(backend: B, policy: RetentionPolicy) -> Self {
        Self {
            backend,
            dispatch: ProfileDispatch::default(),
            policy,
        }
    }

    /// The backend.
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// The backend, for fault injection.
    pub const fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Closes the store and returns its backend.
    #[must_use]
    pub fn into_backend(self) -> B {
        self.backend
    }

    fn atomic<R>(
        &mut self,
        operation: impl FnOnce(
            &mut RecommendationStore<TransactionBackend<'_, B>>,
        ) -> Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        let policy = self.policy;
        let dispatch = self.dispatch.clone();
        self.backend.transaction(|backend| {
            operation(&mut RecommendationStore {
                backend: TransactionBackend(backend),
                dispatch,
                policy,
            })
        })
    }

    /// Writes an immutable record: absent is written, the same bytes
    /// again are a no-op, other bytes are a conflict.
    fn put_immutable(&mut self, key: &str, bytes: Vec<u8>) -> Result<(), StoreError> {
        match self.backend.get(key)? {
            Some(existing) if existing.bytes == bytes => Ok(()),
            Some(_) => Err(StoreError::Conflict),
            None => self.backend.put(key, None, bytes).map(|_generation| ()),
        }
    }

    /// Verifies and stores a parent envelope signed for the principal's
    /// tenant. Storing the same envelope again returns the same ID.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a principal without a tenant or
    /// an envelope of another tenant, [`StoreError::Rejected`] when it
    /// fails verification, or a backend error.
    pub fn admit_parent(
        &mut self,
        principal: &Principal,
        envelope: Envelope,
    ) -> Result<SnapshotId, StoreError> {
        principal.check()?;
        let snapshot = RecommendationSnapshot::verify(envelope, &self.dispatch)?;
        if snapshot.spec.tenant != principal.tenant {
            return Err(StoreError::Unauthorized);
        }
        let bytes = envelope_record("parent", &snapshot.envelope)?;
        self.put_immutable(
            &snapshot_key(&principal.tenant, &digest_of(&snapshot.id)),
            bytes,
        )?;
        Ok(snapshot.id)
    }

    /// Verifies and stores a page envelope for a stored parent of the
    /// principal's tenant. The same envelope again is a no-op; another
    /// envelope for the same position is [`StoreError::Conflict`].
    ///
    /// # Errors
    ///
    /// [`StoreError::NotFound`] when its parent is not stored for this
    /// tenant, [`StoreError::Rejected`] when it fails verification
    /// against the parent, or a backend error.
    pub fn admit_page(
        &mut self,
        principal: &Principal,
        envelope: Envelope,
    ) -> Result<EnvelopeId, StoreError> {
        principal.check()?;
        let parent =
            envelope
                .body
                .subject
                .ok_or(StoreError::Rejected(RecommendationError::Malformed(
                    "page names no parent",
                )))?;
        let snapshot = self.load_snapshot(&principal.tenant, parent.digest())?;
        let page = snapshot.verify_page(envelope, &self.dispatch)?;
        let bytes = envelope_record("page", &page.envelope)?;
        self.put_immutable(
            &page_key(&principal.tenant, parent.digest(), page.content.position),
            bytes,
        )?;
        Ok(page.envelope_id)
    }

    fn load_snapshot(
        &self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<RecommendationSnapshot, StoreError> {
        let stored = self
            .backend
            .get(&snapshot_key(tenant, digest))?
            .ok_or(StoreError::NotFound)?;
        let envelope = stored_envelope(&stored.bytes, "parent")?;
        let snapshot = RecommendationSnapshot::verify(envelope, &self.dispatch)
            .map_err(|_error| StoreError::Corrupt("stored parent fails verification"))?;
        if digest_of(&snapshot.id) != *digest || snapshot.spec.tenant != tenant {
            return Err(StoreError::Corrupt("stored parent is not the one keyed"));
        }
        Ok(snapshot)
    }

    fn load_page(
        &self,
        snapshot: &RecommendationSnapshot,
        stored: &Versioned,
        position: u64,
    ) -> Result<RecommendationPage, StoreError> {
        let envelope = stored_envelope(&stored.bytes, "page")?;
        let page = snapshot
            .verify_page(envelope, &self.dispatch)
            .map_err(|_error| StoreError::Corrupt("stored page fails verification"))?;
        if page.content.position != position {
            return Err(StoreError::Corrupt("stored page is not the one keyed"));
        }
        Ok(page)
    }

    /// The stored, re-verified snapshot `id` of the principal's tenant.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`], [`StoreError::NotFound`],
    /// [`StoreError::Corrupt`] or a backend error.
    pub fn snapshot(
        &self,
        principal: &Principal,
        id: &SnapshotId,
    ) -> Result<RecommendationSnapshot, StoreError> {
        principal.check()?;
        self.load_snapshot(&principal.tenant, &digest_of(id))
    }

    /// The stored, re-verified page at `cursor`. `None` when the
    /// position is a valid page boundary whose page is not stored yet.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`]; [`StoreError::Rejected`] with
    /// `WrongParentSnapshotId` when the cursor's parent is not stored
    /// for this tenant, or `InvalidPagePosition` off a boundary;
    /// [`StoreError::Corrupt`] or a backend error.
    pub fn page(
        &self,
        principal: &Principal,
        cursor: Cursor,
    ) -> Result<Option<RecommendationPage>, StoreError> {
        principal.check()?;
        let digest = digest_of(&cursor.parent);
        let snapshot = match self.load_snapshot(&principal.tenant, &digest) {
            Err(StoreError::NotFound) => {
                return Err(StoreError::Rejected(
                    RecommendationError::WrongParentSnapshotId,
                ));
            }
            other => other?,
        };
        snapshot.page_content(cursor.position)?;
        self.backend
            .get(&page_key(&principal.tenant, &digest, cursor.position))?
            .map(|stored| self.load_page(&snapshot, &stored, cursor.position))
            .transpose()
    }

    /// Every stored page of snapshot `id`, re-verified, in position
    /// order.
    ///
    /// # Errors
    ///
    /// As [`Self::snapshot`].
    pub fn pages(
        &self,
        principal: &Principal,
        id: &SnapshotId,
    ) -> Result<Vec<RecommendationPage>, StoreError> {
        let snapshot = self.snapshot(principal, id)?;
        self.pages_of(&principal.tenant, &snapshot)
    }

    fn pages_of(
        &self,
        tenant: &str,
        snapshot: &RecommendationSnapshot,
    ) -> Result<Vec<RecommendationPage>, StoreError> {
        let prefix = pages_prefix(tenant, &digest_of(&snapshot.id));
        self.backend
            .scan(&prefix)?
            .iter()
            .map(|(key, stored)| {
                let position = key[prefix.len()..]
                    .parse::<u64>()
                    .map_err(|_error| StoreError::Corrupt("page key"))?;
                self.load_page(snapshot, stored, position)
            })
            .collect()
    }

    /// Replays an idempotent request: its earlier result, or `None`
    /// when the key is unused.
    fn replay(
        &self,
        tenant: &str,
        key: &IdempotencyKey,
        request: &[u8],
    ) -> Result<Option<u64>, StoreError> {
        if key.0.is_empty() {
            return Err(StoreError::Rejected(RecommendationError::Malformed(
                "idempotency key is empty",
            )));
        }
        let Some(stored) = self.backend.get(&idempotency_key(tenant, key))? else {
            return Ok(None);
        };
        let fields = read_record(&stored.bytes, "receipt")?;
        if bytes_field(&fields, "request")? == request {
            Ok(Some(uint_field(&fields, "result")?))
        } else {
            Err(StoreError::Conflict)
        }
    }

    fn remember(
        &mut self,
        tenant: &str,
        key: &IdempotencyKey,
        request: Vec<u8>,
        result: u64,
    ) -> Result<(), StoreError> {
        let bytes = record(
            "receipt",
            vec![
                ("request", Value::Bytes(request)),
                ("result", Value::UInt(result)),
            ],
        )?;
        self.backend
            .put(&idempotency_key(tenant, key), None, bytes)
            .map(|_generation| ())
    }

    fn request(op: &str, fields: Vec<(&str, Value)>) -> Result<Vec<u8>, StoreError> {
        let mut fields = fields;
        fields.push(("op", text(op)));
        record("request", fields)
    }

    /// The legal hold on snapshot `id` and its generation.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::NotFound`], [`StoreError::Corrupt`] or a backend
    /// error.
    pub fn legal_hold(
        &self,
        principal: &Principal,
        id: &SnapshotId,
    ) -> Result<HoldState, StoreError> {
        principal.check_admin()?;
        self.hold_state(&principal.tenant, &digest_of(id))
    }

    fn hold_state(
        &self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<HoldState, StoreError> {
        self.load_snapshot(tenant, digest)?;
        let Some(stored) = self.backend.get(&hold_key(tenant, digest))? else {
            return Ok(HoldState {
                held: false,
                generation: None,
            });
        };
        let fields = read_record(&stored.bytes, "hold")?;
        if digest_field(&fields, "snapshot")? != *digest {
            return Err(StoreError::Corrupt("hold names another snapshot"));
        }
        Ok(HoldState {
            held: uint_field(&fields, "held")? == 1,
            generation: Some(stored.generation),
        })
    }

    /// Places or lifts a legal hold on snapshot `id`, conditional on
    /// the hold's generation still being `expected` (from
    /// [`Self::legal_hold`]). Returns the new generation.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::NotFound`], [`StoreError::Stale`] when the hold
    /// changed since it was read, [`StoreError::Conflict`] for a reused
    /// key, or a backend error.
    pub fn set_legal_hold(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        id: &SnapshotId,
        held: bool,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        principal.check_admin()?;
        self.atomic(|store| store.set_legal_hold_inner(principal, key, id, held, expected))
    }

    fn set_legal_hold_inner(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        id: &SnapshotId,
        held: bool,
        expected: Option<u64>,
    ) -> Result<u64, StoreError> {
        principal.check_admin()?;
        let tenant = principal.tenant.as_str();
        let digest = digest_of(id);
        let request = Self::request(
            "hold",
            vec![
                ("snapshot", Value::Bytes(digest.to_vec())),
                ("held", Value::Bool(held)),
            ],
        )?;
        if let Some(result) = self.replay(tenant, key, &request)? {
            return Ok(result);
        }
        let state = self.hold_state(tenant, &digest)?;
        if state.generation != expected {
            return Err(StoreError::Stale);
        }
        let bytes = record(
            "hold",
            vec![
                ("snapshot", Value::Bytes(digest.to_vec())),
                ("held", Value::UInt(u64::from(held))),
            ],
        )?;
        let generation = self
            .backend
            .put(&hold_key(tenant, &digest), expected, bytes)?;
        self.remember(tenant, key, request, generation)?;
        Ok(generation)
    }

    /// Records an explicit before/after comparison of two stored
    /// snapshots of the principal's tenant. Each stays referenced, and
    /// so kept, until the comparison is released.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::NotFound`], [`StoreError::Conflict`] for a reused
    /// key, or a backend error.
    pub fn compare(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        before: &SnapshotId,
        after: &SnapshotId,
    ) -> Result<Comparison, StoreError> {
        principal.check_admin()?;
        self.atomic(|store| store.compare_inner(principal, key, before, after))
    }

    fn compare_inner(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        before: &SnapshotId,
        after: &SnapshotId,
    ) -> Result<Comparison, StoreError> {
        principal.check_admin()?;
        let tenant = principal.tenant.as_str();
        let comparison = Comparison {
            before: digest_of(before),
            after: digest_of(after),
        };
        let request = Self::request(
            "compare",
            vec![
                ("before", Value::Bytes(comparison.before.to_vec())),
                ("after", Value::Bytes(comparison.after.to_vec())),
            ],
        )?;
        if self.replay(tenant, key, &request)?.is_some() {
            return Ok(comparison);
        }
        self.load_snapshot(tenant, &comparison.before)?;
        self.load_snapshot(tenant, &comparison.after)?;
        let bytes = record(
            "comparison",
            vec![
                ("before", Value::Bytes(comparison.before.to_vec())),
                ("after", Value::Bytes(comparison.after.to_vec())),
                ("by", text(&principal.id)),
            ],
        )?;
        let generation = match self
            .backend
            .put(&comparison_key(tenant, &comparison), None, bytes)
        {
            Ok(generation) => generation,
            Err(StoreError::Stale) => 0,
            Err(error) => return Err(error),
        };
        self.remember(tenant, key, request, generation)?;
        Ok(comparison)
    }

    /// Releases a recorded comparison. Returns whether it was recorded.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::Conflict`] for a reused key, or a backend error.
    pub fn release_comparison(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        comparison: &Comparison,
    ) -> Result<bool, StoreError> {
        principal.check_admin()?;
        self.atomic(|store| store.release_comparison_inner(principal, key, comparison))
    }

    fn release_comparison_inner(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        comparison: &Comparison,
    ) -> Result<bool, StoreError> {
        principal.check_admin()?;
        let tenant = principal.tenant.as_str();
        let request = Self::request(
            "release",
            vec![
                ("before", Value::Bytes(comparison.before.to_vec())),
                ("after", Value::Bytes(comparison.after.to_vec())),
            ],
        )?;
        if let Some(result) = self.replay(tenant, key, &request)? {
            return Ok(result == 1);
        }
        let record_key = comparison_key(tenant, comparison);
        let released = match self.backend.get(&record_key)? {
            Some(stored) => {
                self.backend.delete(&record_key, stored.generation)?;
                true
            }
            None => false,
        };
        self.remember(tenant, key, request, u64::from(released))?;
        Ok(released)
    }

    fn comparisons(&self, tenant: &str) -> Result<BTreeSet<Comparison>, StoreError> {
        self.backend
            .scan(&comparisons_prefix(tenant))?
            .iter()
            .map(|(_key, stored)| {
                let fields = read_record(&stored.bytes, "comparison")?;
                Ok(Comparison {
                    before: digest_field(&fields, "before")?,
                    after: digest_field(&fields, "after")?,
                })
            })
            .collect()
    }

    fn view(&self, tenant: &str, digest: &[u8; DIGEST_BYTES]) -> Result<SnapshotView, StoreError> {
        let snapshot = self.load_snapshot(tenant, digest)?;
        let mut ranked = Vec::new();
        let mut complete = false;
        let mut next = 0;
        for page in self.pages_of(tenant, &snapshot)? {
            if page.content.position != next {
                break;
            }
            next += page.content.entries.len() as u64;
            complete = page.content.done;
            ranked.extend(page.content.entries);
            if complete {
                break;
            }
        }
        let spec = snapshot.spec;
        Ok(SnapshotView {
            id: snapshot.id,
            algorithm: spec.algorithm,
            model_version: spec.model_version,
            created_at: spec.created_at,
            cutoff_sequence: spec.cutoff_sequence,
            retention: spec.retention,
            ranked,
            complete,
        })
    }

    /// The admin view of a recorded comparison: both snapshots' version
    /// metadata and stored ranking, and every candidate whose rank
    /// differs.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::NotFound`] when the comparison is not recorded for
    /// this tenant, [`StoreError::Corrupt`] or a backend error.
    pub fn before_after(
        &self,
        principal: &Principal,
        comparison: &Comparison,
    ) -> Result<BeforeAfter, StoreError> {
        principal.check_admin()?;
        let tenant = principal.tenant.as_str();
        if self
            .backend
            .get(&comparison_key(tenant, comparison))?
            .is_none()
        {
            return Err(StoreError::NotFound);
        }
        let before = self.view(tenant, &comparison.before)?;
        let after = self.view(tenant, &comparison.after)?;
        let rank = |view: &SnapshotView| -> BTreeMap<String, usize> {
            view.ranked
                .iter()
                .enumerate()
                .map(|(index, candidate)| (candidate.id.clone(), index))
                .collect()
        };
        let before_ranks = rank(&before);
        let after_ranks = rank(&after);
        let ids: BTreeSet<&String> = before_ranks.keys().chain(after_ranks.keys()).collect();
        let changes = ids
            .into_iter()
            .filter_map(|id| {
                let was = before_ranks.get(id).copied();
                let now = after_ranks.get(id).copied();
                (was != now).then(|| RankChange {
                    id: id.clone(),
                    before: was,
                    after: now,
                })
            })
            .collect();
        Ok(BeforeAfter {
            before,
            after,
            changes,
        })
    }

    /// Removes a snapshot's pages, then the snapshot. Returns the page
    /// count removed.
    fn remove_snapshot(
        &mut self,
        tenant: &str,
        digest: &[u8; DIGEST_BYTES],
    ) -> Result<usize, StoreError> {
        let pages = self.backend.remove_pages(tenant, digest)?;
        let key = snapshot_key(tenant, digest);
        if let Some(stored) = self.backend.get(&key)? {
            self.backend.delete(&key, stored.generation)?;
        }
        let hold = hold_key(tenant, digest);
        if let Some(stored) = self.backend.get(&hold)? {
            self.backend.delete(&hold, stored.generation)?;
        }
        Ok(pages)
    }

    /// Explicitly deletes snapshot `id` and its pages. Search history
    /// is untouched.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a non-admin,
    /// [`StoreError::NotFound`], [`StoreError::Rejected`] with
    /// `LegalHold` or `Referenced`, [`StoreError::Conflict`] for a
    /// reused key, or a backend error.
    pub fn delete(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        id: &SnapshotId,
    ) -> Result<usize, StoreError> {
        principal.check_admin()?;
        self.atomic(|store| store.delete_inner(principal, key, id))
    }

    fn delete_inner(
        &mut self,
        principal: &Principal,
        key: &IdempotencyKey,
        id: &SnapshotId,
    ) -> Result<usize, StoreError> {
        principal.check_admin()?;
        let tenant = principal.tenant.as_str();
        let digest = digest_of(id);
        let request = Self::request("delete", vec![("snapshot", Value::Bytes(digest.to_vec()))])?;
        if let Some(result) = self.replay(tenant, key, &request)? {
            return usize::try_from(result).map_err(|_error| StoreError::Corrupt("receipt"));
        }
        if self.hold_state(tenant, &digest)?.held {
            return Err(StoreError::Rejected(RecommendationError::LegalHold));
        }
        if self
            .comparisons(tenant)?
            .iter()
            .any(|comparison| comparison.before == digest || comparison.after == digest)
        {
            return Err(StoreError::Rejected(RecommendationError::Referenced));
        }
        let removed = self.remove_snapshot(tenant, &digest)?;
        self.remember(tenant, key, request, removed as u64)?;
        Ok(removed)
    }

    /// Writes a search-history record under its own key space.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`] for a record of another tenant,
    /// [`StoreError::Conflict`] when a different record has that ID,
    /// or a backend error.
    pub fn record_history(
        &mut self,
        principal: &Principal,
        history_id: &str,
        record_value: &HistoryRecord,
    ) -> Result<(), StoreError> {
        principal.check()?;
        if record_value.tenant != principal.tenant {
            return Err(StoreError::Unauthorized);
        }
        let bytes = record(
            "history",
            vec![
                ("tenant", text(&record_value.tenant)),
                ("input_ref", text(&record_value.input_ref)),
                ("created_at", Value::UInt(record_value.created_at)),
            ],
        )?;
        self.put_immutable(&history_key(&principal.tenant, history_id), bytes)
    }

    /// The search-history record `history_id` of the principal's
    /// tenant.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`], [`StoreError::NotFound`],
    /// [`StoreError::Corrupt`] or a backend error.
    pub fn history(
        &self,
        principal: &Principal,
        history_id: &str,
    ) -> Result<HistoryRecord, StoreError> {
        principal.check()?;
        let stored = self
            .backend
            .get(&history_key(&principal.tenant, history_id))?
            .ok_or(StoreError::NotFound)?;
        history_from(&stored.bytes)
    }

    /// Deletes a search-history record. Snapshots naming its input are
    /// untouched.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unauthorized`], [`StoreError::NotFound`] or a
    /// backend error.
    pub fn delete_history(
        &mut self,
        principal: &Principal,
        history_id: &str,
    ) -> Result<(), StoreError> {
        principal.check()?;
        let key = history_key(&principal.tenant, history_id);
        let stored = self.backend.get(&key)?.ok_or(StoreError::NotFound)?;
        self.backend.delete(&key, stored.generation)
    }

    /// Check a bounded group of parents against one tenant's comparison
    /// stream. Only candidate digests consume memory between windows.
    fn unpinned(
        &self,
        tenant: &str,
        candidates: &mut BTreeMap<[u8; DIGEST_BYTES], SnapshotId>,
    ) -> Result<(), StoreError> {
        let prefix = comparisons_prefix(tenant);
        let mut after = None;
        while !candidates.is_empty() {
            let rows = self.backend.retention_window(&prefix, after.as_deref())?;
            if rows.is_empty() {
                break;
            }
            for (key, stored) in rows {
                let fields = read_record(&stored.bytes, "comparison")?;
                candidates.remove(&digest_field(&fields, "before")?);
                candidates.remove(&digest_field(&fields, "after")?);
                after = Some(key);
            }
        }
        Ok(())
    }

    fn sweep_parents(
        &mut self,
        rows: Vec<(String, Versioned)>,
        now: u64,
        sweep: &mut Sweep,
    ) -> Result<(), StoreError> {
        let mut groups: BTreeMap<String, BTreeMap<[u8; DIGEST_BYTES], SnapshotId>> =
            BTreeMap::new();
        for (key, stored) in rows {
            let (tenant_hex, rest) = key
                .strip_prefix(SNAPSHOT_SPACE)
                .and_then(|s| s.split_once('/'))
                .ok_or(StoreError::Corrupt("snapshot key"))?;
            if !rest.starts_with("s/") {
                continue;
            }
            let tenant = hex::decode(tenant_hex)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or(StoreError::Corrupt("tenant key"))?;
            let envelope = stored_envelope(&stored.bytes, "parent")?;
            let snapshot = RecommendationSnapshot::verify(envelope, &self.dispatch)
                .map_err(|_| StoreError::Corrupt("stored parent fails verification"))?;
            let digest = digest_of(&snapshot.id);
            if snapshot.spec.tenant != tenant || key != snapshot_key(&tenant, &digest) {
                return Err(StoreError::Corrupt("stored parent is not the one keyed"));
            }
            if now
                >= snapshot
                    .spec
                    .created_at
                    .saturating_add(self.policy.ttl(snapshot.spec.retention))
            {
                groups
                    .entry(tenant)
                    .or_default()
                    .insert(digest, snapshot.id);
            }
        }
        for (tenant, mut candidates) in groups {
            self.unpinned(&tenant, &mut candidates)?;
            for (digest, id) in candidates {
                if !self.hold_state(&tenant, &digest)?.held {
                    sweep.pages += self.remove_snapshot(&tenant, &digest)?;
                    sweep.snapshots.push(id);
                }
            }
        }
        Ok(())
    }

    /// Removes every snapshot whose class TTL has run out at `now` and
    /// that is neither under legal hold nor named by a recorded
    /// comparison, with its pages; and every search-history record past
    /// its own TTL. A stored record that fails verification is not
    /// swept and is reported as [`StoreError::Corrupt`].
    ///
    /// # Errors
    ///
    /// [`StoreError::Corrupt`] or a backend error. Work done before the
    /// error stays done; a later sweep finishes it.
    pub fn sweep(&mut self, now: u64) -> Result<Sweep, StoreError> {
        let mut sweep = Sweep::default();
        for prefix in [SNAPSHOT_SPACE, HISTORY_SPACE] {
            let mut after: Option<String> = None;
            loop {
                // Reads, holds, pins and deletions share the transaction. Commit
                // before moving the keyset cursor, including for a partial page.
                let next = self.atomic(|store| {
                    let rows = store.backend.retention_window(prefix, after.as_deref())?;
                    let Some((last, _)) = rows.last() else {
                        return Ok(None);
                    };
                    if after.as_ref().is_some_and(|cursor| last <= cursor) {
                        return Err(StoreError::Corrupt("retention cursor"));
                    }
                    let next = last.clone();
                    if prefix == SNAPSHOT_SPACE {
                        store.sweep_parents(rows, now, &mut sweep)?;
                    } else {
                        for (key, stored) in rows {
                            let history = history_from(&stored.bytes)?;
                            if now >= history.created_at.saturating_add(store.policy.history_ttl) {
                                store.backend.delete(&key, stored.generation)?;
                                sweep.history += 1;
                            }
                        }
                    }
                    Ok(Some(next))
                })?;
                if next.is_none() {
                    break;
                }
                after = next;
            }
        }
        Ok(sweep)
    }
}

fn history_from(bytes: &[u8]) -> Result<HistoryRecord, StoreError> {
    let fields = read_record(bytes, "history")?;
    Ok(HistoryRecord {
        tenant: text_field(&fields, "tenant")?,
        input_ref: text_field(&fields, "input_ref")?,
        created_at: uint_field(&fields, "created_at")?,
    })
}

/// The object-ID profile every stored envelope is keyed under, for
/// adapters that recompute keys.
pub const STORE_ID_PROFILE: id_core::id_shape::HashProfile = OBJECT_ID_PROFILE;
