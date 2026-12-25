//! Live graph query subscriptions (`GraphSub v1`, `IDEA-0505`, #21460).
//!
//! A [`Subscription`] holds one conjunctive [`Query`] open against a
//! sequence of [`Snapshot`]s. It sends the full result once, as a
//! [`SubSnapshot`] with a causal [`Watermark`], and from then on only what
//! changed, as [`DeltaBatch`]es of support-counted operations:
//!
//! - [`DeltaOp::Insert`] when a row appears,
//! - [`DeltaOp::Retract`] when its last supporting match goes,
//! - [`DeltaOp::Update`] when its supports change but at least one remains,
//!   so retracting one of two supports is an update, never a retraction.
//!
//! Every event carries a sequence number and a BLAKE3 digest chained over
//! the previous one, so a consumer ([`LiveView`]) detects a forged,
//! reordered or equivocating stream, and a [`ResumeCursor`] names an exact
//! point to reconnect from. Delivery is credit-based: [`Subscription::poll`]
//! hands out at most as many events as the consumer granted. The undelivered
//! queue and the resume history are both bounded; a consumer that falls
//! past the queue bound, resumes from before the history, or outlives an
//! authority change gets a [`SubEvent::GapReset`] carrying a fresh snapshot
//! instead of unbounded buffering or a silent gap.
//!
//! Results are computed with [`query::run`] under the caller's
//! [`GraphReadPolicy`], so a subscription never sees more than a one-shot
//! query would, and its watermark uses the policy-scoped
//! [`Snapshot::visible_frontier`], so changes in unreadable graphs do not
//! show through it.
//!
//! This first slice re-evaluates the query on each update and diffs the
//! result. Shared incremental views across subscribers with identical
//! visibility, and network transport, are later work under #21460.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use super::cursor::Frontier;
use super::query::{self, GraphReadPolicy, Matched, Profile, Query, QueryError, Snapshot};
use super::term::Term;

const SNAPSHOT_DOMAIN: &str = "id/graph-sub-snapshot/v1";
const BATCH_DOMAIN: &str = "id/graph-sub-batch/v1";

/// Bounds on one subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubConfig {
    /// Credits granted at registration.
    pub initial_credits: u32,
    /// Undelivered events held before the consumer is reset.
    pub max_queued: usize,
    /// Delta batches kept for resume.
    pub retained_batches: usize,
    /// Most rows the full result may hold.
    pub max_rows: usize,
}

impl SubConfig {
    /// Conservative defaults for a first deployment.
    pub const INITIAL: Self = Self {
        initial_credits: 16,
        max_queued: 64,
        retained_batches: 64,
        max_rows: 10_000,
    };
}

/// The causal point an event describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watermark {
    /// The policy-scoped frontier of the snapshot the result was read at.
    pub frontier: Frontier,
    /// The read policy's authority generation.
    pub policy_epoch: u64,
}

/// One result row and every match that supports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveRow {
    /// Projected values, in projection order.
    pub values: Vec<Term>,
    /// Each supporting match (one assertion per pattern), in identity order.
    pub supports: Vec<Vec<Matched>>,
}

/// One change to the result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeltaOp {
    /// A row appeared with these supports.
    Insert {
        /// Projected values.
        values: Vec<Term>,
        /// Its supports.
        supports: Vec<Vec<Matched>>,
    },
    /// A row's last supports went away.
    Retract {
        /// Projected values.
        values: Vec<Term>,
        /// The supports it had.
        removed: Vec<Vec<Matched>>,
    },
    /// A row stayed, with supports added, removed or both.
    Update {
        /// Projected values.
        values: Vec<Term>,
        /// Supports gained.
        added: Vec<Vec<Matched>>,
        /// Supports lost.
        removed: Vec<Vec<Matched>>,
    },
}

/// A point in the event stream: its sequence number and chained digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumeCursor {
    /// Sequence number of the last event received.
    pub seq: u64,
    /// That event's digest.
    pub digest: [u8; 32],
}

/// The full result at one watermark; it starts a new digest chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubSnapshot {
    /// Sequence number of this event.
    pub seq: u64,
    /// The watermark the result was read at.
    pub watermark: Watermark,
    /// Every row, in row-key order.
    pub rows: Vec<LiveRow>,
    /// Digest over the query, sequence number, watermark and rows.
    pub digest: [u8; 32],
}

/// The changes between two watermarks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaBatch {
    /// Sequence number of this event (previous event's plus one).
    pub seq: u64,
    /// Digest of the previous event.
    pub prev_digest: [u8; 32],
    /// The watermark after these changes.
    pub watermark: Watermark,
    /// The changes, in row-key order.
    pub ops: Vec<DeltaOp>,
    /// Digest over the previous digest, sequence number, watermark and ops.
    pub digest: [u8; 32],
}

/// Why the consumer was reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapReason {
    /// More events piled up undelivered than the queue bound allows.
    SlowConsumer,
    /// The read policy's authority changed.
    PolicyEpochBump {
        /// Epoch before.
        from: u64,
        /// Epoch after.
        to: u64,
    },
    /// The resume cursor is older than the retained history.
    ResumeTooOld,
}

/// What a consumer receives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubEvent {
    /// The initial full result.
    Snapshot(SubSnapshot),
    /// Changes since the previous event.
    Delta(DeltaBatch),
    /// Discard local state and start again from this snapshot.
    GapReset {
        /// Why.
        reason: GapReason,
        /// The fresh full result.
        snapshot: SubSnapshot,
    },
}

impl SubEvent {
    /// This event's position in the stream.
    #[must_use]
    pub const fn cursor(&self) -> ResumeCursor {
        match self {
            Self::Snapshot(s) | Self::GapReset { snapshot: s, .. } => ResumeCursor {
                seq: s.seq,
                digest: s.digest,
            },
            Self::Delta(b) => ResumeCursor {
                seq: b.seq,
                digest: b.digest,
            },
        }
    }
}

/// Why a subscription operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubError {
    /// Evaluating the query failed.
    Query(QueryError),
    /// The full result holds more rows than [`SubConfig::max_rows`].
    TooManyRows {
        /// The configured bound.
        limit: usize,
    },
    /// A term could not be encoded.
    Encoding,
    /// A resume cursor names an event this stream never produced, or a
    /// received event does not chain from the previous one.
    CursorMismatch,
}

impl SubError {
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Query(e) => e.class(),
            Self::TooManyRows { .. } => "too_many_rows",
            Self::Encoding => "encoding",
            Self::CursorMismatch => "sub_cursor_mismatch",
        }
    }
}

impl fmt::Display for SubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(e) => write!(f, "subscription query: {e}"),
            Self::TooManyRows { limit } => write!(f, "result exceeds {limit} rows"),
            Self::Encoding => f.write_str("a term could not be encoded"),
            Self::CursorMismatch => f.write_str("event does not chain from the stream"),
        }
    }
}

impl std::error::Error for SubError {}

impl From<QueryError> for SubError {
    fn from(e: QueryError) -> Self {
        Self::Query(e)
    }
}

/// A support's identity: each matched assertion's record digest and index.
type SupportKey = Vec<([u8; 32], u32)>;

/// One row in the materialized result.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ViewRow {
    values: Vec<Term>,
    supports: BTreeMap<SupportKey, Vec<Matched>>,
}

impl ViewRow {
    fn to_live(&self) -> LiveRow {
        LiveRow {
            values: self.values.clone(),
            supports: self.supports.values().cloned().collect(),
        }
    }
}

type View = BTreeMap<Vec<u8>, ViewRow>;

fn support_key(matched: &[Matched]) -> SupportKey {
    matched
        .iter()
        .map(|m| (*m.record.content_id().digest(), m.index))
        .collect()
}

fn row_key(values: &[Term]) -> Result<Vec<u8>, SubError> {
    let mut key = Vec::new();
    for term in values {
        let bytes = term.to_bytes().map_err(|_e| SubError::Encoding)?;
        let len = u32::try_from(bytes.len()).map_err(|_e| SubError::Encoding)?;
        key.extend_from_slice(&len.to_be_bytes());
        key.extend_from_slice(&bytes);
    }
    Ok(key)
}

/// Evaluate `query` to completion, grouping rows by projected values.
fn evaluate(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_rows: usize,
) -> Result<View, SubError> {
    let mut paged = query.clone();
    paged.limit = Some(profile.row_ceiling);
    paged.cursor = None;
    let mut view = View::new();
    let mut seen = 0usize;
    loop {
        let page = query::run(&paged, snapshot, policy, profile)?;
        seen = seen.saturating_add(page.rows.len());
        if seen > max_rows {
            return Err(SubError::TooManyRows { limit: max_rows });
        }
        for row in page.rows {
            let key = row_key(&row.values)?;
            let entry = view.entry(key).or_insert_with(|| ViewRow {
                values: row.values.clone(),
                supports: BTreeMap::new(),
            });
            entry
                .supports
                .insert(support_key(&row.matched), row.matched);
        }
        match page.next_cursor {
            Some(next) if !page.complete => paged.cursor = Some(next),
            _ => return Ok(view),
        }
    }
}

/// Diff two materialized results into ordered operations.
fn diff(old: &View, new: &View) -> Vec<DeltaOp> {
    let mut ops = Vec::new();
    let mut keys: Vec<&Vec<u8>> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        match (old.get(key), new.get(key)) {
            (None, Some(row)) => ops.push(DeltaOp::Insert {
                values: row.values.clone(),
                supports: row.supports.values().cloned().collect(),
            }),
            (Some(row), None) => ops.push(DeltaOp::Retract {
                values: row.values.clone(),
                removed: row.supports.values().cloned().collect(),
            }),
            (Some(before), Some(after)) => {
                let added: Vec<_> = after
                    .supports
                    .iter()
                    .filter(|(k, _)| !before.supports.contains_key(*k))
                    .map(|(_, m)| m.clone())
                    .collect();
                let removed: Vec<_> = before
                    .supports
                    .iter()
                    .filter(|(k, _)| !after.supports.contains_key(*k))
                    .map(|(_, m)| m.clone())
                    .collect();
                if !added.is_empty() || !removed.is_empty() {
                    ops.push(DeltaOp::Update {
                        values: after.values.clone(),
                        added,
                        removed,
                    });
                }
            }
            (None, None) => {}
        }
    }
    ops
}

fn hash_watermark(hasher: &mut blake3::Hasher, watermark: &Watermark) {
    hasher.update(&watermark.frontier.0);
    hasher.update(&watermark.policy_epoch.to_be_bytes());
}

fn hash_supports(hasher: &mut blake3::Hasher, supports: &[Vec<Matched>]) {
    hasher.update(&(supports.len() as u64).to_be_bytes());
    for support in supports {
        hasher.update(&(support.len() as u64).to_be_bytes());
        for (digest, index) in support_key(support) {
            hasher.update(&digest);
            hasher.update(&index.to_be_bytes());
        }
    }
}

fn hash_values(hasher: &mut blake3::Hasher, values: &[Term]) -> Result<(), SubError> {
    let key = row_key(values)?;
    hasher.update(&(key.len() as u64).to_be_bytes());
    hasher.update(&key);
    Ok(())
}

impl SubSnapshot {
    /// Recompute this snapshot's digest for `query_digest`.
    ///
    /// # Errors
    ///
    /// [`SubError::Encoding`] if a term cannot be encoded.
    pub fn compute_digest(&self, query_digest: &[u8; 32]) -> Result<[u8; 32], SubError> {
        let mut hasher = blake3::Hasher::new_derive_key(SNAPSHOT_DOMAIN);
        hasher.update(query_digest);
        hasher.update(&self.seq.to_be_bytes());
        hash_watermark(&mut hasher, &self.watermark);
        hasher.update(&(self.rows.len() as u64).to_be_bytes());
        for row in &self.rows {
            hash_values(&mut hasher, &row.values)?;
            hash_supports(&mut hasher, &row.supports);
        }
        Ok(*hasher.finalize().as_bytes())
    }
}

impl DeltaBatch {
    /// Recompute this batch's digest from its contents.
    ///
    /// # Errors
    ///
    /// [`SubError::Encoding`] if a term cannot be encoded.
    pub fn compute_digest(&self) -> Result<[u8; 32], SubError> {
        let mut hasher = blake3::Hasher::new_derive_key(BATCH_DOMAIN);
        hasher.update(&self.prev_digest);
        hasher.update(&self.seq.to_be_bytes());
        hash_watermark(&mut hasher, &self.watermark);
        hasher.update(&(self.ops.len() as u64).to_be_bytes());
        for op in &self.ops {
            match op {
                DeltaOp::Insert { values, supports } => {
                    hasher.update(&[1]);
                    hash_values(&mut hasher, values)?;
                    hash_supports(&mut hasher, supports);
                }
                DeltaOp::Retract { values, removed } => {
                    hasher.update(&[2]);
                    hash_values(&mut hasher, values)?;
                    hash_supports(&mut hasher, removed);
                }
                DeltaOp::Update {
                    values,
                    added,
                    removed,
                } => {
                    hasher.update(&[3]);
                    hash_values(&mut hasher, values)?;
                    hash_supports(&mut hasher, added);
                    hash_supports(&mut hasher, removed);
                }
            }
        }
        Ok(*hasher.finalize().as_bytes())
    }
}

/// A live query held open across snapshots.
#[derive(Debug, Clone)]
pub struct Subscription {
    query: Query,
    query_digest: [u8; 32],
    config: SubConfig,
    view: View,
    watermark: Watermark,
    /// The current chain's starting snapshot.
    base: ResumeCursor,
    head: ResumeCursor,
    retained: VecDeque<DeltaBatch>,
    queue: VecDeque<SubEvent>,
    credits: u32,
}

impl Subscription {
    /// Register `query` against `snapshot` and queue its initial result.
    ///
    /// The query's own `limit` and `cursor` are ignored: a subscription
    /// covers the whole result, bounded by [`SubConfig::max_rows`].
    ///
    /// # Errors
    ///
    /// [`SubError`] if the query is invalid, unauthorized, over budget or
    /// over the row bound.
    pub fn register(
        query: Query,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
        config: SubConfig,
    ) -> Result<Self, SubError> {
        let view = evaluate(&query, snapshot, policy, profile, config.max_rows)?;
        let watermark = Watermark {
            frontier: snapshot.visible_frontier(policy),
            policy_epoch: policy.authority_generation(),
        };
        let mut sub = Self {
            query_digest: query.digest(),
            query,
            config,
            view,
            watermark,
            base: ResumeCursor {
                seq: 0,
                digest: [0; 32],
            },
            head: ResumeCursor {
                seq: 0,
                digest: [0; 32],
            },
            retained: VecDeque::new(),
            queue: VecDeque::new(),
            credits: config.initial_credits,
        };
        let first = sub.start_chain(1)?;
        sub.queue.push_back(SubEvent::Snapshot(first));
        Ok(sub)
    }

    /// The digest of the subscribed query, which snapshot digests bind.
    #[must_use]
    pub const fn query_digest(&self) -> [u8; 32] {
        self.query_digest
    }

    /// The position of the newest event produced.
    #[must_use]
    pub const fn head(&self) -> ResumeCursor {
        self.head
    }

    /// The watermark of the current result.
    #[must_use]
    pub const fn watermark(&self) -> Watermark {
        self.watermark
    }

    /// Credits not yet spent.
    #[must_use]
    pub const fn credits(&self) -> u32 {
        self.credits
    }

    /// Events produced but not yet delivered.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The current full result, in row-key order.
    #[must_use]
    pub fn rows(&self) -> Vec<LiveRow> {
        self.view.values().map(ViewRow::to_live).collect()
    }

    /// Re-read the query at `snapshot` and queue what changed.
    ///
    /// Nothing is queued when the result is unchanged; the watermark still
    /// advances. A changed authority generation resets the consumer with
    /// [`GapReason::PolicyEpochBump`].
    ///
    /// # Errors
    ///
    /// [`SubError`] if evaluation fails; the subscription is unchanged.
    pub fn update(
        &mut self,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
    ) -> Result<(), SubError> {
        let view = evaluate(&self.query, snapshot, policy, profile, self.config.max_rows)?;
        let watermark = Watermark {
            frontier: snapshot.visible_frontier(policy),
            policy_epoch: policy.authority_generation(),
        };
        if watermark.policy_epoch != self.watermark.policy_epoch {
            let from = self.watermark.policy_epoch;
            self.view = view;
            self.watermark = watermark;
            return self.reset(GapReason::PolicyEpochBump {
                from,
                to: watermark.policy_epoch,
            });
        }
        let ops = diff(&self.view, &view);
        self.view = view;
        self.watermark = watermark;
        if ops.is_empty() {
            return Ok(());
        }
        let mut batch = DeltaBatch {
            seq: self.head.seq + 1,
            prev_digest: self.head.digest,
            watermark,
            ops,
            digest: [0; 32],
        };
        batch.digest = batch.compute_digest()?;
        self.head = ResumeCursor {
            seq: batch.seq,
            digest: batch.digest,
        };
        self.retained.push_back(batch.clone());
        while self.retained.len() > self.config.retained_batches {
            if let Some(expired) = self.retained.pop_front() {
                // A cursor at the dropped batch remains resumable from the
                // batches after it; cursors before it are older than the
                // retained history and must trigger a fresh snapshot.
                self.base = ResumeCursor {
                    seq: expired.seq,
                    digest: expired.digest,
                };
            }
        }
        self.queue.push_back(SubEvent::Delta(batch));
        if self.queue.len() > self.config.max_queued {
            return self.reset(GapReason::SlowConsumer);
        }
        Ok(())
    }

    /// Grant `n` more credits.
    pub const fn grant(&mut self, n: u32) {
        self.credits = self.credits.saturating_add(n);
    }

    /// Deliver queued events, one credit each, oldest first.
    pub fn poll(&mut self) -> Vec<SubEvent> {
        let n = (self.credits as usize).min(self.queue.len());
        self.credits -= u32::try_from(n).unwrap_or(self.credits);
        self.queue.drain(..n).collect()
    }

    /// Reconnect a consumer whose last received event is `cursor`.
    ///
    /// Undelivered events are dropped and the stream is re-queued from
    /// just after `cursor`. A cursor older than the retained history gets
    /// a reset with a fresh snapshot.
    ///
    /// # Errors
    ///
    /// [`SubError::CursorMismatch`] if `cursor` names a position this
    /// stream never produced (a future sequence number, or a known
    /// sequence number with another digest).
    pub fn resume(&mut self, cursor: ResumeCursor) -> Result<(), SubError> {
        if cursor.seq > self.head.seq {
            return Err(SubError::CursorMismatch);
        }
        // The chain base is a valid resume point only while every batch
        // after it is still retained; once the oldest has been pruned,
        // replaying from the base would silently skip it.
        let base_intact = self
            .retained
            .front()
            .map_or(self.head.seq == self.base.seq, |b| {
                b.seq == self.base.seq + 1
            });
        let known = if cursor.seq == self.base.seq && base_intact {
            Some(self.base.digest)
        } else {
            self.retained
                .iter()
                .find(|b| b.seq == cursor.seq)
                .map(|b| b.digest)
        };
        match known {
            Some(digest) if digest == cursor.digest => {
                self.queue = self
                    .retained
                    .iter()
                    .filter(|b| b.seq > cursor.seq)
                    .cloned()
                    .map(SubEvent::Delta)
                    .collect();
                Ok(())
            }
            Some(_) => Err(SubError::CursorMismatch),
            // Older than the current chain, or pruned from the history.
            None => self.reset(GapReason::ResumeTooOld),
        }
    }

    /// Start a new chain at `seq` from the current view.
    fn start_chain(&mut self, seq: u64) -> Result<SubSnapshot, SubError> {
        let mut snapshot = SubSnapshot {
            seq,
            watermark: self.watermark,
            rows: self.rows(),
            digest: [0; 32],
        };
        snapshot.digest = snapshot.compute_digest(&self.query_digest)?;
        let cursor = ResumeCursor {
            seq,
            digest: snapshot.digest,
        };
        self.base = cursor;
        self.head = cursor;
        self.retained.clear();
        Ok(snapshot)
    }

    fn reset(&mut self, reason: GapReason) -> Result<(), SubError> {
        let snapshot = self.start_chain(self.head.seq + 1)?;
        self.queue.clear();
        self.queue
            .push_back(SubEvent::GapReset { reason, snapshot });
        Ok(())
    }
}

/// A consumer's copy of the result, kept by applying events in order.
#[derive(Debug, Clone)]
pub struct LiveView {
    query_digest: [u8; 32],
    rows: BTreeMap<Vec<u8>, ViewRow>,
    cursor: Option<ResumeCursor>,
    watermark: Option<Watermark>,
}

impl LiveView {
    /// An empty view for the query with `query_digest`.
    #[must_use]
    pub const fn new(query_digest: [u8; 32]) -> Self {
        Self {
            query_digest,
            rows: BTreeMap::new(),
            cursor: None,
            watermark: None,
        }
    }

    /// The position of the last applied event, to resume from.
    #[must_use]
    pub const fn cursor(&self) -> Option<ResumeCursor> {
        self.cursor
    }

    /// The watermark of the last applied event.
    #[must_use]
    pub const fn watermark(&self) -> Option<Watermark> {
        self.watermark
    }

    /// The current rows, in row-key order.
    #[must_use]
    pub fn rows(&self) -> Vec<LiveRow> {
        self.rows.values().map(ViewRow::to_live).collect()
    }

    /// Apply one event after checking that it chains from the last.
    ///
    /// # Errors
    ///
    /// [`SubError::CursorMismatch`] if a snapshot's digest is wrong, or a
    /// batch does not follow the last applied event, or its digest does
    /// not match its contents. The view is unchanged on error.
    pub fn apply(&mut self, event: &SubEvent) -> Result<(), SubError> {
        match event {
            SubEvent::Snapshot(s) | SubEvent::GapReset { snapshot: s, .. } => {
                if s.compute_digest(&self.query_digest)? != s.digest {
                    return Err(SubError::CursorMismatch);
                }
                if self.cursor.is_some_and(|c| s.seq <= c.seq) {
                    return Err(SubError::CursorMismatch);
                }
                let mut rows = BTreeMap::new();
                for row in &s.rows {
                    rows.insert(row_key(&row.values)?, from_live(row));
                }
                self.rows = rows;
                self.cursor = Some(ResumeCursor {
                    seq: s.seq,
                    digest: s.digest,
                });
                self.watermark = Some(s.watermark);
            }
            SubEvent::Delta(b) => {
                let Some(cursor) = self.cursor else {
                    return Err(SubError::CursorMismatch);
                };
                if b.seq != cursor.seq + 1
                    || b.prev_digest != cursor.digest
                    || b.compute_digest()? != b.digest
                {
                    return Err(SubError::CursorMismatch);
                }
                let mut rows = self.rows.clone();
                for op in &b.ops {
                    apply_op(&mut rows, op)?;
                }
                self.rows = rows;
                self.cursor = Some(ResumeCursor {
                    seq: b.seq,
                    digest: b.digest,
                });
                self.watermark = Some(b.watermark);
            }
        }
        Ok(())
    }
}

fn from_live(row: &LiveRow) -> ViewRow {
    ViewRow {
        values: row.values.clone(),
        supports: row
            .supports
            .iter()
            .map(|m| (support_key(m), m.clone()))
            .collect(),
    }
}

fn apply_op(rows: &mut View, op: &DeltaOp) -> Result<(), SubError> {
    match op {
        DeltaOp::Insert { values, supports } => {
            let key = row_key(values)?;
            if rows.contains_key(&key) || supports.is_empty() {
                return Err(SubError::CursorMismatch);
            }
            rows.insert(
                key,
                from_live(&LiveRow {
                    values: values.clone(),
                    supports: supports.clone(),
                }),
            );
        }
        DeltaOp::Retract { values, removed } => {
            let key = row_key(values)?;
            let row = rows.remove(&key).ok_or(SubError::CursorMismatch)?;
            let gone: Vec<_> = removed.iter().map(|m| support_key(m)).collect();
            if row.supports.keys().cloned().collect::<Vec<_>>() != gone {
                return Err(SubError::CursorMismatch);
            }
        }
        DeltaOp::Update {
            values,
            added,
            removed,
        } => {
            let key = row_key(values)?;
            let row = rows.get_mut(&key).ok_or(SubError::CursorMismatch)?;
            for m in removed {
                row.supports
                    .remove(&support_key(m))
                    .ok_or(SubError::CursorMismatch)?;
            }
            for m in added {
                if row.supports.insert(support_key(m), m.clone()).is_some() {
                    return Err(SubError::CursorMismatch);
                }
            }
            if row.supports.is_empty() {
                return Err(SubError::CursorMismatch);
            }
        }
    }
    Ok(())
}
