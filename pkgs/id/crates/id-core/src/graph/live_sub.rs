//! `GraphSub` v1 core: live graph query subscriptions with causal
//! watermarks, attributed-support deltas, digest-chained resume
//! cursors and credit-based backpressure (first slice of #21460).
//!
//! Design: `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`
//! §1.2, "Live Graph Query Subscription (`GraphSub v1`)". This module is
//! the pure, I/O-free state machine; carriers, the query IR and the
//! `GraphIndex` wiring come in later slices. It pins:
//!
//! - **Views partitioned by security boundary.** A [`LiveSubHost`]
//!   keeps one materialized view per [`VisKey`], and a commit to one
//!   view reaches only the subscribers registered on that exact key, so
//!   two scopes never share rows or deltas.
//! - **Attributed support.** Every row carries the set of
//!   [`Support`]s (signed assertions) behind it. Withdrawing one of
//!   several supports emits [`DeltaOp::Update`] with the shrunken set;
//!   only the last support's withdrawal emits [`DeltaOp::Retract`].
//! - **Causal watermarks, never clocks.** A [`CausalWatermark`] is the
//!   view's store epoch, batch sequence, the digest of the last batch,
//!   and the policy epoch. Each [`DeltaBatch`] names the digest of the
//!   batch before it, so a resume cursor whose digest disagrees with the
//!   view's history fails closed with [`SubError::CursorMismatch`]
//!   (equivocation evidence), and [`CursorTracker`] lets a client detect
//!   a forked or reordered stream the same way.
//! - **Credits and a bounded ring.** A delivered batch costs one credit.
//!   Undelivered batches wait in a ring of at most
//!   [`HostConfig::ring_cap`] batches; overflowing it drops the ring and
//!   puts the subscription in [`SubEvent::GapReset`], which requires a
//!   fresh snapshot. Nothing is dropped silently and memory stays
//!   bounded.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Domain prefix of a delta batch digest.
pub const BATCH_DIGEST_DOMAIN: &[u8] = b"id/graph-sub/v1/batch\0";

/// Domain prefix for advancing a view's head digest when clearing it.
pub const CLEAR_VIEW_DIGEST_DOMAIN: &[u8] = b"id/graph-sub/v1/clear-view\0";

/// The hash of a visibility scope (capability scope, writer set and
/// policy). Subscribers share a view only under the identical key.
pub type VisKey = [u8; 32];

/// A delta batch together with its digest: the unit the view's
/// history stores and [`View::apply_batch`] hands back.
type BatchWithDigest = (Arc<DeltaBatch>, [u8; 32]);

/// A subscription handle.
pub type SubId = u64;

/// One signed assertion supporting a row: the envelope that carries it
/// and the assertion's index within that envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    /// The supporting envelope's ID.
    pub envelope: [u8; 32],
    /// The assertion's index in the envelope.
    pub index: u32,
}

/// A materialized row, as a snapshot page carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The row key.
    pub key: Vec<u8>,
    /// The row's current value.
    pub value: Vec<u8>,
    /// Every visible support, sorted.
    pub support: Vec<Support>,
}

/// One input change committed to a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// An assertion that `key` has `value`, supported by `support`.
    Assert {
        /// The row key.
        key: Vec<u8>,
        /// The asserted value.
        value: Vec<u8>,
        /// The supporting assertion.
        support: Support,
    },
    /// `support` no longer supports `key` (retracted, or its author left
    /// the writer set).
    Withdraw {
        /// The row key.
        key: Vec<u8>,
        /// The withdrawn assertion.
        support: Support,
    },
}

/// One output delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeltaOp {
    /// `+Insert`: a row became visible.
    Insert {
        /// The row key.
        key: Vec<u8>,
        /// Its value.
        value: Vec<u8>,
        /// Its supports.
        support: Vec<Support>,
    },
    /// `-Retract`: the row's last visible support went away.
    Retract {
        /// The row key.
        key: Vec<u8>,
        /// The supports removed with it.
        removed: Vec<Support>,
    },
    /// `~Update`: the value or the support set changed, and the row is
    /// still visible.
    Update {
        /// The row key.
        key: Vec<u8>,
        /// The value before.
        old: Vec<u8>,
        /// The value after.
        new: Vec<u8>,
        /// The supports after.
        support: Vec<Support>,
    },
}

/// A resume point: never a wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CausalWatermark {
    /// The view's store epoch; a restarted store starts a new one.
    pub store_epoch: u64,
    /// The sequence of the last applied batch, 0 at genesis.
    pub log_seq: u64,
    /// The digest of the last applied batch, zero at genesis.
    pub prev_delta_digest: [u8; 32],
    /// The view's policy epoch.
    pub policy_epoch: u64,
}

/// One commit's deltas, chained to the batch before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeltaBatch {
    /// This batch's sequence in its view (1 for the first).
    pub seq: u64,
    /// The digest of batch `seq - 1`, zero for the first.
    pub prev_batch_digest: [u8; 32],
    /// The view's store epoch.
    pub store_epoch: u64,
    /// The view's policy epoch.
    pub policy_epoch: u64,
    /// The deltas, in commit order. Cohort subscribers share this
    /// immutable backing array when the batch is queued for delivery.
    pub ops: Vec<DeltaOp>,
}

impl DeltaBatch {
    /// The batch digest: BLAKE3 over the domain and the batch's postcard
    /// bytes.
    ///
    /// # Errors
    ///
    /// [`SubError::Encode`] if serialization fails.
    pub fn digest(&self) -> Result<[u8; 32], SubError> {
        let bytes = postcard::to_allocvec(self).map_err(|err| SubError::Encode(err.to_string()))?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(BATCH_DIGEST_DOMAIN);
        hasher.update(&bytes);
        Ok(*hasher.finalize().as_bytes())
    }

    /// The watermark after applying this batch.
    ///
    /// # Errors
    ///
    /// [`SubError::Encode`] if serialization fails.
    pub fn watermark_after(&self) -> Result<CausalWatermark, SubError> {
        Ok(CausalWatermark {
            store_epoch: self.store_epoch,
            log_seq: self.seq,
            prev_delta_digest: self.digest()?,
            policy_epoch: self.policy_epoch,
        })
    }
}

/// Why a subscription needs a fresh snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GapReason {
    /// The subscriber fell behind and its ring overflowed.
    Overflow,
    /// The view's policy epoch changed.
    PolicyEpoch,
}

/// Why a subscription ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndReason {
    /// The subscriber's capability was revoked.
    Revoked,
    /// The subscriber cancelled.
    Cancelled,
}

/// What one [`LiveSubHost::poll`] hands a subscriber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubEvent {
    /// One snapshot page, as of `watermark`. `reset` is true when a
    /// resume could not be honoured and this snapshot replaces it.
    SnapshotPage {
        /// The page's rows, in key order.
        rows: Vec<Row>,
        /// The snapshot's watermark.
        watermark: CausalWatermark,
        /// Whether this is the last page.
        complete: bool,
        /// Whether this snapshot replaces a refused resume.
        reset: bool,
    },
    /// A resume was honoured: deltas follow from `from_seq + 1`.
    Resumed {
        /// The sequence the subscriber resumed after.
        from_seq: u64,
    },
    /// One delta batch, which cost one credit.
    Delta {
        /// A reference to the batch shared by this view's subscribers.
        batch: Arc<DeltaBatch>,
        /// Credits left after this delivery.
        credits_remaining: u64,
    },
    /// Nothing pending; the subscriber is current as of `watermark`.
    Heartbeat {
        /// The view's head.
        watermark: CausalWatermark,
    },
    /// Batches are pending but the subscriber has no credits.
    Stalled {
        /// Batches waiting in the ring.
        pending: usize,
    },
    /// The subscription must take a fresh snapshot
    /// ([`LiveSubHost::resnapshot`]).
    GapReset {
        /// Why.
        reason: GapReason,
    },
    /// The subscription has ended.
    Terminated {
        /// Why.
        reason: EndReason,
    },
}

/// Why a subscription call was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SubError {
    /// No such subscription.
    #[error("unknown subscription {0}")]
    UnknownSub(SubId),
    /// The cursor's digest disagrees with the view's history at its
    /// sequence: a forgery or equivocation, never re-anchored.
    #[error("cursor digest does not match the view at sequence {0}")]
    CursorMismatch(u64),
    /// The cursor is past the view's head.
    #[error("cursor at sequence {cursor} is past the head {head}")]
    CursorAhead {
        /// The cursor's sequence.
        cursor: u64,
        /// The view's head.
        head: u64,
    },
    /// A snapshot page must hold at least one row.
    #[error("snapshot pages must hold at least one row")]
    EmptyPage,
    /// Serialization failed.
    #[error("encode: {0}")]
    Encode(String),
}

/// Host limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostConfig {
    /// This store's epoch; resume cursors from another epoch re-snapshot.
    pub store_epoch: u64,
    /// Batches each view retains for resume.
    pub retention: usize,
    /// Undelivered batches each subscriber may hold before a gap reset.
    pub ring_cap: usize,
}

/// A subscription request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    /// The visibility scope, already derived from the verified
    /// capability proof and writer set.
    pub vis_key: VisKey,
    /// Batches the subscriber accepts before granting more.
    pub initial_credits: u64,
    /// Where to resume, if the subscriber has a watermark.
    pub resume: Option<CausalWatermark>,
    /// Rows per snapshot page.
    pub page_rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ViewRow {
    value: Vec<u8>,
    support: BTreeSet<Support>,
}

#[derive(Debug, Default, Clone)]
struct View {
    rows: BTreeMap<Vec<u8>, ViewRow>,
    head_seq: u64,
    head_digest: [u8; 32],
    policy_epoch: u64,
    history: VecDeque<BatchWithDigest>,
    subscribers: BTreeSet<SubId>,
}

impl View {
    const fn watermark(&self, store_epoch: u64) -> CausalWatermark {
        CausalWatermark {
            store_epoch,
            log_seq: self.head_seq,
            prev_delta_digest: self.head_digest,
            policy_epoch: self.policy_epoch,
        }
    }

    fn snapshot(&self) -> Vec<Row> {
        self.rows
            .iter()
            .map(|(key, row)| Row {
                key: key.clone(),
                value: row.value.clone(),
                support: row.support.iter().copied().collect(),
            })
            .collect()
    }

    fn apply(&mut self, change: Change) -> Option<DeltaOp> {
        match change {
            Change::Assert {
                key,
                value,
                support,
            } => match self.rows.get_mut(&key) {
                None => {
                    self.rows.insert(
                        key.clone(),
                        ViewRow {
                            value: value.clone(),
                            support: BTreeSet::from([support]),
                        },
                    );
                    Some(DeltaOp::Insert {
                        key,
                        value,
                        support: vec![support],
                    })
                }
                Some(row) => {
                    let added = row.support.insert(support);
                    if !added && row.value == value {
                        return None;
                    }
                    let old = std::mem::replace(&mut row.value, value);
                    Some(DeltaOp::Update {
                        key,
                        old,
                        new: row.value.clone(),
                        support: row.support.iter().copied().collect(),
                    })
                }
            },
            Change::Withdraw { key, support } => {
                let row = self.rows.get_mut(&key)?;
                if !row.support.remove(&support) {
                    return None;
                }
                if row.support.is_empty() {
                    self.rows.remove(&key);
                    return Some(DeltaOp::Retract {
                        key,
                        removed: vec![support],
                    });
                }
                Some(DeltaOp::Update {
                    key,
                    old: row.value.clone(),
                    new: row.value.clone(),
                    support: row.support.iter().copied().collect(),
                })
            }
        }
    }

    fn apply_batch(
        &mut self,
        store_epoch: u64,
        retention: usize,
        changes: Vec<Change>,
    ) -> Result<Option<BatchWithDigest>, SubError> {
        let ops: Vec<DeltaOp> = changes.into_iter().filter_map(|c| self.apply(c)).collect();
        if ops.is_empty() {
            return Ok(None);
        }
        let batch = Arc::new(DeltaBatch {
            seq: self.head_seq + 1,
            prev_batch_digest: self.head_digest,
            store_epoch,
            policy_epoch: self.policy_epoch,
            ops,
        });
        let digest = batch.digest()?;
        self.head_seq = batch.seq;
        self.head_digest = digest;
        self.history.push_back((Arc::clone(&batch), digest));
        while self.history.len() > retention {
            self.history.pop_front();
        }
        Ok(Some((batch, digest)))
    }
}

#[derive(Debug)]
enum Phase {
    Snapshot {
        rows: Vec<Row>,
        next: usize,
        watermark: CausalWatermark,
        reset: bool,
    },
    Live,
    Gap(GapReason),
    Ended(EndReason),
}

#[derive(Debug)]
struct Subscriber {
    vis_key: VisKey,
    credits: u64,
    page_rows: usize,
    ring: VecDeque<Arc<DeltaBatch>>,
    phase: Phase,
    resumed: Option<u64>,
}

/// The host side of `GraphSub` v1: views per [`VisKey`] and their
/// subscribers.
#[derive(Debug)]
pub struct LiveSubHost {
    config: HostConfig,
    views: HashMap<VisKey, View>,
    subs: BTreeMap<SubId, Subscriber>,
    next_sub: SubId,
}

impl LiveSubHost {
    /// An empty host.
    #[must_use]
    pub fn new(config: HostConfig) -> Self {
        Self {
            config,
            views: HashMap::new(),
            subs: BTreeMap::new(),
            next_sub: 1,
        }
    }

    /// The head watermark of a view (genesis for a view never written).
    #[must_use]
    pub fn head(&self, vis_key: &VisKey) -> CausalWatermark {
        self.views.get(vis_key).map_or(
            CausalWatermark {
                store_epoch: self.config.store_epoch,
                log_seq: 0,
                prev_delta_digest: [0; 32],
                policy_epoch: 0,
            },
            |view| view.watermark(self.config.store_epoch),
        )
    }

    /// Registers a subscription. A valid resume cursor inside the
    /// retained history resumes with the batches after it; a cursor from
    /// another store or policy epoch, or below retention, takes a fresh
    /// snapshot marked `reset`.
    ///
    /// # Errors
    ///
    /// [`SubError::CursorMismatch`] and [`SubError::CursorAhead`] fail
    /// closed with no subscription created; [`SubError::EmptyPage`] for
    /// a page size of 0.
    pub fn register(&mut self, request: Registration) -> Result<SubId, SubError> {
        if request.page_rows == 0 {
            return Err(SubError::EmptyPage);
        }
        let store_epoch = self.config.store_epoch;
        let view = self.views.entry(request.vis_key).or_default();
        let replay = request
            .resume
            .map(|cursor| resume_from(view, store_epoch, &cursor))
            .transpose()?
            .flatten();
        let (phase, ring, resumed) = match replay {
            Some(batches) if batches.len() <= self.config.ring_cap => (
                Phase::Live,
                batches,
                Some(request.resume.map_or(0, |c| c.log_seq)),
            ),
            _ => (
                Phase::Snapshot {
                    rows: view.snapshot(),
                    next: 0,
                    watermark: view.watermark(store_epoch),
                    reset: request.resume.is_some(),
                },
                VecDeque::new(),
                None,
            ),
        };
        let id = self.next_sub;
        self.next_sub += 1;
        view.subscribers.insert(id);
        self.subs.insert(
            id,
            Subscriber {
                vis_key: request.vis_key,
                credits: request.initial_credits,
                page_rows: request.page_rows,
                ring,
                phase,
                resumed,
            },
        );
        Ok(id)
    }

    /// Validates `request` against the view state that would exist after
    /// syncing `request.vis_key` to `policy_epoch` and applying `changes`,
    /// without mutating `self`.
    ///
    /// # Errors
    ///
    /// Same errors as [`Self::register`] (and [`SubError::Encode`] if a
    /// candidate batch cannot be hashed).
    pub fn preview_register(
        &self,
        request: &Registration,
        policy_epoch: u64,
        changes: &[Change],
        initial_seed: bool,
        policy_reset: bool,
    ) -> Result<(), SubError> {
        if request.page_rows == 0 {
            return Err(SubError::EmptyPage);
        }
        let Some(cursor) = request.resume else {
            return Ok(());
        };
        let mut view = self
            .views
            .get(&request.vis_key)
            .cloned()
            .unwrap_or_default();
        if initial_seed && view.policy_epoch != policy_epoch {
            view.policy_epoch = policy_epoch;
            view.history.clear();
        }
        let _ = view.apply_batch(
            self.config.store_epoch,
            self.config.retention,
            changes.to_vec(),
        )?;
        if policy_reset && view.policy_epoch != policy_epoch {
            view.policy_epoch = policy_epoch;
            view.history.clear();
        }
        let _ = resume_from(&view, self.config.store_epoch, &cursor)?;
        Ok(())
    }

    /// Applies one commit to a view and queues the resulting batch for
    /// that view's subscribers only. Returns the new head, or `None`
    /// when the commit changed nothing visible.
    ///
    /// # Errors
    ///
    /// [`SubError::Encode`] if the batch cannot be hashed.
    pub fn commit(
        &mut self,
        vis_key: VisKey,
        changes: Vec<Change>,
    ) -> Result<Option<CausalWatermark>, SubError> {
        let store_epoch = self.config.store_epoch;
        let view = self.views.entry(vis_key).or_default();
        let Some((batch, _)) = view.apply_batch(store_epoch, self.config.retention, changes)?
        else {
            return Ok(None);
        };
        for id in &view.subscribers {
            if let Some(sub) = self.subs.get_mut(id) {
                enqueue(sub, &batch, self.config.ring_cap);
            }
        }
        Ok(Some(view.watermark(store_epoch)))
    }

    /// Bumps a view's policy epoch: every live subscriber of the view
    /// must re-snapshot under the new policy.
    pub fn bump_policy_epoch(&mut self, vis_key: &VisKey) {
        let Some(view) = self.views.get_mut(vis_key) else {
            return;
        };
        view.policy_epoch += 1;
        view.history.clear();
        for id in &view.subscribers {
            if let Some(sub) = self.subs.get_mut(id)
                && !matches!(sub.phase, Phase::Ended(_))
            {
                sub.ring.clear();
                sub.resumed = None;
                sub.phase = Phase::Gap(GapReason::PolicyEpoch);
            }
        }
    }

    /// Synchronizes a view's policy epoch to `epoch`.
    ///
    /// When the view does not yet exist or is empty with zero subscribers and
    /// zero committed sequence, sets `view.policy_epoch = epoch` cleanly without
    /// emitting a gap reset. When `view.policy_epoch != epoch` on an existing
    /// view, updates `view.policy_epoch = epoch`, clears retained history and
    /// subscriber rings, and puts non-ended subscribers into
    /// [`GapReason::PolicyEpoch`].
    pub fn sync_policy_epoch(&mut self, vis_key: &VisKey, epoch: u64) {
        let Some(view) = self.views.get_mut(vis_key) else {
            self.views.insert(
                *vis_key,
                View {
                    policy_epoch: epoch,
                    ..View::default()
                },
            );
            return;
        };
        if view.policy_epoch == epoch {
            return;
        }
        view.policy_epoch = epoch;
        if view.head_seq == 0 && view.rows.is_empty() && view.subscribers.is_empty() {
            return;
        }
        view.history.clear();
        for id in &view.subscribers {
            if let Some(sub) = self.subs.get_mut(id)
                && !matches!(sub.phase, Phase::Ended(_))
            {
                sub.ring.clear();
                sub.resumed = None;
                sub.phase = Phase::Gap(GapReason::PolicyEpoch);
            }
        }
    }

    /// Clears a view's materialized rows and retained history while keeping its
    /// sequence counter monotonic.
    ///
    /// Called when a visibility key's feed is revoked or unregistered so later
    /// re-registration starts from empty view state (preventing stale rows from
    /// leaking across revocations or epochs) and pre-revocation resume cursors
    /// cannot silently resume across the clear boundary, even if the next seed
    /// is empty at the same policy epoch. Any non-ended subscribers still
    /// attached to the view are put into [`GapReason::PolicyEpoch`].
    pub fn clear_view(&mut self, vis_key: &VisKey) {
        let Some(view) = self.views.get_mut(vis_key) else {
            return;
        };
        view.rows.clear();
        view.history.clear();
        view.policy_epoch = view.policy_epoch.saturating_add(1);
        view.head_seq = view.head_seq.saturating_add(1);
        let mut hasher = blake3::Hasher::new();
        hasher.update(CLEAR_VIEW_DIGEST_DOMAIN);
        hasher.update(vis_key);
        hasher.update(&view.head_seq.to_le_bytes());
        hasher.update(&view.head_digest);
        hasher.update(&view.policy_epoch.to_le_bytes());
        view.head_digest = *hasher.finalize().as_bytes();
        for id in &view.subscribers {
            if let Some(sub) = self.subs.get_mut(id)
                && !matches!(sub.phase, Phase::Ended(_))
            {
                sub.ring.clear();
                sub.resumed = None;
                sub.phase = Phase::Gap(GapReason::PolicyEpoch);
            }
        }
    }

    /// Adds credits to a subscription.
    ///
    /// # Errors
    ///
    /// [`SubError::UnknownSub`].
    pub fn grant_credits(&mut self, id: SubId, credits: u64) -> Result<(), SubError> {
        let sub = self.subs.get_mut(&id).ok_or(SubError::UnknownSub(id))?;
        sub.credits = sub.credits.saturating_add(credits);
        Ok(())
    }

    /// Ends a subscription; its next poll reports why.
    ///
    /// # Errors
    ///
    /// [`SubError::UnknownSub`].
    pub fn end(&mut self, id: SubId, reason: EndReason) -> Result<(), SubError> {
        let sub = self.subs.get_mut(&id).ok_or(SubError::UnknownSub(id))?;
        sub.ring.clear();
        sub.phase = Phase::Ended(reason);
        if let Some(view) = self.views.get_mut(&sub.vis_key) {
            view.subscribers.remove(&id);
        }
        Ok(())
    }

    /// Forgets an ended subscription, freeing its state. Returns
    /// whether it was removed; a live subscription is kept.
    pub fn release(&mut self, id: SubId) -> bool {
        if self
            .subs
            .get(&id)
            .is_some_and(|sub| matches!(sub.phase, Phase::Ended(_)))
        {
            self.subs.remove(&id);
            return true;
        }
        false
    }

    /// Restarts a gapped subscription from a fresh snapshot at the
    /// view's head.
    ///
    /// # Errors
    ///
    /// [`SubError::UnknownSub`].
    pub fn resnapshot(&mut self, id: SubId) -> Result<(), SubError> {
        let sub = self.subs.get_mut(&id).ok_or(SubError::UnknownSub(id))?;
        if matches!(sub.phase, Phase::Ended(_)) {
            return Ok(());
        }
        let store_epoch = self.config.store_epoch;
        let view = self.views.entry(sub.vis_key).or_default();
        sub.ring.clear();
        sub.resumed = None;
        sub.phase = Phase::Snapshot {
            rows: view.snapshot(),
            next: 0,
            watermark: view.watermark(store_epoch),
            reset: true,
        };
        Ok(())
    }

    /// The subscriber's next event. Snapshot pages cost no credits; each
    /// delta batch costs one.
    ///
    /// # Errors
    ///
    /// [`SubError::UnknownSub`].
    pub fn poll(&mut self, id: SubId) -> Result<SubEvent, SubError> {
        let head = self
            .subs
            .get(&id)
            .map(|sub| self.head(&sub.vis_key))
            .ok_or(SubError::UnknownSub(id))?;
        let sub = self.subs.get_mut(&id).ok_or(SubError::UnknownSub(id))?;
        match &mut sub.phase {
            Phase::Ended(reason) => Ok(SubEvent::Terminated { reason: *reason }),
            Phase::Gap(reason) => Ok(SubEvent::GapReset { reason: *reason }),
            Phase::Snapshot {
                rows,
                next,
                watermark,
                reset,
            } => {
                let end = (*next + sub.page_rows).min(rows.len());
                let page = rows[*next..end].to_vec();
                *next = end;
                let complete = end == rows.len();
                let event = SubEvent::SnapshotPage {
                    rows: page,
                    watermark: *watermark,
                    complete,
                    reset: *reset,
                };
                if complete {
                    sub.phase = Phase::Live;
                }
                Ok(event)
            }
            Phase::Live => {
                if let Some(from_seq) = sub.resumed.take() {
                    return Ok(SubEvent::Resumed { from_seq });
                }
                if sub.ring.is_empty() {
                    return Ok(SubEvent::Heartbeat { watermark: head });
                }
                if sub.credits == 0 {
                    return Ok(SubEvent::Stalled {
                        pending: sub.ring.len(),
                    });
                }
                let Some(batch) = sub.ring.pop_front() else {
                    return Ok(SubEvent::Heartbeat { watermark: head });
                };
                sub.credits -= 1;
                Ok(SubEvent::Delta {
                    batch,
                    credits_remaining: sub.credits,
                })
            }
        }
    }
}

fn enqueue(sub: &mut Subscriber, batch: &Arc<DeltaBatch>, ring_cap: usize) {
    if matches!(sub.phase, Phase::Gap(_) | Phase::Ended(_)) {
        return;
    }
    if sub.ring.len() >= ring_cap {
        sub.ring.clear();
        sub.resumed = None;
        sub.phase = Phase::Gap(GapReason::Overflow);
        return;
    }
    sub.ring.push_back(Arc::clone(batch));
}

/// Validates a resume cursor against a view. `Ok(Some(batches))` is the
/// replay after the cursor; `Ok(None)` means a snapshot is required.
fn resume_from(
    view: &View,
    store_epoch: u64,
    cursor: &CausalWatermark,
) -> Result<Option<VecDeque<Arc<DeltaBatch>>>, SubError> {
    if cursor.store_epoch != store_epoch || cursor.policy_epoch != view.policy_epoch {
        return Ok(None);
    }
    if cursor.log_seq > view.head_seq {
        return Err(SubError::CursorAhead {
            cursor: cursor.log_seq,
            head: view.head_seq,
        });
    }
    let expected = if cursor.log_seq == view.head_seq {
        Some(view.head_digest)
    } else if cursor.log_seq == 0 {
        Some([0; 32])
    } else {
        view.history
            .iter()
            .find(|(batch, _)| batch.seq == cursor.log_seq)
            .map(|(_, digest)| *digest)
    };
    let Some(expected) = expected else {
        // Below retention: the digest cannot be checked, so re-snapshot.
        return Ok(None);
    };
    if expected != cursor.prev_delta_digest {
        return Err(SubError::CursorMismatch(cursor.log_seq));
    }
    let replay: VecDeque<Arc<DeltaBatch>> = view
        .history
        .iter()
        .filter(|(batch, _)| batch.seq > cursor.log_seq)
        .map(|(batch, _)| Arc::clone(batch))
        .collect();
    let first_needed = cursor.log_seq + 1;
    if cursor.log_seq < view.head_seq && replay.front().is_none_or(|b| b.seq != first_needed) {
        return Ok(None);
    }
    Ok(Some(replay))
}

/// The client half: follows a stream from a watermark and refuses a
/// batch that does not extend it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorTracker {
    watermark: CausalWatermark,
}

impl CursorTracker {
    /// Starts tracking from a snapshot's (or a saved) watermark.
    #[must_use]
    pub const fn new(watermark: CausalWatermark) -> Self {
        Self { watermark }
    }

    /// The watermark to save for a later resume.
    #[must_use]
    pub const fn watermark(&self) -> CausalWatermark {
        self.watermark
    }

    /// Accepts the next batch.
    ///
    /// # Errors
    ///
    /// [`SubError::CursorMismatch`] when the batch is not the next one
    /// after the tracked watermark (wrong sequence, wrong predecessor
    /// digest, or another epoch).
    pub fn accept(&mut self, batch: &DeltaBatch) -> Result<(), SubError> {
        let w = &self.watermark;
        if batch.seq != w.log_seq + 1
            || batch.prev_batch_digest != w.prev_delta_digest
            || batch.store_epoch != w.store_epoch
            || batch.policy_epoch != w.policy_epoch
        {
            return Err(SubError::CursorMismatch(batch.seq));
        }
        self.watermark = batch.watermark_after()?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct LegacyDeltaBatch {
        seq: u64,
        prev_batch_digest: [u8; 32],
        store_epoch: u64,
        policy_epoch: u64,
        ops: Vec<DeltaOp>,
    }

    const KEY_A: VisKey = [0xA; 32];
    const KEY_B: VisKey = [0xB; 32];

    fn config() -> HostConfig {
        HostConfig {
            store_epoch: 7,
            retention: 8,
            ring_cap: 4,
        }
    }

    fn sup(n: u8) -> Support {
        Support {
            envelope: [n; 32],
            index: u32::from(n),
        }
    }

    fn assert_row(key: &str, value: &str, n: u8) -> Change {
        Change::Assert {
            key: key.as_bytes().to_vec(),
            value: value.as_bytes().to_vec(),
            support: sup(n),
        }
    }

    fn withdraw(key: &str, n: u8) -> Change {
        Change::Withdraw {
            key: key.as_bytes().to_vec(),
            support: sup(n),
        }
    }

    fn reg(vis_key: VisKey, credits: u64) -> Registration {
        Registration {
            vis_key,
            initial_credits: credits,
            resume: None,
            page_rows: 2,
        }
    }

    /// Drains snapshot pages, returning the rows and the watermark.
    fn snapshot(host: &mut LiveSubHost, id: SubId) -> (Vec<Row>, CausalWatermark, bool) {
        let mut rows = Vec::new();
        loop {
            match host.poll(id).unwrap() {
                SubEvent::SnapshotPage {
                    rows: page,
                    watermark,
                    complete,
                    reset,
                } => {
                    rows.extend(page);
                    if complete {
                        return (rows, watermark, reset);
                    }
                }
                other => panic!("expected a snapshot page, got {other:?}"),
            }
        }
    }

    fn next_delta(host: &mut LiveSubHost, id: SubId) -> Arc<DeltaBatch> {
        match host.poll(id).unwrap() {
            SubEvent::Delta { batch, .. } => batch,
            other => panic!("expected a delta, got {other:?}"),
        }
    }

    #[test]
    fn snapshot_is_paged_in_key_order_at_a_watermark() {
        let mut host = LiveSubHost::new(config());
        host.commit(
            KEY_A,
            vec![
                assert_row("c", "3", 3),
                assert_row("a", "1", 1),
                assert_row("b", "2", 2),
            ],
        )
        .unwrap();
        let id = host.register(reg(KEY_A, 4)).unwrap();
        let first = host.poll(id).unwrap();
        let SubEvent::SnapshotPage { rows, complete, .. } = first else {
            panic!("expected a page");
        };
        assert_eq!(rows.len(), 2);
        assert!(!complete);
        let SubEvent::SnapshotPage {
            rows: rest,
            watermark,
            complete,
            reset,
        } = host.poll(id).unwrap()
        else {
            panic!("expected a page");
        };
        assert!(complete);
        assert!(!reset);
        let keys: Vec<Vec<u8>> = rows.iter().chain(&rest).map(|r| r.key.clone()).collect();
        assert_eq!(keys, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
        assert_eq!(watermark, host.head(&KEY_A));
        assert_eq!(watermark.log_seq, 1);
        assert_eq!(watermark.store_epoch, 7);
        assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
    }

    #[test]
    fn removing_one_of_two_supports_updates_and_only_the_last_retracts() {
        let mut host = LiveSubHost::new(config());
        let id = host.register(reg(KEY_A, 10)).unwrap();
        let (rows, watermark, _) = snapshot(&mut host, id);
        assert_eq!(rows, Vec::new());
        let mut tracker = CursorTracker::new(watermark);

        host.commit(KEY_A, vec![assert_row("k", "v", 1)]).unwrap();
        host.commit(KEY_A, vec![assert_row("k", "v", 2)]).unwrap();
        host.commit(KEY_A, vec![withdraw("k", 1)]).unwrap();
        host.commit(KEY_A, vec![withdraw("k", 2)]).unwrap();

        let ops: Vec<DeltaOp> = (0..4)
            .flat_map(|_| {
                let batch = next_delta(&mut host, id);
                tracker.accept(&batch).unwrap();
                batch.ops.iter().cloned().collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            ops,
            vec![
                DeltaOp::Insert {
                    key: b"k".to_vec(),
                    value: b"v".to_vec(),
                    support: vec![sup(1)],
                },
                DeltaOp::Update {
                    key: b"k".to_vec(),
                    old: b"v".to_vec(),
                    new: b"v".to_vec(),
                    support: vec![sup(1), sup(2)],
                },
                DeltaOp::Update {
                    key: b"k".to_vec(),
                    old: b"v".to_vec(),
                    new: b"v".to_vec(),
                    support: vec![sup(2)],
                },
                DeltaOp::Retract {
                    key: b"k".to_vec(),
                    removed: vec![sup(2)],
                },
            ]
        );
        assert_eq!(tracker.watermark(), host.head(&KEY_A));
    }

    #[test]
    fn value_change_is_an_update_and_no_op_commits_are_dropped() {
        let mut host = LiveSubHost::new(config());
        let id = host.register(reg(KEY_A, 10)).unwrap();
        snapshot(&mut host, id);
        host.commit(KEY_A, vec![assert_row("k", "old", 1)]).unwrap();
        assert_eq!(
            host.commit(KEY_A, vec![assert_row("k", "old", 1)]).unwrap(),
            None
        );
        assert_eq!(host.commit(KEY_A, vec![withdraw("x", 9)]).unwrap(), None);
        host.commit(KEY_A, vec![assert_row("k", "new", 1)]).unwrap();
        next_delta(&mut host, id);
        let batch = next_delta(&mut host, id);
        assert_eq!(batch.seq, 2);
        assert_eq!(
            batch.ops.to_vec(),
            vec![DeltaOp::Update {
                key: b"k".to_vec(),
                old: b"old".to_vec(),
                new: b"new".to_vec(),
                support: vec![sup(1)],
            }]
        );
    }

    #[test]
    fn views_are_partitioned_by_vis_key() {
        let mut host = LiveSubHost::new(config());
        let a = host.register(reg(KEY_A, 10)).unwrap();
        let b = host.register(reg(KEY_B, 10)).unwrap();
        snapshot(&mut host, a);
        snapshot(&mut host, b);
        host.commit(KEY_A, vec![assert_row("secret", "1", 1)])
            .unwrap();
        assert_eq!(next_delta(&mut host, a).seq, 1);
        assert!(matches!(host.poll(b).unwrap(), SubEvent::Heartbeat { .. }));
        assert_eq!(host.head(&KEY_B).log_seq, 0);
        // A later subscriber on B never sees A's rows.
        let late = host.register(reg(KEY_B, 10)).unwrap();
        assert_eq!(snapshot(&mut host, late).0, Vec::new());
    }

    #[test]
    fn resume_replays_after_the_cursor() {
        let mut host = LiveSubHost::new(config());
        host.commit(KEY_A, vec![assert_row("a", "1", 1)]).unwrap();
        let cursor = host.head(&KEY_A);
        host.commit(KEY_A, vec![assert_row("b", "2", 2)]).unwrap();
        host.commit(KEY_A, vec![assert_row("c", "3", 3)]).unwrap();
        let id = host
            .register(Registration {
                resume: Some(cursor),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        assert_eq!(host.poll(id).unwrap(), SubEvent::Resumed { from_seq: 1 });
        let mut tracker = CursorTracker::new(cursor);
        for seq in 2..=3 {
            let batch = next_delta(&mut host, id);
            assert_eq!(batch.seq, seq);
            tracker.accept(&batch).unwrap();
        }
        assert_eq!(tracker.watermark(), host.head(&KEY_A));
        // Resuming at the head replays nothing.
        let at_head = host
            .register(Registration {
                resume: Some(host.head(&KEY_A)),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        assert_eq!(
            host.poll(at_head).unwrap(),
            SubEvent::Resumed { from_seq: 3 }
        );
        assert!(matches!(
            host.poll(at_head).unwrap(),
            SubEvent::Heartbeat { .. }
        ));
    }

    #[test]
    fn forged_or_future_cursor_fails_closed() {
        let mut host = LiveSubHost::new(config());
        host.commit(KEY_A, vec![assert_row("a", "1", 1)]).unwrap();
        host.commit(KEY_A, vec![assert_row("b", "2", 2)]).unwrap();
        let mut forged = host.head(&KEY_A);
        forged.prev_delta_digest[0] ^= 1;
        assert_eq!(
            host.register(Registration {
                resume: Some(forged),
                ..reg(KEY_A, 10)
            }),
            Err(SubError::CursorMismatch(2))
        );
        let mut ahead = host.head(&KEY_A);
        ahead.log_seq = 9;
        assert_eq!(
            host.register(Registration {
                resume: Some(ahead),
                ..reg(KEY_A, 10)
            }),
            Err(SubError::CursorAhead { cursor: 9, head: 2 })
        );
        assert_eq!(
            host.register(Registration {
                page_rows: 0,
                ..reg(KEY_A, 10)
            }),
            Err(SubError::EmptyPage)
        );
    }

    #[test]
    fn stale_epoch_or_expired_cursor_takes_a_reset_snapshot() {
        let mut host = LiveSubHost::new(HostConfig {
            retention: 2,
            ..config()
        });
        host.commit(KEY_A, vec![assert_row("a", "1", 1)]).unwrap();
        let old = host.head(&KEY_A);
        for n in 2..=4 {
            host.commit(KEY_A, vec![assert_row("x", "v", n)]).unwrap();
        }
        // Batch 1 is below retention: the cursor cannot be checked.
        let id = host
            .register(Registration {
                resume: Some(old),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        let (rows, watermark, reset) = snapshot(&mut host, id);
        assert!(reset);
        assert_eq!(rows.len(), 2);
        assert_eq!(watermark.log_seq, 4);
        // Another store epoch re-snapshots too.
        let other_epoch = CausalWatermark {
            store_epoch: 6,
            ..host.head(&KEY_A)
        };
        let id = host
            .register(Registration {
                resume: Some(other_epoch),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        assert!(snapshot(&mut host, id).2);
    }

    #[test]
    fn credits_gate_delivery() {
        let mut host = LiveSubHost::new(config());
        let id = host.register(reg(KEY_A, 1)).unwrap();
        snapshot(&mut host, id);
        host.commit(KEY_A, vec![assert_row("a", "1", 1)]).unwrap();
        host.commit(KEY_A, vec![assert_row("b", "2", 2)]).unwrap();
        let SubEvent::Delta {
            credits_remaining, ..
        } = host.poll(id).unwrap()
        else {
            panic!("expected a delta");
        };
        assert_eq!(credits_remaining, 0);
        assert_eq!(host.poll(id).unwrap(), SubEvent::Stalled { pending: 1 });
        host.grant_credits(id, 5).unwrap();
        assert_eq!(next_delta(&mut host, id).seq, 2);
        assert_eq!(host.grant_credits(99, 1), Err(SubError::UnknownSub(99)));
    }

    #[test]
    fn subscribers_share_one_batch_allocation() {
        let mut host = LiveSubHost::new(config());
        let vis_key = [42; 32];
        let first = host.register(reg(vis_key, 1)).unwrap();
        let second = host.register(reg(vis_key, 1)).unwrap();
        snapshot(&mut host, first);
        snapshot(&mut host, second);
        host.commit(vis_key, vec![assert_row("row", "value", 1)])
            .unwrap();

        let SubEvent::Delta {
            batch: first_batch, ..
        } = host.poll(first).unwrap()
        else {
            panic!("first subscriber should receive a delta");
        };
        let SubEvent::Delta {
            batch: second_batch,
            ..
        } = host.poll(second).unwrap()
        else {
            panic!("second subscriber should receive a delta");
        };
        assert_eq!(first_batch.ops.as_ptr(), second_batch.ops.as_ptr());
    }

    #[test]
    fn ring_overflow_gap_resets_and_resnapshots() {
        let mut host = LiveSubHost::new(config());
        let slow = host.register(reg(KEY_A, 0)).unwrap();
        let fast = host.register(reg(KEY_A, 100)).unwrap();
        snapshot(&mut host, slow);
        snapshot(&mut host, fast);
        for n in 1..=5 {
            host.commit(KEY_A, vec![assert_row("k", "v", n)]).unwrap();
            assert_eq!(next_delta(&mut host, fast).seq, u64::from(n));
        }
        // Four batches fill the slow ring; the fifth overflows it.
        assert_eq!(
            host.poll(slow).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::Overflow
            }
        );
        host.commit(KEY_A, vec![assert_row("j", "w", 9)]).unwrap();
        assert!(matches!(
            host.poll(slow).unwrap(),
            SubEvent::GapReset { .. }
        ));
        host.resnapshot(slow).unwrap();
        let (rows, watermark, reset) = snapshot(&mut host, slow);
        assert!(reset);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].support.len(), 5);
        assert_eq!(watermark, host.head(&KEY_A));
        // A resume that would overflow the ring snapshots instead.
        let id = host
            .register(Registration {
                resume: Some(CausalWatermark {
                    log_seq: 0,
                    prev_delta_digest: [0; 32],
                    ..host.head(&KEY_A)
                }),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        assert!(snapshot(&mut host, id).2);
    }

    #[test]
    fn policy_epoch_bump_and_revocation() {
        let mut host = LiveSubHost::new(config());
        let a = host.register(reg(KEY_A, 10)).unwrap();
        let b = host.register(reg(KEY_A, 10)).unwrap();
        snapshot(&mut host, a);
        snapshot(&mut host, b);
        host.commit(KEY_A, vec![assert_row("k", "v", 1)]).unwrap();
        let before = host.head(&KEY_A);
        host.bump_policy_epoch(&KEY_A);
        assert_eq!(
            host.poll(a).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch
            }
        );
        // An old-policy cursor re-snapshots under the new policy.
        let c = host
            .register(Registration {
                resume: Some(before),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        let (_, watermark, reset) = snapshot(&mut host, c);
        assert!(reset);
        assert_eq!(watermark.policy_epoch, 1);

        host.end(b, EndReason::Revoked).unwrap();
        host.commit(KEY_A, vec![assert_row("z", "1", 2)]).unwrap();
        assert_eq!(
            host.poll(b).unwrap(),
            SubEvent::Terminated {
                reason: EndReason::Revoked
            }
        );
        host.resnapshot(b).unwrap();
        assert!(matches!(host.poll(b).unwrap(), SubEvent::Terminated { .. }));
    }

    #[test]
    fn tracker_rejects_reorder_fork_and_epoch_change() {
        let mut host = LiveSubHost::new(config());
        let start = host.head(&KEY_A);
        host.commit(KEY_A, vec![assert_row("a", "1", 1)]).unwrap();
        host.commit(KEY_A, vec![assert_row("b", "2", 2)]).unwrap();
        let id = host
            .register(Registration {
                resume: Some(start),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        host.poll(id).unwrap();
        let one = next_delta(&mut host, id);
        let two = next_delta(&mut host, id);

        let mut tracker = CursorTracker::new(start);
        assert_eq!(tracker.accept(&two), Err(SubError::CursorMismatch(2)));
        let mut forked = (*one).clone();
        forked.prev_batch_digest = [1; 32];
        assert_eq!(tracker.accept(&forked), Err(SubError::CursorMismatch(1)));
        let mut other_policy = (*one).clone();
        other_policy.policy_epoch = 3;
        assert!(tracker.accept(&other_policy).is_err());
        tracker.accept(&one).unwrap();
        // Changing a delivered batch changes its digest, so the next
        // batch no longer chains.
        let mut honest = tracker;
        let mut edited = (*one).clone();
        edited.ops.clear();
        let mut fresh = CursorTracker::new(start);
        fresh.accept(&edited).unwrap();
        assert!(fresh.accept(&two).is_err());
        honest.accept(&two).unwrap();
    }

    #[test]
    fn batch_digest_is_domain_separated_and_stable() {
        let batch = DeltaBatch {
            seq: 1,
            prev_batch_digest: [0; 32],
            store_epoch: 1,
            policy_epoch: 0,
            ops: vec![DeltaOp::Insert {
                key: b"k".to_vec(),
                value: b"v".to_vec(),
                support: vec![sup(1)],
            }],
        };
        let bytes = postcard::to_allocvec(&batch).unwrap();
        let legacy_bytes = postcard::to_allocvec(&LegacyDeltaBatch {
            seq: batch.seq,
            prev_batch_digest: batch.prev_batch_digest,
            store_epoch: batch.store_epoch,
            policy_epoch: batch.policy_epoch,
            ops: batch.ops.clone(),
        })
        .unwrap();
        assert_eq!(bytes, legacy_bytes, "shared storage preserves wire bytes");
        assert_ne!(batch.digest().unwrap(), *blake3::hash(&bytes).as_bytes());
        assert_eq!(batch.digest().unwrap(), batch.digest().unwrap());
        let decoded: DeltaBatch = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, batch);
    }

    #[test]
    fn clear_view_wipes_rows_and_history_and_advances_watermark() {
        let mut host = LiveSubHost::new(config());
        let id = host.register(reg(KEY_A, 10)).unwrap();
        snapshot(&mut host, id);
        host.commit(KEY_A, vec![assert_row("secret", "1", 1)])
            .unwrap();
        let before = host.head(&KEY_A);

        host.clear_view(&KEY_A);
        let after = host.head(&KEY_A);
        assert!(after.log_seq > before.log_seq);
        assert_ne!(after.prev_delta_digest, before.prev_delta_digest);
        assert_eq!(after.policy_epoch, before.policy_epoch + 1);
        assert_eq!(
            host.poll(id).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch
            }
        );

        // Pre-clear cursor at same policy epoch with empty view must reset, never resume.
        host.sync_policy_epoch(&KEY_A, before.policy_epoch);
        let reopened = host
            .register(Registration {
                resume: Some(before),
                ..reg(KEY_A, 10)
            })
            .unwrap();
        let (rows, watermark, reset) = snapshot(&mut host, reopened);
        assert_eq!(rows, [] as [crate::graph::live_sub::Row; 0]);
        assert!(reset);
        assert_eq!(watermark.log_seq, after.log_seq);
        assert_eq!(watermark.prev_delta_digest, after.prev_delta_digest);
        assert_eq!(watermark.policy_epoch, before.policy_epoch);

        // Subsequent commit chains cleanly from the cleared watermark.
        let mut tracker = CursorTracker::new(watermark);
        host.commit(KEY_A, vec![assert_row("fresh", "2", 2)])
            .unwrap();
        let delta = next_delta(&mut host, reopened);
        assert_eq!(delta.seq, after.log_seq + 1);
        tracker.accept(&delta).unwrap();
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn support_and_row_reject_unknown_fields() {
        let support = Support {
            envelope: [1u8; 32],
            index: 2,
        };
        let mut s_val = serde_json::to_value(support).unwrap();
        assert_eq!(
            serde_json::from_value::<Support>(s_val.clone()).unwrap(),
            support
        );
        s_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<Support>(s_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let row = Row {
            key: vec![1, 2],
            value: vec![3, 4],
            support: vec![support],
        };
        let mut r_val = serde_json::to_value(&row).unwrap();
        assert_eq!(serde_json::from_value::<Row>(r_val.clone()).unwrap(), row);
        r_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(99));
        assert!(
            serde_json::from_value::<Row>(r_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }

    #[test]
    fn causal_watermark_and_delta_batch_reject_unknown_fields() {
        let wm = CausalWatermark {
            store_epoch: 1,
            log_seq: 10,
            prev_delta_digest: [5u8; 32],
            policy_epoch: 3,
        };
        let mut w_val = serde_json::to_value(wm).unwrap();
        assert_eq!(
            serde_json::from_value::<CausalWatermark>(w_val.clone()).unwrap(),
            wm
        );
        w_val
            .as_object_mut()
            .unwrap()
            .insert("skip_policy_check".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<CausalWatermark>(w_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let batch = DeltaBatch {
            seq: 1,
            prev_batch_digest: [0u8; 32],
            store_epoch: 1,
            policy_epoch: 3,
            ops: Vec::new(),
        };
        let mut b_val = serde_json::to_value(&batch).unwrap();
        assert_eq!(
            serde_json::from_value::<DeltaBatch>(b_val.clone()).unwrap(),
            batch
        );
        b_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!("x"));
        assert!(
            serde_json::from_value::<DeltaBatch>(b_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }
}
