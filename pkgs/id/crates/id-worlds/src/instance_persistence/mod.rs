//! Runtime persistence integration for live worlds and game/utility sessions.
//!
//! Bridges [`id_store::instance_persistence`], [`id_store::node_backup`],
//! [`id_caps::lease_policy::OwnershipScope`], [`crate::instance_pool`], and
//! [`id_sync::hosted_graph_sync::HostedGraphSyncCoordinator`].
//!
//! Provides:
//! - [`policy_durability_ownership_scope`]: explicit Pass 4 bridge proving
//!   `AutoSaved` and `PinnedPermanent` map to [`OwnershipScope::LocalOwner`]
//!   (non-expiring: `require_lease_domain() == Err(LocalOwnershipCannotExpire)`).
//! - [`policy_to_pool_class`] / [`pool_class_to_default_policy`]: bidirectional
//!   mapping with M1's [`InstancePersistenceClass`].
//! - [`AutoSaveScheduler`]: debounced tick/event-count + monotonic interval
//!   triggers with `WriteEpoch` fencing and M1 [`DrainCheckpointHook`] handling.
//! - [`ReplayRecorder`]: captures deterministic frames + periodic keyframes +
//!   seals [`ReplaySegmentSummary`] roots into [`GamePersistenceStore`].
//! - [`HostedBackupSyncClient`]: fail-closed TLS-enforcing (`https://` or
//!   loopback `http://` ONLY) streaming `IDBUNDLE/2` push/pull client integrated
//!   with [`HostedGraphSyncCoordinator::enqueue_backup_manifest`].

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use id_caps::lease_policy::{LeasePolicyError, OwnershipScope};
use id_core::game_persistence::{
    AutoSaveCheckpoint, GamePersistenceError, InstancePersistencePolicy, ReplayFrame, ReplayHeader,
    ReplaySegmentSummary,
};
use id_core::idbundle_v2::{DEFAULT_MAX_ARCHIVE_BYTES, IDBUNDLE_V2_MEDIA_TYPE};
use id_store::instance_persistence::{
    AutoSaveWriteOutcome, GamePersistenceStore, GamePersistenceStoreError,
};
use id_store::node_backup::{NodeBackupError, NodeBackupVerification, verify_node_backup};
use id_sync::hosted_graph_sync::{CustodyRecord, HostedGraphSyncCoordinator, TrackedItemKind};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::instance_pool::{DrainCheckpointHook, InstancePersistenceClass};

static TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// Map an [`InstancePersistencePolicy`] to its Pass 4 [`OwnershipScope`] for
/// data durability.
///
/// - [`InstancePersistencePolicy::Ephemeral`] -> [`OwnershipScope::WorldSession`] (lease-governed).
/// - [`InstancePersistencePolicy::AutoSaved`] and
///   [`InstancePersistencePolicy::PinnedPermanent`] -> [`OwnershipScope::LocalOwner`]
///   (permanently non-expiring; `require_lease_domain()` ALWAYS fails closed with
///   [`LeasePolicyError::LocalOwnershipCannotExpire`]).
#[must_use]
pub const fn policy_durability_ownership_scope(
    policy: &InstancePersistencePolicy,
) -> OwnershipScope {
    match policy {
        InstancePersistencePolicy::Ephemeral { .. } => OwnershipScope::WorldSession,
        InstancePersistencePolicy::AutoSaved { .. }
        | InstancePersistencePolicy::PinnedPermanent { .. } => OwnershipScope::LocalOwner,
    }
}

/// Explicitly verify the Pass 4 Hard Local-First Non-Expiring Ownership
/// Invariant for `policy` via `id_caps::lease_policy::OwnershipScope::require_lease_domain()`.
///
/// Returns `Ok(())` iff `policy` is consistent with its [`OwnershipScope`]:
/// - `Ephemeral` MUST have a lease domain (`WorldSession`).
/// - `AutoSaved` and `PinnedPermanent` MUST return
///   `Err(LeasePolicyError::LocalOwnershipCannotExpire { scope: OwnershipScope::LocalOwner })`.
pub fn assert_policy_ownership_invariant(
    policy: &InstancePersistencePolicy,
) -> Result<(), WorldPersistenceError> {
    let scope = policy_durability_ownership_scope(policy);
    match policy {
        InstancePersistencePolicy::Ephemeral { .. } => {
            if scope.require_lease_domain().is_err() {
                return Err(WorldPersistenceError::OwnershipInvariantViolation(
                    "ephemeral policy must bind to a lease-eligible OwnershipScope".into(),
                ));
            }
        }
        InstancePersistencePolicy::AutoSaved { .. }
        | InstancePersistencePolicy::PinnedPermanent { .. } => {
            match scope.require_lease_domain() {
                Err(LeasePolicyError::LocalOwnershipCannotExpire {
                    scope: OwnershipScope::LocalOwner,
                }) => {}
                other => {
                    return Err(WorldPersistenceError::OwnershipInvariantViolation(format!(
                        "local-owned policy `{}` violated non-expiring invariant: {other:?}",
                        policy.kind_str()
                    )));
                }
            }
            if policy.require_durability_lease_domain().is_ok() {
                return Err(WorldPersistenceError::OwnershipInvariantViolation(format!(
                    "local-owned policy `{}` unexpectedly returned a durability lease domain",
                    policy.kind_str()
                )));
            }
        }
    }
    Ok(())
}

/// Convert an M2 [`InstancePersistencePolicy`] into M1's
/// [`InstancePersistenceClass`] for pool routing and eviction protection.
#[must_use]
pub fn policy_to_pool_class(
    policy: &InstancePersistencePolicy,
    instance_id: &str,
) -> InstancePersistenceClass {
    match policy {
        InstancePersistencePolicy::Ephemeral { .. } => InstancePersistenceClass::Ephemeral,
        InstancePersistencePolicy::AutoSaved {
            autosave_interval_ms,
            ..
        } => InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: (*autosave_interval_ms / 1_000).max(1),
        },
        InstancePersistencePolicy::PinnedPermanent { .. } => {
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: format!("permanent:{instance_id}"),
                lease_id: None,
            }
        }
    }
}

/// Convert M1's [`InstancePersistenceClass`] into a validated default M2
/// [`InstancePersistencePolicy`].
#[must_use]
pub fn pool_class_to_default_policy(
    class: &InstancePersistenceClass,
    pinned_by: [u8; 32],
) -> InstancePersistencePolicy {
    match class {
        InstancePersistenceClass::Ephemeral => InstancePersistencePolicy::default_ephemeral(),
        InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs,
        } => InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms: (*checkpoint_interval_secs).max(1).saturating_mul(1_000),
            keep_latest_checkpoints: 5,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        },
        InstancePersistenceClass::PinnedPermanent { gc_pin_id, .. } => {
            let actor = if pinned_by == [0_u8; 32] {
                [1_u8; 32]
            } else {
                pinned_by
            };
            let reason = if gc_pin_id.trim().is_empty() {
                "pool-pinned-permanent".to_owned()
            } else {
                gc_pin_id.clone()
            };
            InstancePersistencePolicy::PinnedPermanent {
                pin_reason: reason,
                pinned_by: actor,
                preserve_full_replay: true,
                preserve_all_checkpoints: true,
                replicate_to_hosted: true,
            }
        }
    }
}

/// Errors returned by `id-worlds::instance_persistence` runtime coordinators.
#[derive(Debug, Error)]
pub enum WorldPersistenceError {
    /// Underlying `GamePersistenceStore` error.
    #[error("persistence store error: {0}")]
    Store(#[from] GamePersistenceStoreError),
    /// Core game persistence contract error.
    #[error("persistence contract error: {0}")]
    Contract(#[from] GamePersistenceError),
    /// Whole-node `IDBUNDLE/2` backup verification error.
    #[error("node backup error: {0}")]
    Backup(#[from] NodeBackupError),
    /// Pass 4 ownership scope invariant violation.
    #[error("ownership invariant violation: {0}")]
    OwnershipInvariantViolation(String),
    /// Rejected insecure or malformed hosted backup URL (e.g. non-loopback `http://`).
    #[error("invalid or insecure hosted backup URL `{url}`: {detail}")]
    InvalidHostedUrl {
        /// Rejected URL string.
        url: String,
        /// Rejection reason.
        detail: String,
    },
    /// Rejected backup identifier containing unsafe characters or traversal.
    #[error("invalid backup_id `{0}`")]
    InvalidBackupId(String),
    /// HTTP transport or status error talking to the hosted backup service.
    #[error("hosted backup HTTP error: {0}")]
    Http(String),
    /// Downloaded or uploaded archive failed BLAKE3 integrity verification.
    #[error("hosted backup digest mismatch: expected {expected}, actual {actual}")]
    DigestMismatch {
        /// Expected 64-char lowercase hex BLAKE3 digest.
        expected: String,
        /// Actual computed BLAKE3 digest.
        actual: String,
    },
    /// Local filesystem I/O error.
    #[error("hosted backup I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct InstanceAutoSaveCursor {
    last_saved_tick: u64,
    last_saved_mono_ms: u64,
    write_lease_epoch: u64,
    has_saved: bool,
}

/// Debounced auto-save scheduler enforcing `WriteEpoch` fencing and bridging
/// M1's [`DrainCheckpointHook`] into [`GamePersistenceStore`].
#[derive(Debug, Default)]
pub struct AutoSaveScheduler {
    cursors: BTreeMap<String, InstanceAutoSaveCursor>,
}

impl AutoSaveScheduler {
    /// Create an empty [`AutoSaveScheduler`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record or advance the active `WriteEpoch` fencing token for `instance_id`.
    pub fn set_write_lease_epoch(
        &mut self,
        instance_id: &str,
        write_lease_epoch: u64,
    ) -> Result<(), WorldPersistenceError> {
        if write_lease_epoch == 0 {
            return Err(GamePersistenceError::StaleWriteEpoch {
                presented: 0,
                active: 1,
            }
            .into());
        }
        let cursor = self.cursors.entry(instance_id.to_owned()).or_default();
        if write_lease_epoch < cursor.write_lease_epoch {
            return Err(GamePersistenceError::StaleWriteEpoch {
                presented: write_lease_epoch,
                active: cursor.write_lease_epoch,
            }
            .into());
        }
        cursor.write_lease_epoch = write_lease_epoch;
        Ok(())
    }

    /// Determine whether an auto-save is due for `instance_id` at `(tick, now_mono_ms)`
    /// under `policy`.
    #[must_use]
    pub fn is_due(
        &self,
        instance_id: &str,
        policy: &InstancePersistencePolicy,
        tick: u64,
        now_mono_ms: u64,
    ) -> bool {
        let Some(cursor) = self.cursors.get(instance_id) else {
            return true;
        };
        if !cursor.has_saved {
            return true;
        }
        match policy {
            InstancePersistencePolicy::Ephemeral { .. } => false,
            InstancePersistencePolicy::AutoSaved {
                autosave_every_ticks,
                autosave_interval_ms,
                ..
            } => {
                let tick_due = *autosave_every_ticks > 0
                    && tick.saturating_sub(cursor.last_saved_tick) >= *autosave_every_ticks;
                let time_due = *autosave_interval_ms > 0
                    && now_mono_ms.saturating_sub(cursor.last_saved_mono_ms)
                        >= *autosave_interval_ms;
                tick_due || time_due
            }
            InstancePersistencePolicy::PinnedPermanent { .. } => {
                tick > cursor.last_saved_tick || now_mono_ms > cursor.last_saved_mono_ms
            }
        }
    }

    /// Conditionally persist an auto-save checkpoint when due (or when
    /// `force_milestone == true`), enforcing `WriteEpoch` fencing fail-closed.
    pub fn maybe_autosave(
        &mut self,
        store: &GamePersistenceStore,
        instance_id: &str,
        tick: u64,
        schema_version: u32,
        write_lease_epoch: u64,
        payload: &[u8],
        force_milestone: bool,
        now_mono_ms: u64,
    ) -> Result<Option<AutoSaveWriteOutcome>, WorldPersistenceError> {
        let inst = store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;
        assert_policy_ownership_invariant(&inst.policy)?;
        if !force_milestone && !self.is_due(instance_id, &inst.policy, tick, now_mono_ms) {
            return Ok(None);
        }
        self.set_write_lease_epoch(instance_id, write_lease_epoch)?;
        let outcome = store.put_autosave(
            instance_id,
            tick,
            schema_version,
            write_lease_epoch,
            payload,
            force_milestone,
            now_mono_ms,
            None,
        )?;
        let cursor = self.cursors.entry(instance_id.to_owned()).or_default();
        cursor.last_saved_tick = tick;
        cursor.last_saved_mono_ms = now_mono_ms;
        cursor.write_lease_epoch = write_lease_epoch;
        cursor.has_saved = true;
        Ok(Some(outcome))
    }

    /// Handle an M1 [`DrainCheckpointHook`] emitted before draining an
    /// `AutoSaved` pool instance by forcing a final milestone checkpoint into
    /// `store`.
    pub fn handle_drain_checkpoint_hook(
        &mut self,
        store: &GamePersistenceStore,
        hook: &DrainCheckpointHook,
        schema_version: u32,
        write_lease_epoch: u64,
        payload: &[u8],
        now_mono_ms: u64,
    ) -> Result<AutoSaveCheckpoint, WorldPersistenceError> {
        let outcome = self
            .maybe_autosave(
                store,
                &hook.instance_id,
                hook.last_sequence,
                schema_version,
                write_lease_epoch,
                payload,
                true,
                now_mono_ms,
            )?
            .ok_or_else(|| {
                WorldPersistenceError::OwnershipInvariantViolation(
                    "forced drain checkpoint unexpectedly skipped".into(),
                )
            })?;
        Ok(outcome.checkpoint)
    }
}

/// Runtime replay recorder for deterministic game/utility sessions.
///
/// Appends frames, emits periodic keyframe checkpoints every `keyframe_interval`
/// frames, and seals hash-chained [`ReplaySegmentSummary`] roots into
/// [`GamePersistenceStore`].
#[derive(Debug)]
pub struct ReplayRecorder {
    instance_id: String,
    keyframe_interval: u32,
    segment_frame_limit: u64,
    next_seq: u64,
    unsealed_frames: u64,
}

impl ReplayRecorder {
    /// Initialize a replay tape in `store` and return a live [`ReplayRecorder`].
    pub fn start(
        store: &GamePersistenceStore,
        header: &ReplayHeader,
        initial_state_bytes: &[u8],
        segment_frame_limit: u64,
    ) -> Result<Self, WorldPersistenceError> {
        store.init_replay(header, Some(initial_state_bytes))?;
        let existing_frames = store.list_replay_frames(&header.instance_id)?;
        let existing_segments = store.list_replay_segments(&header.instance_id)?;
        let sealed_upto = existing_segments
            .last()
            .map_or(0, |s| s.last_frame_seq.saturating_add(1));
        let next_seq = existing_frames.len() as u64;
        Ok(Self {
            instance_id: header.instance_id.clone(),
            keyframe_interval: header.keyframe_interval.max(1),
            segment_frame_limit: segment_frame_limit.max(1),
            next_seq,
            unsealed_frames: next_seq.saturating_sub(sealed_upto),
        })
    }

    /// Next frame sequence number to be recorded.
    #[must_use]
    pub const fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Record one deterministic action frame + post-action state bytes.
    ///
    /// Automatically stores `post_state_bytes` as a keyframe whenever
    /// `seq % keyframe_interval == 0` (or `force_keyframe == true`), and seals
    /// a segment automatically once `unsealed_frames >= segment_frame_limit`.
    pub fn record_action(
        &mut self,
        store: &GamePersistenceStore,
        tick: u64,
        recorded_at_mono_ms: u64,
        actor_id: impl Into<String>,
        action_json: impl Into<String>,
        post_state_bytes: &[u8],
        force_keyframe: bool,
    ) -> Result<(ReplayFrame, Option<ReplaySegmentSummary>), WorldPersistenceError> {
        let seq = self.next_seq;
        let digest = *blake3::hash(post_state_bytes).as_bytes();
        let emit_kf = force_keyframe || seq.is_multiple_of(u64::from(self.keyframe_interval));
        let frame = ReplayFrame {
            seq,
            tick,
            recorded_at_mono_ms,
            actor_id: actor_id.into(),
            action_json: action_json.into(),
            post_state_blake3: digest,
            keyframe_blob_id: emit_kf.then_some(digest),
        };
        let committed = store.append_replay_frame(
            &self.instance_id,
            frame,
            emit_kf.then_some(post_state_bytes),
        )?;
        self.next_seq = self.next_seq.saturating_add(1);
        self.unsealed_frames = self.unsealed_frames.saturating_add(1);

        let sealed = if self.unsealed_frames >= self.segment_frame_limit {
            let seg = store.seal_replay_segment(&self.instance_id, None)?;
            self.unsealed_frames = 0;
            Some(seg)
        } else {
            None
        };
        Ok((committed, sealed))
    }

    /// Explicitly seal any remaining unsealed frames into a final
    /// [`ReplaySegmentSummary`]. Returns `Ok(None)` when no unsealed frames exist.
    pub fn flush_segment(
        &mut self,
        store: &GamePersistenceStore,
        audit_blob_bytes: Option<&[u8]>,
    ) -> Result<Option<ReplaySegmentSummary>, WorldPersistenceError> {
        if self.unsealed_frames == 0 {
            return Ok(None);
        }
        let seg = store.seal_replay_segment(&self.instance_id, audit_blob_bytes)?;
        self.unsealed_frames = 0;
        Ok(Some(seg))
    }
}

/// Validate a hosted backup service base URL fail-closed:
/// - Parsed strictly via [`reqwest::Url::parse`]
/// - Accepts `https://<host>...`
/// - Accepts `http://<host>...` **ONLY** when `<host>` is loopback
///   (`localhost`, `127.0.0.1`, or `[::1]`)
/// - Strictly rejects non-loopback cleartext `http://`, embedded credentials,
///   query strings (`?`), fragments (`#`), backslashes (`\`), control characters,
///   or non-HTTP(S) schemes.
pub fn validate_hosted_backup_url(raw: &str) -> Result<String, WorldPersistenceError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Err(WorldPersistenceError::InvalidHostedUrl {
            url: raw.to_owned(),
            detail:
                "URL must be non-empty and contain no whitespace, backslashes, or control chars"
                    .into(),
        });
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|err| WorldPersistenceError::InvalidHostedUrl {
            url: raw.to_owned(),
            detail: format!("invalid URL: {err}"),
        })?;
    let is_http = match parsed.scheme() {
        "https" => false,
        "http" => true,
        _ => {
            return Err(WorldPersistenceError::InvalidHostedUrl {
                url: raw.to_owned(),
                detail: "URL scheme must be https:// (or loopback http://)".into(),
            });
        }
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(WorldPersistenceError::InvalidHostedUrl {
            url: raw.to_owned(),
            detail: "URL must not embed credentials".into(),
        });
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(WorldPersistenceError::InvalidHostedUrl {
            url: raw.to_owned(),
            detail: "hosted backup base URL must not contain query or fragment components".into(),
        });
    }
    let Some(host) = parsed.host_str() else {
        return Err(WorldPersistenceError::InvalidHostedUrl {
            url: raw.to_owned(),
            detail: "missing host in URL".into(),
        });
    };
    if is_http {
        let host_lower = host.to_ascii_lowercase();
        let is_loopback =
            host_lower == "localhost" || host_lower == "127.0.0.1" || host_lower == "[::1]";
        if !is_loopback {
            return Err(WorldPersistenceError::InvalidHostedUrl {
                url: raw.to_owned(),
                detail: format!(
                    "cleartext http:// is strictly forbidden for non-loopback host `{host}`"
                ),
            });
        }
    }
    Ok(trimmed.to_owned())
}

fn validate_backup_id(backup_id: &str) -> Result<(), WorldPersistenceError> {
    if backup_id.is_empty()
        || backup_id.len() > 128
        || backup_id == "."
        || backup_id.starts_with('.')
        || backup_id.ends_with('.')
        || backup_id.contains("..")
        || !backup_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(WorldPersistenceError::InvalidBackupId(backup_id.to_owned()));
    }
    Ok(())
}

/// Receipt returned by [`HostedBackupSyncClient::push_backup`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedBackupPushReceipt {
    /// Backup identifier accepted by the hosted service.
    pub backup_id: String,
    /// Verified manifest BLAKE3 digest.
    pub manifest_digest: String,
    /// Verified archive BLAKE3 digest.
    pub archive_blake3: String,
    /// Archive size in bytes.
    pub archive_bytes: u64,
    /// Optional custody record updated in [`HostedGraphSyncCoordinator`].
    pub custody: Option<CustodyRecord>,
}

/// Receipt returned by [`HostedBackupSyncClient::pull_backup`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedBackupPullReceipt {
    /// Backup identifier pulled from the hosted service.
    pub backup_id: String,
    /// Local path where the verified `IDBUNDLE/2` archive was atomically written.
    pub output_path: PathBuf,
    /// Full local streaming verification report.
    pub verification: NodeBackupVerification,
}

/// Fail-closed HTTP client pushing and pulling verified `IDBUNDLE/2` node
/// backups to/from a central hosted `id` service.
#[derive(Clone, Debug)]
pub struct HostedBackupSyncClient {
    base_url: String,
    bearer_token: Option<String>,
    http: reqwest::Client,
    max_archive_bytes: u64,
}

impl HostedBackupSyncClient {
    /// Construct a new [`HostedBackupSyncClient`] targeting `base_url`.
    ///
    /// Rejects non-loopback cleartext `http://` fail-closed via
    /// [`validate_hosted_backup_url`], disables HTTP redirects (preventing
    /// SSRF and TLS-downgrade bypasses), and applies explicit connect/request
    /// timeouts.
    pub fn new(
        base_url: &str,
        bearer_token: Option<String>,
    ) -> Result<Self, WorldPersistenceError> {
        let base_url = validate_hosted_backup_url(base_url)?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|err| WorldPersistenceError::Http(err.to_string()))?;
        Ok(Self {
            base_url,
            bearer_token,
            http,
            max_archive_bytes: DEFAULT_MAX_ARCHIVE_BYTES,
        })
    }

    /// Override the maximum accepted streaming download size in bytes.
    #[must_use]
    pub const fn with_max_archive_bytes(mut self, max_archive_bytes: u64) -> Self {
        self.max_archive_bytes = max_archive_bytes;
        self
    }

    /// Validated hosted backup service base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Verify a local `IDBUNDLE/2` archive, enqueue its manifest digest into an
    /// optional [`HostedGraphSyncCoordinator`], upload it to the hosted service
    /// (`POST /api/backup/verify?store=1`), and advance custody to `accepted`
    /// (and `retained-until` if `retain_until_ms` is returned/requested).
    pub async fn push_backup(
        &self,
        archive_path: &Path,
        mut coordinator: Option<&mut HostedGraphSyncCoordinator>,
        retain_until_ms: Option<u64>,
        now_ms: u64,
    ) -> Result<HostedBackupPushReceipt, WorldPersistenceError> {
        let verified = verify_node_backup(archive_path)?;
        let manifest_digest_bytes = verified
            .manifest
            .manifest_digest_bytes()
            .map_err(NodeBackupError::from)?;

        if let Some(coord) = coordinator.as_deref_mut() {
            let _ = coord.enqueue_backup_manifest(manifest_digest_bytes, now_ms);
        }

        let payload = fs::read(archive_path)?;
        let url = format!("{}/api/backup/verify?store=1", self.base_url);
        let mut req = self
            .http
            .post(&url)
            .header(reqwest::header::CONTENT_TYPE, IDBUNDLE_V2_MEDIA_TYPE)
            .header("x-id-backup-id", &verified.manifest.backup_id)
            .header("x-id-archive-blake3", &verified.archive_blake3)
            .body(payload);
        if let Some(token) = &self.bearer_token {
            req = req.bearer_auth(token);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| WorldPersistenceError::Http(err.to_string()))?;
        let status = resp.status();
        let body_bytes = resp
            .bytes()
            .await
            .map_err(|err| WorldPersistenceError::Http(err.to_string()))?;
        if !status.is_success() {
            let body_text = String::from_utf8_lossy(&body_bytes);
            return Err(WorldPersistenceError::Http(format!(
                "hosted backup push returned {status}: {body_text}"
            )));
        }

        let parsed: serde_json::Value = serde_json::from_slice(&body_bytes)
            .map_err(|err| WorldPersistenceError::Http(format!("invalid JSON receipt: {err}")))?;
        let remote_digest = parsed
            .get("archive_blake3")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if remote_digest != verified.archive_blake3 {
            return Err(WorldPersistenceError::DigestMismatch {
                expected: verified.archive_blake3,
                actual: remote_digest.to_owned(),
            });
        }

        let mut custody = None;
        if let Some(coord) = coordinator {
            custody = coord.mark_backup_manifest_accepted(
                manifest_digest_bytes,
                self.base_url.clone(),
                now_ms,
            );
            if let (Some(until_ms), Some(rec)) = (retain_until_ms, custody.as_ref())
                && let Some(retained) = coord.record_retention_commitment_for_kind(
                    &rec.item_id,
                    TrackedItemKind::BackupManifest,
                    self.base_url.clone(),
                    until_ms,
                    now_ms,
                )
            {
                custody = Some(retained);
            }
        }

        Ok(HostedBackupPushReceipt {
            backup_id: verified.manifest.backup_id,
            manifest_digest: verified.manifest.manifest_digest,
            archive_blake3: verified.archive_blake3,
            archive_bytes: verified.archive_bytes,
            custody,
        })
    }

    /// Download a hosted `IDBUNDLE/2` archive (`GET /api/backup/{backup_id}/download`),
    /// stream into a sibling temp file, verify BLAKE3 + full `IDBUNDLE/2`
    /// integrity before atomically publishing to `output_path`.
    pub async fn pull_backup(
        &self,
        backup_id: &str,
        output_path: &Path,
        expected_archive_blake3: Option<&str>,
    ) -> Result<HostedBackupPullReceipt, WorldPersistenceError> {
        validate_backup_id(backup_id)?;
        let url = format!("{}/api/backup/{backup_id}/download", self.base_url);
        let mut req = self.http.get(&url);
        if let Some(token) = &self.bearer_token {
            req = req.bearer_auth(token);
        }
        let mut resp = req
            .send()
            .await
            .map_err(|err| WorldPersistenceError::Http(err.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(WorldPersistenceError::Http(format!(
                "hosted backup pull returned {status}: {text}"
            )));
        }
        if let Some(content_len) = resp.content_length()
            && content_len > self.max_archive_bytes
        {
            return Err(NodeBackupError::ArchiveTooLarge {
                actual: content_len,
                limit: self.max_archive_bytes,
            }
            .into());
        }

        let out_parent = output_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(out_parent)?;
        let tmp_path = out_parent.join(format!(
            ".pull-backup-{}-{}.tmp",
            std::process::id(),
            TEMP_NONCE.fetch_add(1, Ordering::Relaxed)
        ));

        let stream_res: Result<(), WorldPersistenceError> = async {
            let mut tmp_file = File::create(&tmp_path)?;
            let mut written = 0_u64;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|err| WorldPersistenceError::Http(err.to_string()))?
            {
                let next_written = written.saturating_add(chunk.len() as u64);
                if next_written > self.max_archive_bytes {
                    return Err(NodeBackupError::ArchiveTooLarge {
                        actual: next_written,
                        limit: self.max_archive_bytes,
                    }
                    .into());
                }
                tmp_file.write_all(&chunk)?;
                written = next_written;
            }
            tmp_file.flush()?;
            tmp_file.sync_all()?;
            Ok(())
        }
        .await;
        if let Err(err) = stream_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        let verified = match verify_node_backup(&tmp_path) {
            Ok(v) => v,
            Err(err) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(err.into());
            }
        };

        if let Some(expected) = expected_archive_blake3
            && verified.archive_blake3 != expected
        {
            let _ = fs::remove_file(&tmp_path);
            return Err(WorldPersistenceError::DigestMismatch {
                expected: expected.to_owned(),
                actual: verified.archive_blake3,
            });
        }

        if let Err(err) = fs::rename(&tmp_path, output_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        Ok(HostedBackupPullReceipt {
            backup_id: backup_id.to_owned(),
            output_path: output_path.to_path_buf(),
            verification: verified,
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn policy_strategy() -> impl Strategy<Value = InstancePersistencePolicy> {
        prop_oneof![
            Just(InstancePersistencePolicy::default_ephemeral()),
            (
                1u64..=10_000,
                100u64..=3_600_000,
                1u32..=32,
                any::<bool>(),
                any::<bool>()
            )
                .prop_map(|(every, interval_ms, keep, keep_replay, backup)| {
                    InstancePersistencePolicy::AutoSaved {
                        autosave_every_ticks: every,
                        autosave_interval_ms: interval_ms,
                        keep_latest_checkpoints: keep,
                        keep_replay,
                        backup_to_hosted: backup,
                        retention_grace_ms: 60_000,
                    }
                },),
            ("[a-z0-9_-]{1,32}", prop::array::uniform32(1u8..=255u8)).prop_map(
                |(reason, actor)| InstancePersistencePolicy::PinnedPermanent {
                    pin_reason: reason,
                    pinned_by: actor,
                    preserve_full_replay: true,
                    preserve_all_checkpoints: true,
                    replicate_to_hosted: true,
                },
            ),
        ]
    }

    proptest! {
        #[test]
        fn prop_policy_ownership_scope_and_pool_class_roundtrip_preserve_invariants(
            policy in policy_strategy(),
            instance_id in "[a-z0-9_-]{1,24}",
            actor in prop::array::uniform32(any::<u8>()),
        ) {
            prop_assert!(assert_policy_ownership_invariant(&policy).is_ok());
            let scope = policy_durability_ownership_scope(&policy);
            match &policy {
                InstancePersistencePolicy::Ephemeral { .. } => {
                    prop_assert_eq!(scope, OwnershipScope::WorldSession);
                }
                InstancePersistencePolicy::AutoSaved { .. }
                | InstancePersistencePolicy::PinnedPermanent { .. } => {
                    prop_assert_eq!(scope, OwnershipScope::LocalOwner);
                }
            }

            let pool_class = policy_to_pool_class(&policy, &instance_id);
            if let InstancePersistenceClass::AutoSaved { checkpoint_interval_secs } = pool_class {
                prop_assert!(checkpoint_interval_secs >= 1);
            }
            let roundtrip = pool_class_to_default_policy(&pool_class, actor);
            prop_assert!(assert_policy_ownership_invariant(&roundtrip).is_ok());
            if let InstancePersistencePolicy::PinnedPermanent { pin_reason, pinned_by, .. } = roundtrip {
                prop_assert!(!pin_reason.trim().is_empty());
                prop_assert_ne!(pinned_by, [0_u8; 32]);
            }
        }

        #[test]
        fn prop_autosave_scheduler_enforces_nonzero_monotonic_epochs(
            instance_id in "[a-z0-9_-]{1,24}",
            e1 in 1u64..1_000_000,
            delta in 0u64..1_000_000,
            tick in any::<u64>(),
            now_ms in any::<u64>(),
        ) {
            let mut sched = AutoSaveScheduler::new();
            prop_assert!(sched.set_write_lease_epoch(&instance_id, 0).is_err());
            prop_assert!(sched.is_due(
                &instance_id,
                &InstancePersistencePolicy::default_autosaved(),
                tick,
                now_ms,
            ));

            let e2 = e1.saturating_add(delta);
            prop_assert!(sched.set_write_lease_epoch(&instance_id, e1).is_ok());
            prop_assert!(sched.set_write_lease_epoch(&instance_id, e2).is_ok());
            if e2 > 1 {
                prop_assert!(sched.set_write_lease_epoch(&instance_id, e2 - 1).is_err());
            }
        }

        #[test]
        fn prop_validate_hosted_backup_url_enforces_tls_and_loopback_policy(
            host in r"[a-z]{1,12}\.[a-z]{2,6}",
            path in "[a-z0-9/_-]{0,24}",
            port in 1024u16..=65535u16,
            loopback in prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
        ) {
            let clean_path = path.trim_matches('/');
            let https_url = if clean_path.is_empty() {
                format!("https://{host}/")
            } else {
                format!("https://{host}/{clean_path}/")
            };
            let normalized = validate_hosted_backup_url(&https_url).unwrap();
            prop_assert!(!normalized.ends_with('/'));

            let loopback_url = format!("http://{loopback}:{port}/backups");
            prop_assert!(validate_hosted_backup_url(&loopback_url).is_ok());

            let cleartext_remote = format!("http://{host}/backups");
            prop_assert!(validate_hosted_backup_url(&cleartext_remote).is_err());
            prop_assert!(validate_hosted_backup_url(&format!("https://user:pass@{host}")).is_err(), "backup URL with credentials must be rejected");
            prop_assert!(validate_hosted_backup_url(&format!("https://{host}?k=v")).is_err(), "backup URL with query must be rejected");
            prop_assert!(validate_hosted_backup_url(&format!("https://{host}#frag")).is_err(), "backup URL with fragment must be rejected");
            prop_assert!(validate_hosted_backup_url(&format!("ftp://{host}/backups")).is_err(), "non-http(s) backup URL must be rejected");
        }

        #[test]
        fn prop_validate_backup_id_enforces_charset_length_and_dot_rules(
            head in "[A-Za-z0-9_-]{1,32}",
            tail in "[A-Za-z0-9_-]{1,32}",
            extra in 1usize..=32,
        ) {
            prop_assert!(validate_backup_id(&head).is_ok());
            prop_assert!(validate_backup_id(&format!("{head}.{tail}")).is_ok(), "dotted backup id must be accepted");
            prop_assert!(validate_backup_id("").is_err());
            prop_assert!(validate_backup_id(".").is_err());
            prop_assert!(validate_backup_id("..").is_err());
            prop_assert!(validate_backup_id(&format!(".{head}")).is_err(), "leading-dot backup id must be rejected");
            prop_assert!(validate_backup_id(&format!("{head}.")).is_err(), "trailing-dot backup id must be rejected");
            prop_assert!(validate_backup_id(&format!("{head}..{tail}")).is_err(), "double-dot backup id must be rejected");
            prop_assert!(validate_backup_id(&format!("{head}/{tail}")).is_err(), "slash in backup id must be rejected");
            prop_assert!(validate_backup_id(&"a".repeat(128 + extra)).is_err());
        }
    }

    #[test]
    fn hosted_backup_receipts_reject_unknown_fields() {
        let push = HostedBackupPushReceipt {
            backup_id: "backup-01".to_owned(),
            manifest_digest: "0".repeat(64),
            archive_blake3: "1".repeat(64),
            archive_bytes: 1024,
            custody: None,
        };
        let mut push_val = serde_json::to_value(&push).expect("serialize HostedBackupPushReceipt");
        assert_eq!(
            serde_json::from_value::<HostedBackupPushReceipt>(push_val.clone())
                .expect("roundtrip HostedBackupPushReceipt"),
            push
        );
        push_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<HostedBackupPushReceipt>(push_val)
            .expect_err("HostedBackupPushReceipt must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let pull_err = serde_json::from_str::<HostedBackupPullReceipt>(
            r#"{"unexpected_extra":true,"backup_id":"backup-01","output_path":"/tmp/backup.idbundle","verification":{}}"#,
        )
        .expect_err("HostedBackupPullReceipt must reject unknown fields");
        assert!(
            pull_err.to_string().contains("unknown field"),
            "unexpected error: {pull_err}"
        );
    }
}
