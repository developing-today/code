//! Local-first P2P ↔ central hosted graph sync coordinator with verbatim
//! [`id_core::custody::CustodyState`] tracking.
//!
//! Every write commits locally first (`saved`), queues durably for LAN/P2P
//! peer sync and central hosted bridge delivery (`pending`), advances to
//! `accepted` only upon verifiable peer or hosted [`BridgeHttp`] acceptance,
//! and reaches `retained-until` only upon an explicit valid retention
//! commitment. Refused events fail closed and never silently claim
//! `accepted`.
//!
//! Also exposes [`HostedGraphSyncCoordinator::enqueue_backup_manifest`] so
//! downstream persistence/backup milestones (`IDBUNDLE/2`, replay checkpoints)
//! get verbatim custody tracking for content-addressed backup digests.

use std::collections::BTreeMap;

use anyhow::Result;
use id_core::custody::CustodyState;
use serde::{Deserialize, Serialize};

use crate::bridge::{BridgeLimits, BridgeStore, Head};
use crate::bridge_http::{
    BridgeHttp, BridgeHttpClient, PushOutcome, TransferReport, pull_all, push_all,
};
use crate::hex::hex_encode;

/// Kind of content tracked by [`HostedGraphSyncCoordinator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackedItemKind {
    /// A signed graph event in the local event store / outbox.
    GraphEvent,
    /// A content-addressed backup manifest digest (`[u8; 32]`, M2 hook).
    BackupManifest,
}

/// Direction of a whole-store hosted bridge synchronization pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection {
    /// Push local graph events to the central hosted bridge only.
    Push,
    /// Pull remote graph events from the central hosted bridge only.
    Pull,
    /// Push local events and then pull remote events.
    Both,
}

mod custody_wire_serde {
    use id_core::custody::CustodyState;
    use serde::{Deserializer, Serializer};

    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub(super) fn serialize<S>(state: &CustodyState, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(state.as_wire())
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<CustodyState, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw: String = serde::Deserialize::deserialize(deserializer)?;
        CustodyState::from_wire(&raw).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "invalid custody state `{raw}`; expected saved|pending|accepted|retained-until"
            ))
        })
    }
}

/// Strength ordering of custody evidence so idempotent replays never downgrade
/// stronger verified custody evidence.
const fn custody_rank(state: CustodyState) -> u8 {
    match state {
        CustodyState::Saved => 0,
        CustodyState::Pending => 1,
        CustodyState::Accepted => 2,
        CustodyState::RetainedUntil => 3,
    }
}

/// Per-item custody evidence record surfaced verbatim via
/// [`CustodyState::as_wire`] (`saved`, `pending`, `accepted`, `retained-until`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyRecord {
    /// Content identifier (hex event ID or hex 32-byte backup manifest digest).
    pub item_id: String,
    /// Kind of tracked item.
    pub kind: TrackedItemKind,
    /// Verbatim custody state.
    #[serde(with = "custody_wire_serde")]
    pub state: CustodyState,
    /// Expiry timestamp in milliseconds when `state == CustodyState::RetainedUntil`.
    pub retained_until_ms: Option<u64>,
    /// Peer ID or hosted binding that supplied acceptance or retention evidence.
    pub peer_or_host: Option<String>,
    /// Last state update timestamp in milliseconds.
    pub updated_at_ms: u64,
    /// Fail-closed refusal detail when the hosted bridge or peer refused this item.
    pub last_refusal: Option<String>,
}

impl CustodyRecord {
    /// Returns the verbatim wire string (`saved`, `pending`, `accepted`, or
    /// `retained-until`).
    #[must_use]
    pub fn wire_state(&self) -> &'static str {
        self.state.as_wire()
    }
}

/// Durable local intent awaiting delivery to the central hosted graph or peers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingOutboxItem {
    /// Content identifier.
    pub item_id: String,
    /// Kind of item queued.
    pub kind: TrackedItemKind,
    /// Encoded signed event bytes when `kind == TrackedItemKind::GraphEvent`.
    pub event_bytes: Option<Vec<u8>>,
    /// 32-byte BLAKE3 manifest digest when `kind == TrackedItemKind::BackupManifest`.
    pub manifest_digest: Option<[u8; 32]>,
    /// Timestamp when queued in milliseconds.
    pub queued_at_ms: u64,
    /// Number of delivery attempts so far.
    pub attempts: u32,
}

/// Aggregate counts across all tracked custody records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodySummary {
    /// Items in verbatim `saved` state.
    pub saved: usize,
    /// Items in verbatim `pending` state.
    pub pending: usize,
    /// Items in verbatim `accepted` state.
    pub accepted: usize,
    /// Items in verbatim `retained-until` state.
    pub retained_until: usize,
    /// Items with a recorded fail-closed refusal.
    pub refused: usize,
    /// Items still queued in the offline outbox.
    pub outbox_len: usize,
}

/// Result of one hosted bridge synchronization pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOutcome {
    /// Number of events pushed to the hosted bridge in this pass.
    pub pushed_events: usize,
    /// Number of events pulled from the hosted bridge in this pass.
    pub pulled_events: usize,
    /// Number of events newly accepted by the hosted bridge (or local store on pull).
    pub accepted: usize,
    /// Number of already-held duplicate events acknowledged idempotently.
    pub duplicate: usize,
    /// Fail-closed refusal descriptions (`reason: message`).
    pub refused: Vec<String>,
    /// Items still pending in the local offline outbox after this pass.
    pub pending_remaining: usize,
    /// `true` when the hosted bridge was unreachable and pending items were kept offline.
    pub offline_deferred: bool,
    /// Latest hosted chain heads reported by the bridge.
    pub hosted_heads: Vec<Head>,
    /// Snapshot of custody records updated or tracked during this pass.
    pub custody_records: Vec<CustodyRecord>,
}

/// Coordinates local-first commits, LAN/P2P frontier acknowledgements, offline
/// outbox queueing, and central hosted graph sync via [`BridgeHttpClient`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedGraphSyncCoordinator {
    binding_id: String,
    hosted_url: String,
    records: BTreeMap<String, CustodyRecord>,
    outbox: BTreeMap<String, PendingOutboxItem>,
    p2p_peer_frontiers: BTreeMap<String, u64>,
    hosted_heads: Vec<Head>,
    last_sync_at_ms: Option<u64>,
}

impl HostedGraphSyncCoordinator {
    /// Creates a new coordinator targeting `binding_id` at `hosted_url`.
    #[must_use]
    pub fn new(binding_id: impl Into<String>, hosted_url: impl Into<String>) -> Self {
        Self {
            binding_id: binding_id.into(),
            hosted_url: hosted_url.into(),
            records: BTreeMap::new(),
            outbox: BTreeMap::new(),
            p2p_peer_frontiers: BTreeMap::new(),
            hosted_heads: Vec::new(),
            last_sync_at_ms: None,
        }
    }

    /// Hosted binding identifier.
    #[must_use]
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    /// Hosted service URL.
    #[must_use]
    pub fn hosted_url(&self) -> &str {
        &self.hosted_url
    }

    /// Last successful sync timestamp in milliseconds.
    #[must_use]
    pub const fn last_sync_at_ms(&self) -> Option<u64> {
        self.last_sync_at_ms
    }

    /// Latest known hosted chain heads.
    #[must_use]
    pub fn hosted_heads(&self) -> &[Head] {
        &self.hosted_heads
    }

    /// Commits a local-first graph event immediately with verbatim
    /// [`CustodyState::Saved`]. Idempotent: if `item_id` already has stronger
    /// custody evidence (`Pending`/`Accepted`/`RetainedUntil`), it is preserved.
    pub fn record_local_commit(
        &mut self,
        item_id: impl Into<String>,
        event_bytes: Vec<u8>,
        now_ms: u64,
    ) -> CustodyRecord {
        let item_id = item_id.into();
        if let Some(existing) = self.records.get(&item_id) {
            return existing.clone();
        }
        let record = CustodyRecord {
            item_id: item_id.clone(),
            kind: TrackedItemKind::GraphEvent,
            state: CustodyState::Saved,
            retained_until_ms: None,
            peer_or_host: None,
            updated_at_ms: now_ms,
            last_refusal: None,
        };
        self.records.insert(item_id.clone(), record.clone());
        // Stage bytes for explicit sync queueing without advancing past Saved yet.
        self.outbox.insert(
            item_id.clone(),
            PendingOutboxItem {
                item_id,
                kind: TrackedItemKind::GraphEvent,
                event_bytes: Some(event_bytes),
                manifest_digest: None,
                queued_at_ms: now_ms,
                attempts: 0,
            },
        );
        record
    }

    /// Enqueues a previously committed local graph event for P2P/hosted
    /// delivery, advancing `Saved -> Pending`. Never downgrades `Accepted` or
    /// `RetainedUntil`, and fails closed (`None`) if the item is not a
    /// [`TrackedItemKind::GraphEvent`], was refused, or is no longer present
    /// in the outbox.
    pub fn queue_for_sync(&mut self, item_id: &str, now_ms: u64) -> Option<CustodyRecord> {
        if !self.outbox.contains_key(item_id) {
            return None;
        }
        let record = self.records.get_mut(item_id)?;
        if record.kind != TrackedItemKind::GraphEvent || record.last_refusal.is_some() {
            return None;
        }
        if custody_rank(record.state) < custody_rank(CustodyState::Pending) {
            record.state = CustodyState::Pending;
            record.updated_at_ms = now_ms;
        }
        if let Some(item) = self.outbox.get_mut(item_id) {
            item.queued_at_ms = now_ms;
        }
        Some(record.clone())
    }

    /// Records a local-first commit AND immediately queues it for delivery
    /// (`Saved -> Pending`) in one step.
    pub fn commit_and_queue(
        &mut self,
        item_id: impl Into<String>,
        event_bytes: Vec<u8>,
        now_ms: u64,
    ) -> CustodyRecord {
        let item_id = item_id.into();
        let saved = self.record_local_commit(item_id.clone(), event_bytes, now_ms);
        self.queue_for_sync(&item_id, now_ms).unwrap_or(saved)
    }

    /// Records LAN/P2P peer frontier progress (`peer_id -> next_seq`) and
    /// advances `item_id` to `Accepted` when acknowledged by `peer_id`.
    /// Fails closed (`None`) if `item_id` is not a
    /// [`TrackedItemKind::GraphEvent`], has a recorded refusal, or does not
    /// exist.
    pub fn record_p2p_frontier_ack(
        &mut self,
        item_id: &str,
        peer_id: impl Into<String>,
        peer_frontier_seq: u64,
        now_ms: u64,
    ) -> Option<CustodyRecord> {
        let existing = self.records.get(item_id)?;
        if existing.kind != TrackedItemKind::GraphEvent || existing.last_refusal.is_some() {
            return None;
        }
        let peer_id = peer_id.into();
        let entry = self.p2p_peer_frontiers.entry(peer_id.clone()).or_insert(0);
        if peer_frontier_seq > *entry {
            *entry = peer_frontier_seq;
        }
        let record = self.records.get_mut(item_id)?;
        if custody_rank(record.state) < custody_rank(CustodyState::Accepted) {
            record.state = CustodyState::Accepted;
            record.peer_or_host = Some(peer_id);
            record.updated_at_ms = now_ms;
        }
        Some(record.clone())
    }

    /// M2 hook: registers a content-addressed backup manifest digest
    /// (`[u8; 32]`) as locally saved and queued (`pending`) for central hosted
    /// graph backup custody tracking.
    pub fn enqueue_backup_manifest(
        &mut self,
        manifest_digest: [u8; 32],
        now_ms: u64,
    ) -> CustodyRecord {
        let item_id = hex_encode(&manifest_digest);
        if let Some(existing) = self.records.get(&item_id) {
            return existing.clone();
        }
        let record = CustodyRecord {
            item_id: item_id.clone(),
            kind: TrackedItemKind::BackupManifest,
            state: CustodyState::Pending,
            retained_until_ms: None,
            peer_or_host: None,
            updated_at_ms: now_ms,
            last_refusal: None,
        };
        self.records.insert(item_id.clone(), record.clone());
        self.outbox.insert(
            item_id.clone(),
            PendingOutboxItem {
                item_id,
                kind: TrackedItemKind::BackupManifest,
                event_bytes: None,
                manifest_digest: Some(manifest_digest),
                queued_at_ms: now_ms,
                attempts: 0,
            },
        );
        record
    }

    /// Marks a queued backup manifest digest as accepted by `host` and clears
    /// it from the pending outbox. Fails closed (`None`) if the digest does not
    /// belong to a tracked [`TrackedItemKind::BackupManifest`] or has a
    /// recorded refusal. Never downgrades [`CustodyState::RetainedUntil`].
    pub fn mark_backup_manifest_accepted(
        &mut self,
        manifest_digest: [u8; 32],
        host: impl Into<String>,
        now_ms: u64,
    ) -> Option<CustodyRecord> {
        let item_id = hex_encode(&manifest_digest);
        let record = self.records.get_mut(&item_id)?;
        if record.kind != TrackedItemKind::BackupManifest || record.last_refusal.is_some() {
            return None;
        }
        if custody_rank(record.state) < custody_rank(CustodyState::Accepted) {
            record.state = CustodyState::Accepted;
            record.peer_or_host = Some(host.into());
            record.updated_at_ms = now_ms;
        }
        self.outbox.remove(&item_id);
        Some(record.clone())
    }

    /// Records a verifiable retention commitment (`retained-until`) for
    /// `item_id`. Fails closed (`None`) if `retained_until_ms <= now_ms`, if
    /// the item was refused / does not exist, if the item has not yet reached
    /// [`CustodyState::Accepted`], or if `retained_until_ms` would downgrade an
    /// existing retention expiry.
    pub fn record_retention_commitment(
        &mut self,
        item_id: &str,
        host: impl Into<String>,
        retained_until_ms: u64,
        now_ms: u64,
    ) -> Option<CustodyRecord> {
        if retained_until_ms <= now_ms {
            return None;
        }
        let record = self.records.get_mut(item_id)?;
        if record.last_refusal.is_some() {
            return None;
        }
        if custody_rank(record.state) < custody_rank(CustodyState::Accepted) {
            return None;
        }
        if record
            .retained_until_ms
            .is_some_and(|prev| retained_until_ms < prev)
        {
            return None;
        }
        record.state = CustodyState::RetainedUntil;
        record.retained_until_ms = Some(retained_until_ms);
        record.peer_or_host = Some(host.into());
        record.updated_at_ms = now_ms;
        self.outbox.remove(item_id);
        Some(record.clone())
    }

    /// Records a verifiable retention commitment (`retained-until`) for
    /// `item_id` only when the tracked record has kind `expected_kind`.
    ///
    /// Fails closed (`None`) with zero state mutation if `item_id` does not
    /// exist, if `record.kind != expected_kind`, or if any invariant of
    /// [`Self::record_retention_commitment`] fails (non-future expiry,
    /// recorded refusal, item not yet [`CustodyState::Accepted`], or expiry
    /// downgrade).
    pub fn record_retention_commitment_for_kind(
        &mut self,
        item_id: &str,
        expected_kind: TrackedItemKind,
        peer_or_host: impl Into<String>,
        retained_until_ms: u64,
        now_ms: u64,
    ) -> Option<CustodyRecord> {
        let existing = self.records.get(item_id)?;
        if existing.kind != expected_kind {
            return None;
        }
        self.record_retention_commitment(item_id, peer_or_host, retained_until_ms, now_ms)
    }

    /// Synchronizes all queued [`TrackedItemKind::GraphEvent`] outbox items
    /// with the central hosted bridge via [`BridgeHttpClient::push`].
    ///
    /// - When the bridge transport errors (offline / unreachable), items stay
    ///   in the outbox with `CustodyState::Pending` and `offline_deferred = true`.
    /// - Accepted and duplicate items advance to `CustodyState::Accepted` and
    ///   are removed from the outbox (idempotent replay).
    /// - Refused or forked items fail closed: they NEVER claim `Accepted`,
    ///   revert to `CustodyState::Saved` with `last_refusal` populated, and are
    ///   surfaced in [`SyncOutcome::refused`].
    pub async fn sync_outbox_with_bridge<H: BridgeHttp>(
        &mut self,
        client: &BridgeHttpClient,
        http: &mut H,
        limits: &BridgeLimits,
        now_ms: u64,
    ) -> SyncOutcome {
        let pending_ids: Vec<String> = self
            .outbox
            .iter()
            .filter(|(_, item)| {
                item.kind == TrackedItemKind::GraphEvent && item.event_bytes.is_some()
            })
            .map(|(id, _)| id.clone())
            .collect();

        if pending_ids.is_empty() {
            return SyncOutcome {
                pushed_events: 0,
                pulled_events: 0,
                accepted: 0,
                duplicate: 0,
                refused: Vec::new(),
                pending_remaining: self.outbox.len(),
                offline_deferred: false,
                hosted_heads: self.hosted_heads.clone(),
                custody_records: self.all_custody(),
            };
        }

        // Ensure every pending graph event is at least in `Pending` state before sending.
        for id in &pending_ids {
            if let Some(rec) = self.records.get_mut(id)
                && custody_rank(rec.state) < custody_rank(CustodyState::Pending)
            {
                rec.state = CustodyState::Pending;
                rec.updated_at_ms = now_ms;
            }
        }

        let mut outcome = SyncOutcome {
            pushed_events: 0,
            pulled_events: 0,
            accepted: 0,
            duplicate: 0,
            refused: Vec::new(),
            pending_remaining: self.outbox.len(),
            offline_deferred: false,
            hosted_heads: self.hosted_heads.clone(),
            custody_records: Vec::new(),
        };

        // Partition into batches respecting BridgeLimits.
        let mut batches: Vec<Vec<(String, Vec<u8>)>> = Vec::new();
        let mut current: Vec<(String, Vec<u8>)> = Vec::new();
        let mut current_bytes = 4usize;

        for id in pending_ids {
            let Some(bytes) = self
                .outbox
                .get(&id)
                .and_then(|item| item.event_bytes.clone())
            else {
                continue;
            };
            if bytes.len() > limits.max_event_bytes || 4 + 4 + bytes.len() > limits.max_batch_bytes
            {
                let msg = format!(
                    "event_too_large: event {id} ({} bytes) exceeds bridge limits",
                    bytes.len()
                );
                outcome.refused.push(msg.clone());
                self.mark_refused(&id, msg, now_ms);
                continue;
            }
            if !current.is_empty()
                && (current.len() >= limits.max_batch_events
                    || current_bytes + 4 + bytes.len() > limits.max_batch_bytes)
            {
                batches.push(std::mem::take(&mut current));
                current_bytes = 4;
            }
            current_bytes += 4 + bytes.len();
            current.push((id, bytes));
        }
        if !current.is_empty() {
            batches.push(current);
        }

        for batch in batches {
            let ids: Vec<String> = batch.iter().map(|(id, _)| id.clone()).collect();
            let payloads: Vec<Vec<u8>> = batch.into_iter().map(|(_, bytes)| bytes).collect();
            for id in &ids {
                if let Some(item) = self.outbox.get_mut(id) {
                    item.attempts = item.attempts.saturating_add(1);
                }
            }

            let pushed = match client.push(http, &payloads).await {
                Ok(res) => res,
                Err(_transport_or_http_err) => {
                    // Offline or transient failure: keep outbox intact for idempotent retry.
                    outcome.offline_deferred = true;
                    break;
                }
            };

            outcome.pushed_events += payloads.len();
            self.hosted_heads.clone_from(&pushed.heads);
            outcome.hosted_heads = pushed.heads;
            self.last_sync_at_ms = Some(now_ms);

            // Fail-closed if server returned fewer outcomes than sent events.
            for (idx, id) in ids.iter().enumerate() {
                match pushed.outcomes.get(idx) {
                    Some(PushOutcome::Accepted { .. }) => {
                        outcome.accepted += 1;
                        self.mark_hosted_accepted(id, now_ms);
                    }
                    Some(PushOutcome::Duplicate { .. }) => {
                        outcome.duplicate += 1;
                        self.mark_hosted_accepted(id, now_ms);
                    }
                    Some(PushOutcome::Waiting { .. }) => {
                        // Remains in outbox as Pending until dependency arrives.
                    }
                    Some(PushOutcome::Refused { reason, message }) => {
                        let detail = format!("{reason}: {message}");
                        outcome.refused.push(detail.clone());
                        self.mark_refused(id, detail, now_ms);
                    }
                    Some(PushOutcome::Fork { author, seq }) => {
                        let detail = format!("fork: author {author} forked at seq {seq}");
                        outcome.refused.push(detail.clone());
                        self.mark_refused(id, detail, now_ms);
                    }
                    None => {
                        let detail =
                            "protocol_error: hosted bridge omitted push outcome".to_owned();
                        outcome.refused.push(detail.clone());
                        self.mark_refused(id, detail, now_ms);
                    }
                }
            }
        }

        outcome.pending_remaining = self.outbox.len();
        outcome.custody_records = self.all_custody();
        outcome
    }

    /// Runs a directional (`Push`, `Pull`, or `Both`) sync against a real
    /// [`BridgeStore`] and records custody updates for every synced entry.
    pub async fn sync_store_with_bridge<S: BridgeStore, H: BridgeHttp>(
        &mut self,
        client: &BridgeHttpClient,
        http: &mut H,
        store: &mut S,
        direction: SyncDirection,
        now_ms: u64,
    ) -> Result<SyncOutcome> {
        let do_push = matches!(direction, SyncDirection::Push | SyncDirection::Both);
        let do_pull = matches!(direction, SyncDirection::Pull | SyncDirection::Both);

        let mut refused = Vec::new();
        let mut heads = self.hosted_heads.clone();

        let push_report = if do_push {
            let local_entries = store.bridge_sync_entries()?;
            let mut local_ids = Vec::with_capacity(local_entries.len());
            for (_, id) in &local_entries {
                let hex_id = hex_encode(id);
                self.records
                    .entry(hex_id.clone())
                    .or_insert_with(|| CustodyRecord {
                        item_id: hex_id.clone(),
                        kind: TrackedItemKind::GraphEvent,
                        state: CustodyState::Pending,
                        retained_until_ms: None,
                        peer_or_host: None,
                        updated_at_ms: now_ms,
                        last_refusal: None,
                    });
                local_ids.push(hex_id);
            }

            let pushed = push_all(client, http, store).await?;
            refused.extend(pushed.refused.clone());
            heads.clone_from(&pushed.heads);

            // Only advance local entries to Accepted when the push reported zero refusals and zero forks.
            if pushed.refused.is_empty() && pushed.forks == 0 && pushed.waiting == 0 {
                for hex_id in &local_ids {
                    self.mark_hosted_accepted(hex_id, now_ms);
                }
            }
            pushed
        } else {
            TransferReport::default()
        };

        let pull_report = if do_pull {
            let pulled = pull_all(client, http, store, now_ms).await?;
            refused.extend(pulled.refused.clone());
            heads.clone_from(&pulled.heads);
            pulled
        } else {
            TransferReport::default()
        };

        self.hosted_heads.clone_from(&heads);
        self.last_sync_at_ms = Some(now_ms);

        Ok(SyncOutcome {
            pushed_events: push_report.events,
            pulled_events: pull_report.events,
            accepted: push_report.accepted + pull_report.accepted,
            duplicate: push_report.duplicate + pull_report.duplicate,
            refused,
            pending_remaining: self.outbox.len(),
            offline_deferred: false,
            hosted_heads: heads,
            custody_records: self.all_custody(),
        })
    }

    fn mark_hosted_accepted(&mut self, item_id: &str, now_ms: u64) {
        let Some(rec) = self.records.get_mut(item_id) else {
            return;
        };
        if rec.kind != TrackedItemKind::GraphEvent || rec.last_refusal.is_some() {
            return;
        }
        if custody_rank(rec.state) < custody_rank(CustodyState::Accepted) {
            rec.state = CustodyState::Accepted;
            rec.peer_or_host = Some(self.binding_id.clone());
            rec.updated_at_ms = now_ms;
        }
        self.outbox.remove(item_id);
    }

    fn mark_refused(&mut self, item_id: &str, detail: String, now_ms: u64) {
        if let Some(rec) = self.records.get_mut(item_id) {
            // Fail-closed: never claim Accepted or RetainedUntil after a refusal.
            rec.state = CustodyState::Saved;
            rec.retained_until_ms = None;
            rec.updated_at_ms = now_ms;
            rec.last_refusal = Some(detail);
        }
        self.outbox.remove(item_id);
    }

    /// Custody record for a tracked event or manifest ID.
    #[must_use]
    pub fn custody_of(&self, item_id: &str) -> Option<&CustodyRecord> {
        self.records.get(item_id)
    }

    /// Custody record for a tracked 32-byte backup manifest digest.
    #[must_use]
    pub fn custody_of_manifest(&self, manifest_digest: &[u8; 32]) -> Option<&CustodyRecord> {
        self.records
            .get(&hex_encode(manifest_digest))
            .filter(|rec| rec.kind == TrackedItemKind::BackupManifest)
    }

    /// Snapshot of all tracked custody records in deterministic key order.
    #[must_use]
    pub fn all_custody(&self) -> Vec<CustodyRecord> {
        self.records.values().cloned().collect()
    }

    /// Number of items currently awaiting delivery in the offline outbox.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.outbox.len()
    }

    /// Recorded P2P peer frontiers (`peer_id -> next_seq`).
    #[must_use]
    pub const fn p2p_peer_frontiers(&self) -> &BTreeMap<String, u64> {
        &self.p2p_peer_frontiers
    }

    /// Aggregate custody summary across all tracked items.
    #[must_use]
    pub fn summary(&self) -> CustodySummary {
        let mut summary = CustodySummary {
            outbox_len: self.outbox.len(),
            ..CustodySummary::default()
        };
        for rec in self.records.values() {
            match rec.state {
                CustodyState::Saved => summary.saved += 1,
                CustodyState::Pending => summary.pending += 1,
                CustodyState::Accepted => summary.accepted += 1,
                CustodyState::RetainedUntil => summary.retained_until += 1,
            }
            if rec.last_refusal.is_some() {
                summary.refused += 1;
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests;
