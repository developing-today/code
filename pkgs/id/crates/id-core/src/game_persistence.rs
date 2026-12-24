//! Unified game and utility instance persistence contracts (`#22304`, `#18437`).
//!
//! Zero ambient clocks: all transitions consume caller-supplied `now_mono_ms: u64`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::jini_lease::LeaseDomain;

/// Unique NUL-terminated domain tag for deterministic replay segment roots.
pub const REPLAY_SEGMENT_ROOT_DOMAIN: &[u8] = b"developing-today/id/replay-segment-root/v1\0";
/// Unique NUL-terminated domain tag for replay header digests.
pub const REPLAY_HEADER_DIGEST_DOMAIN: &[u8] = b"developing-today/id/replay-header/v1\0";
/// Unique NUL-terminated domain tag for replay frame digests.
pub const REPLAY_FRAME_DIGEST_DOMAIN: &[u8] = b"developing-today/id/replay-frame/v1\0";
/// Unique NUL-terminated domain tag for auto-save checkpoint digests.
pub const AUTOSAVE_CHECKPOINT_DOMAIN: &[u8] = b"developing-today/id/autosave-checkpoint/v1\0";
/// Maximum permitted byte length of an instance, app, or world identifier.
pub const MAX_IDENTIFIER_BYTES: usize = 128;
/// Maximum permitted byte length of a policy pin or transition reason.
pub const MAX_REASON_BYTES: usize = 256;
/// Maximum permitted number of players declared in one [`ReplayHeader`].
pub const MAX_REPLAY_PLAYERS: usize = 64;
/// Canonical maximum byte length for a single auto-save checkpoint payload (16 MiB).
pub const MAX_AUTOSAVE_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

/// Fail-closed errors returned across persistence policy, auto-save, and replay
/// verification operations.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum GamePersistenceError {
    /// Attempted to bind an expiring durability lease to a local-owned policy.
    #[error("local-owned persistence policy `{policy}` cannot expire on a lease timer")]
    LocalOwnershipCannotExpire {
        /// Canonical `snake_case` policy label.
        policy: &'static str,
    },
    /// A required identifier or policy parameter failed validation.
    #[error("invalid field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Validation failure detail.
        detail: String,
    },
    /// Policy demotion was attempted without explicit audited authorization.
    #[error("demotion from `{from}` to `{to}` requires explicit audited authorization")]
    DemotionNotAuthorized {
        /// Previous policy kind.
        from: &'static str,
        /// Requested policy kind.
        to: &'static str,
    },
    /// Auto-save presented a stale `write_lease_epoch` below the active writer epoch.
    #[error("stale write lease epoch {presented} (active epoch is {active})")]
    StaleWriteEpoch {
        /// Epoch presented by the caller.
        presented: u64,
        /// Active writer epoch recorded for the instance.
        active: u64,
    },
    /// Auto-save presented a non-advancing checkpoint sequence number.
    #[error("stale or non-advancing checkpoint seq {presented} (latest is {latest})")]
    StaleCheckpointSeq {
        /// Sequence presented by the caller.
        presented: u64,
        /// Latest committed checkpoint sequence.
        latest: u64,
    },
    /// Auto-save `prev_checkpoint_blake3` did not match the previous checkpoint digest.
    #[error("checkpoint chain link mismatch")]
    CheckpointChainBroken,
    /// Auto-save payload blob digest disagreed with `state_blake3`.
    #[error("autosave payload_blob_id does not match state_blake3")]
    CheckpointBlobDigestMismatch,
    /// Auto-save tick or monotonic timestamp regressed below the prior checkpoint.
    #[error("autosave monotonic progression regressed on `{field}`")]
    CheckpointRegression {
        /// Regressing field name (`tick` or `saved_at_mono_ms`).
        field: &'static str,
    },
    /// Replay tape contained zero frames when at least one was required.
    #[error("replay tape has no frames")]
    ReplayEmpty,
    /// Replay frame sequence had a gap (`expected != found`).
    #[error("replay sequence gap: expected {expected}, found {found}")]
    ReplaySequenceGap {
        /// Expected contiguous sequence number.
        expected: u64,
        /// Actual sequence number observed.
        found: u64,
    },
    /// Replay tape contained a duplicate or forked sequence/segment number.
    #[error("replay duplicate or forked {kind} at sequence {seq}")]
    ReplayDuplicateOrFork {
        /// `"frame"` or `"segment"`.
        kind: &'static str,
        /// Conflicting sequence number.
        seq: u64,
    },
    /// Replay frame tick or timestamp ran backwards.
    #[error("replay frame {seq} regressed `{field}`")]
    ReplayNonMonotonic {
        /// Offending frame sequence.
        seq: u64,
        /// Regressing field name.
        field: &'static str,
    },
    /// Replay keyframe blob was missing or failed BLAKE3 verification.
    #[error("replay keyframe at frame {seq} failed BLAKE3 verification")]
    ReplayKeyframeDigestMismatch {
        /// Frame carrying the invalid or missing keyframe.
        seq: u64,
    },
    /// Replay segment summary failed root or range verification.
    #[error("replay segment {segment_seq} integrity mismatch: {detail}")]
    ReplaySegmentMismatch {
        /// Offending segment sequence.
        segment_seq: u64,
        /// Mismatch detail.
        detail: String,
    },
    /// Auto-save payload was empty (`0` bytes).
    #[error("autosave payload must not be empty")]
    EmptyAutosavePayload,
    /// Auto-save payload exceeded [`MAX_AUTOSAVE_PAYLOAD_BYTES`].
    #[error("autosave payload size {actual} bytes exceeds limit {limit} bytes")]
    AutosavePayloadTooLarge {
        /// Actual payload byte count.
        actual: usize,
        /// Configured ceiling in bytes.
        limit: usize,
    },
    /// Seek target sequence or tick is outside the recorded replay tape.
    #[error("replay seek target out of range: {detail}")]
    SeekTargetOutOfRange {
        /// Out-of-range detail.
        detail: String,
    },
}

fn invalid_field(field: &'static str, detail: impl Into<String>) -> GamePersistenceError {
    GamePersistenceError::InvalidField {
        field,
        detail: detail.into(),
    }
}

fn seg_mismatch(segment_seq: u64, detail: impl Into<String>) -> GamePersistenceError {
    GamePersistenceError::ReplaySegmentMismatch {
        segment_seq,
        detail: detail.into(),
    }
}

/// Validate a bounded safe identifier (`1..=MAX_IDENTIFIER_BYTES`, ASCII
/// `[A-Za-z0-9._:-]`, not `"."`, and containing no `".."`).
pub fn validate_identifier(field: &'static str, raw: &str) -> Result<(), GamePersistenceError> {
    let ok = !raw.is_empty()
        && raw.len() <= MAX_IDENTIFIER_BYTES
        && raw != "."
        && !raw.contains("..")
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'));
    if !ok {
        return Err(invalid_field(field, "invalid identifier"));
    }
    Ok(())
}

/// Validate a bounded non-empty control-free audit reason (`1..=MAX_REASON_BYTES`).
pub fn validate_reason(field: &'static str, raw: &str) -> Result<(), GamePersistenceError> {
    if raw.trim().is_empty()
        || raw.len() > MAX_REASON_BYTES
        || raw.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(invalid_field(field, "invalid audit reason"));
    }
    Ok(())
}

/// Validate an auto-save payload against non-empty and [`MAX_AUTOSAVE_PAYLOAD_BYTES`] bounds.
pub const fn validate_autosave_payload(payload: &[u8]) -> Result<(), GamePersistenceError> {
    if payload.is_empty() {
        return Err(GamePersistenceError::EmptyAutosavePayload);
    }
    if payload.len() > MAX_AUTOSAVE_PAYLOAD_BYTES {
        return Err(GamePersistenceError::AutosavePayloadTooLarge {
            actual: payload.len(),
            limit: MAX_AUTOSAVE_PAYLOAD_BYTES,
        });
    }
    Ok(())
}

/// Unified persistence policy governing an active or archived game/utility instance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstancePersistencePolicy {
    /// Ephemeral session bound to [`LeaseDomain::WorldSession`].
    Ephemeral {
        /// Session lease duration in monotonic milliseconds (`> 0`).
        session_lease_ttl_ms: u64,
        /// Tombstone grace duration after session close in milliseconds.
        grace_after_close_ms: u64,
    },
    /// Crash-safe auto-saved instance owned locally with `WriteEpoch` fencing.
    AutoSaved {
        /// Auto-save trigger cadence by simulation ticks/turns (`>= 1` if interval is 0).
        autosave_every_ticks: u64,
        /// Auto-save trigger cadence by monotonic milliseconds (`>= 1` if ticks is 0).
        autosave_interval_ms: u64,
        /// Number of most-recent non-milestone checkpoints retained (`>= 1`).
        keep_latest_checkpoints: u32,
        /// Whether deterministic replay frames and segments are retained.
        keep_replay: bool,
        /// Whether checkpoints/manifests should queue for hosted backup sync.
        backup_to_hosted: bool,
        /// Grace window for tombstoning superseded checkpoints in milliseconds.
        retention_grace_ms: u64,
    },
    /// Permanently pinned instance under non-expiring `LocalOwner` durability.
    PinnedPermanent {
        /// Non-empty human/machine reason explaining why this instance is pinned.
        pin_reason: String,
        /// 32-byte Ed25519 public key (or non-zero actor ID) that pinned the instance.
        pinned_by: [u8; 32],
        /// Whether every replay frame, keyframe, and segment is permanently preserved.
        preserve_full_replay: bool,
        /// Whether every historical auto-save checkpoint is permanently preserved.
        preserve_all_checkpoints: bool,
        /// Whether permanent backups replicate to the central hosted service.
        replicate_to_hosted: bool,
    },
}

impl InstancePersistencePolicy {
    /// Default [`Self::Ephemeral`] policy (5 min lease, 60 s grace).
    #[must_use]
    pub const fn default_ephemeral() -> Self {
        Self::Ephemeral {
            session_lease_ttl_ms: 300_000,
            grace_after_close_ms: 60_000,
        }
    }

    /// Default [`Self::AutoSaved`] policy (every 30 ticks / 15 s, keep 5, replay & hosted on).
    #[must_use]
    pub const fn default_autosaved() -> Self {
        Self::AutoSaved {
            autosave_every_ticks: 30,
            autosave_interval_ms: 15_000,
            keep_latest_checkpoints: 5,
            keep_replay: true,
            backup_to_hosted: true,
            retention_grace_ms: 60_000,
        }
    }

    /// Canonical lowercase wire label.
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Ephemeral { .. } => "ephemeral",
            Self::AutoSaved { .. } => "auto_saved",
            Self::PinnedPermanent { .. } => "pinned_permanent",
        }
    }

    /// Monotonic durability rank (`0` = `Ephemeral`, `1` = `AutoSaved`, `2` = `PinnedPermanent`).
    #[must_use]
    pub const fn tier_rank(&self) -> u8 {
        match self {
            Self::Ephemeral { .. } => 0,
            Self::AutoSaved { .. } => 1,
            Self::PinnedPermanent { .. } => 2,
        }
    }

    /// Returns `true` iff this policy is [`Self::PinnedPermanent`].
    #[must_use]
    pub const fn is_pinned_permanent(&self) -> bool {
        matches!(self, Self::PinnedPermanent { .. })
    }

    /// Returns `true` iff saved state durability is locally owned and never expires.
    #[must_use]
    pub const fn is_local_non_expiring(&self) -> bool {
        !matches!(self, Self::Ephemeral { .. })
    }

    /// Durability lease domain, or `None` for non-expiring local-owned policies.
    #[must_use]
    pub const fn durability_lease_domain(&self) -> Option<LeaseDomain> {
        match self {
            Self::Ephemeral { .. } => Some(LeaseDomain::WorldSession),
            Self::AutoSaved { .. } | Self::PinnedPermanent { .. } => None,
        }
    }

    /// Require an expiring durability lease domain, failing closed for local-owned policies.
    pub const fn require_durability_lease_domain(
        &self,
    ) -> Result<LeaseDomain, GamePersistenceError> {
        match self.durability_lease_domain() {
            Some(domain) => Ok(domain),
            None => Err(GamePersistenceError::LocalOwnershipCannotExpire {
                policy: self.kind_str(),
            }),
        }
    }

    /// Lease domain governing live writer/session liveness.
    #[must_use]
    pub const fn writer_liveness_lease_domain(&self) -> LeaseDomain {
        match self {
            Self::Ephemeral { .. } => LeaseDomain::WorldSession,
            Self::AutoSaved { .. } | Self::PinnedPermanent { .. } => LeaseDomain::WriteEpoch,
        }
    }

    /// Returns `true` iff moving from `self` to `next` strictly increases durability.
    #[must_use]
    pub const fn is_promotion_to(&self, next: &Self) -> bool {
        next.tier_rank() > self.tier_rank()
    }

    /// Returns `true` iff moving from `self` to `next` reduces durability.
    #[must_use]
    pub const fn is_demotion_to(&self, next: &Self) -> bool {
        next.tier_rank() < self.tier_rank()
    }

    /// Validate all structural invariants of this policy fail-closed.
    pub fn validate(&self) -> Result<(), GamePersistenceError> {
        match self {
            Self::Ephemeral {
                session_lease_ttl_ms,
                ..
            } => {
                if *session_lease_ttl_ms == 0 {
                    return Err(invalid_field("session_lease_ttl_ms", "must be > 0"));
                }
            }
            Self::AutoSaved {
                autosave_every_ticks,
                autosave_interval_ms,
                keep_latest_checkpoints,
                ..
            } => {
                if *autosave_every_ticks == 0 && *autosave_interval_ms == 0 {
                    return Err(invalid_field(
                        "autosave_cadence",
                        "autosave_every_ticks or autosave_interval_ms must be > 0",
                    ));
                }
                if *keep_latest_checkpoints == 0 {
                    return Err(invalid_field("keep_latest_checkpoints", "must be >= 1"));
                }
            }
            Self::PinnedPermanent {
                pin_reason,
                pinned_by,
                ..
            } => {
                validate_reason("pin_reason", pin_reason)?;
                if *pinned_by == [0_u8; 32] {
                    return Err(invalid_field("pinned_by", "actor key must be non-zero"));
                }
            }
        }
        Ok(())
    }
}

/// Direction of one persisted policy transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyTransitionKind {
    /// Monotonic durability upgrade (`Ephemeral -> AutoSaved -> PinnedPermanent`).
    Promote,
    /// Parameter update within the same persistence tier.
    UpdateSameTier,
    /// Explicit, audited durability downgrade (never silent).
    AuditedDemote,
}

/// Immutable audit record persisted whenever an instance's persistence policy
/// changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyTransitionRecord {
    /// Target instance identifier.
    pub instance_id: String,
    /// 1-based monotonic transition sequence number for this instance.
    pub seq: u64,
    /// Policy prior to transition.
    pub from_policy: InstancePersistencePolicy,
    /// Policy after transition.
    pub to_policy: InstancePersistencePolicy,
    /// Classified transition direction.
    pub kind: PolicyTransitionKind,
    /// Mandatory non-empty audit reason.
    pub reason: String,
    /// 32-byte non-zero actor/operator key that authorized this transition.
    pub actor: [u8; 32],
    /// Caller-supplied monotonic timestamp in milliseconds.
    pub transitioned_at_mono_ms: u64,
}

impl PolicyTransitionRecord {
    /// Construct and validate a [`PolicyTransitionRecord`].
    pub fn new(
        instance_id: impl Into<String>,
        seq: u64,
        from_policy: InstancePersistencePolicy,
        to_policy: InstancePersistencePolicy,
        reason: impl Into<String>,
        actor: [u8; 32],
        allow_demotion: bool,
        transitioned_at_mono_ms: u64,
    ) -> Result<Self, GamePersistenceError> {
        let (instance_id, reason) = (instance_id.into(), reason.into());
        validate_identifier("instance_id", &instance_id)?;
        validate_reason("reason", &reason)?;
        from_policy.validate()?;
        to_policy.validate()?;
        if seq == 0 {
            return Err(invalid_field("seq", "transition seq must be >= 1"));
        }
        if actor == [0_u8; 32] {
            return Err(invalid_field("actor", "actor key must be non-zero"));
        }
        let kind = if from_policy.is_promotion_to(&to_policy) {
            PolicyTransitionKind::Promote
        } else if from_policy.is_demotion_to(&to_policy) {
            if !allow_demotion {
                return Err(GamePersistenceError::DemotionNotAuthorized {
                    from: from_policy.kind_str(),
                    to: to_policy.kind_str(),
                });
            }
            PolicyTransitionKind::AuditedDemote
        } else {
            PolicyTransitionKind::UpdateSameTier
        };
        Ok(Self {
            instance_id,
            seq,
            from_policy,
            to_policy,
            kind,
            reason,
            actor,
            transitioned_at_mono_ms,
        })
    }
}

/// One hash-chained, epoch-fenced crash-safe auto-save checkpoint record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoSaveCheckpoint {
    /// Instance identifier.
    pub instance_id: String,
    /// Packaged game or utility app identifier.
    pub app_id: String,
    /// Strictly increasing 1-based checkpoint sequence number.
    pub seq: u64,
    /// Simulation tick or turn counter at checkpoint time.
    pub tick: u64,
    /// Application state schema version.
    pub schema_version: u32,
    /// BLAKE3-256 digest of the raw serialized state payload.
    pub state_blake3: [u8; 32],
    /// Digest of the immediately preceding checkpoint (`None` iff `seq == 1`).
    pub prev_checkpoint_blake3: Option<[u8; 32]>,
    /// Monotonic `WriteEpoch` fencing token held by the writer.
    pub write_lease_epoch: u64,
    /// Caller-supplied monotonic save timestamp in milliseconds.
    pub saved_at_mono_ms: u64,
    /// Content-addressed blob identifier storing the checkpoint payload bytes.
    pub payload_blob_id: [u8; 32],
    /// Whether this checkpoint is a milestone snapshot exempt from rolling pruning.
    pub milestone: bool,
}

impl AutoSaveCheckpoint {
    /// Compute the deterministic domain-separated BLAKE3-256 digest of this checkpoint.
    #[must_use]
    pub fn checkpoint_digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(AUTOSAVE_CHECKPOINT_DOMAIN);
        hash_bytes(&mut h, self.instance_id.as_bytes());
        hash_bytes(&mut h, self.app_id.as_bytes());
        h.update(&self.seq.to_le_bytes());
        h.update(&self.tick.to_le_bytes());
        h.update(&self.schema_version.to_le_bytes());
        h.update(&self.state_blake3);
        hash_opt_32(&mut h, self.prev_checkpoint_blake3.as_ref());
        h.update(&self.write_lease_epoch.to_le_bytes());
        h.update(&self.saved_at_mono_ms.to_le_bytes());
        h.update(&self.payload_blob_id);
        h.update(&[u8::from(self.milestone)]);
        *h.finalize().as_bytes()
    }

    /// Validate this checkpoint as the successor to `prev`.
    pub fn validate_next(&self, prev: Option<&Self>) -> Result<(), GamePersistenceError> {
        validate_identifier("instance_id", &self.instance_id)?;
        validate_identifier("app_id", &self.app_id)?;
        if self.seq == 0 {
            return Err(GamePersistenceError::StaleCheckpointSeq {
                presented: 0,
                latest: prev.map_or(0, |p| p.seq),
            });
        }
        if self.write_lease_epoch == 0 {
            return Err(GamePersistenceError::StaleWriteEpoch {
                presented: 0,
                active: prev.map_or(1, |p| p.write_lease_epoch),
            });
        }
        if self.payload_blob_id != self.state_blake3 {
            return Err(GamePersistenceError::CheckpointBlobDigestMismatch);
        }
        let Some(prior) = prev else {
            return if self.prev_checkpoint_blake3.is_some() {
                Err(GamePersistenceError::CheckpointChainBroken)
            } else {
                Ok(())
            };
        };
        if prior.instance_id != self.instance_id || prior.app_id != self.app_id {
            return Err(invalid_field(
                "instance_id",
                "checkpoint instance_id/app_id mismatch",
            ));
        }
        if self.write_lease_epoch < prior.write_lease_epoch {
            return Err(GamePersistenceError::StaleWriteEpoch {
                presented: self.write_lease_epoch,
                active: prior.write_lease_epoch,
            });
        }
        if self.seq <= prior.seq {
            return Err(GamePersistenceError::StaleCheckpointSeq {
                presented: self.seq,
                latest: prior.seq,
            });
        }
        if self.prev_checkpoint_blake3 != Some(prior.checkpoint_digest()) {
            return Err(GamePersistenceError::CheckpointChainBroken);
        }
        if self.tick < prior.tick {
            return Err(GamePersistenceError::CheckpointRegression { field: "tick" });
        }
        if self.saved_at_mono_ms < prior.saved_at_mono_ms {
            return Err(GamePersistenceError::CheckpointRegression {
                field: "saved_at_mono_ms",
            });
        }
        Ok(())
    }
}

/// Immutable header binding a deterministic replay tape for one instance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHeader {
    /// Instance identifier.
    pub instance_id: String,
    /// Packaged game or utility app identifier.
    pub app_id: String,
    /// Version string of the app/rules that produced this replay.
    pub app_version: String,
    /// World identifier hosting the instance.
    pub world_id: String,
    /// Deterministic PRNG initial seed.
    pub initial_seed: u64,
    /// BLAKE3-256 digest of the initial state at tick 0.
    pub initial_state_blake3: [u8; 32],
    /// Ordered unique participant identifiers (`1..=MAX_REPLAY_PLAYERS`).
    pub players: Vec<String>,
    /// Caller-supplied monotonic start time in milliseconds.
    pub started_at_mono_ms: u64,
    /// Target keyframe cadence in frames (`>= 1`).
    pub keyframe_interval: u32,
}

impl ReplayHeader {
    /// Validate all structural invariants of this replay header.
    pub fn validate(&self) -> Result<(), GamePersistenceError> {
        validate_identifier("instance_id", &self.instance_id)?;
        validate_identifier("app_id", &self.app_id)?;
        validate_identifier("app_version", &self.app_version)?;
        validate_identifier("world_id", &self.world_id)?;
        if self.keyframe_interval == 0 {
            return Err(invalid_field("keyframe_interval", "must be >= 1"));
        }
        if self.players.is_empty() || self.players.len() > MAX_REPLAY_PLAYERS {
            return Err(invalid_field(
                "players",
                format!("must have 1..={MAX_REPLAY_PLAYERS} unique players"),
            ));
        }
        let mut seen = BTreeSet::new();
        for player in &self.players {
            validate_identifier("players[]", player)?;
            if !seen.insert(player.as_str()) {
                return Err(invalid_field(
                    "players",
                    format!("duplicate player `{player}`"),
                ));
            }
        }
        Ok(())
    }

    /// Compute the deterministic domain-separated BLAKE3-256 digest of this header.
    #[must_use]
    pub fn header_digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(REPLAY_HEADER_DIGEST_DOMAIN);
        for s in [
            &self.instance_id,
            &self.app_id,
            &self.app_version,
            &self.world_id,
        ] {
            hash_bytes(&mut h, s.as_bytes());
        }
        h.update(&self.initial_seed.to_le_bytes());
        h.update(&self.initial_state_blake3);
        h.update(&(self.players.len() as u64).to_le_bytes());
        for p in &self.players {
            hash_bytes(&mut h, p.as_bytes());
        }
        h.update(&self.started_at_mono_ms.to_le_bytes());
        h.update(&self.keyframe_interval.to_le_bytes());
        *h.finalize().as_bytes()
    }
}

/// One ordered deterministic input/action frame inside a replay tape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayFrame {
    /// Contiguous 0-based frame sequence number.
    pub seq: u64,
    /// Monotonic simulation tick/turn counter.
    pub tick: u64,
    /// Caller-supplied monotonic timestamp when this frame was recorded.
    pub recorded_at_mono_ms: u64,
    /// Actor or player identifier that issued the action.
    pub actor_id: String,
    /// Canonical JSON action payload.
    pub action_json: String,
    /// BLAKE3-256 digest of the deterministic post-action state.
    pub post_state_blake3: [u8; 32],
    /// Optional content-addressed keyframe blob digest (`Some(post_state_blake3)`).
    pub keyframe_blob_id: Option<[u8; 32]>,
}

impl ReplayFrame {
    /// Compute the deterministic domain-separated BLAKE3-256 digest of this frame.
    #[must_use]
    pub fn frame_digest(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(REPLAY_FRAME_DIGEST_DOMAIN);
        h.update(&self.seq.to_le_bytes());
        h.update(&self.tick.to_le_bytes());
        h.update(&self.recorded_at_mono_ms.to_le_bytes());
        hash_bytes(&mut h, self.actor_id.as_bytes());
        hash_bytes(&mut h, self.action_json.as_bytes());
        h.update(&self.post_state_blake3);
        hash_opt_32(&mut h, self.keyframe_blob_id.as_ref());
        *h.finalize().as_bytes()
    }
}

/// Sealed, hash-chained summary of one contiguous replay segment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplaySegmentSummary {
    /// Contiguous 0-based segment sequence number.
    pub segment_seq: u64,
    /// First frame `seq` included in this segment.
    pub first_frame_seq: u64,
    /// Last frame `seq` (inclusive) included in this segment.
    pub last_frame_seq: u64,
    /// Exact frame count (`last_frame_seq - first_frame_seq + 1`).
    pub frame_count: u64,
    /// Monotonic timestamp of the first frame in this segment.
    pub start_mono_ms: u64,
    /// Monotonic timestamp of the last frame in this segment.
    pub end_mono_ms: u64,
    /// Previous segment's [`Self::segment_root`] (`None` iff `segment_seq == 0`).
    pub prev_segment_root: Option<[u8; 32]>,
    /// Deterministic BLAKE3-256 root computed via [`compute_replay_segment_root`].
    pub segment_root: [u8; 32],
    /// Optional content-addressed audit blob digest associated with this segment.
    pub audit_blob_id: Option<[u8; 32]>,
}

/// Compute the deterministic BLAKE3-256 segment root using [`REPLAY_SEGMENT_ROOT_DOMAIN`].
#[must_use]
pub fn compute_replay_segment_root(
    header: &ReplayHeader,
    segment_seq: u64,
    prev_segment_root: Option<[u8; 32]>,
    frames: &[ReplayFrame],
) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(REPLAY_SEGMENT_ROOT_DOMAIN);
    h.update(&header.header_digest());
    h.update(&segment_seq.to_le_bytes());
    hash_opt_32(&mut h, prev_segment_root.as_ref());
    h.update(&(frames.len() as u64).to_le_bytes());
    for frame in frames {
        h.update(&frame.frame_digest());
    }
    *h.finalize().as_bytes()
}

/// Verified summary returned by [`verify_replay_tape`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayVerificationReport {
    /// Digest of the verified [`ReplayHeader`].
    pub header_digest: [u8; 32],
    /// Total verified contiguous frames (`0..frame_count`).
    pub frame_count: u64,
    /// Total verified contiguous sealed segments (`0..segment_count`).
    pub segment_count: u64,
    /// Count of verified keyframe blobs in the tape.
    pub keyframe_count: u64,
    /// Post-state BLAKE3 digest of the final frame (or `header.initial_state_blake3` if empty).
    pub final_state_blake3: [u8; 32],
    /// Latest sealed segment root, if any segments exist.
    pub head_segment_root: Option<[u8; 32]>,
}

const fn check_contiguous_seq(
    kind: &'static str,
    actual: u64,
    expected: u64,
) -> Result<(), GamePersistenceError> {
    if actual < expected {
        return Err(GamePersistenceError::ReplayDuplicateOrFork { kind, seq: actual });
    }
    if actual > expected {
        return Err(GamePersistenceError::ReplaySequenceGap {
            expected,
            found: actual,
        });
    }
    Ok(())
}

/// Pure, offline verification of an entire deterministic replay tape.
pub fn verify_replay_tape<F>(
    header: &ReplayHeader,
    frames: &[ReplayFrame],
    segments: &[ReplaySegmentSummary],
    resolve_keyframe_bytes: F,
) -> Result<ReplayVerificationReport, GamePersistenceError>
where
    F: Fn([u8; 32]) -> Option<Vec<u8>>,
{
    header.validate()?;
    let (mut keyframe_count, mut prev_tick, mut prev_ts) =
        (0_u64, 0_u64, header.started_at_mono_ms);
    for (idx, frame) in frames.iter().enumerate() {
        check_contiguous_seq("frame", frame.seq, idx as u64)?;
        validate_identifier("actor_id", &frame.actor_id)?;
        if idx > 0 && frame.tick < prev_tick {
            return Err(GamePersistenceError::ReplayNonMonotonic {
                seq: frame.seq,
                field: "tick",
            });
        }
        if frame.recorded_at_mono_ms < prev_ts {
            return Err(GamePersistenceError::ReplayNonMonotonic {
                seq: frame.seq,
                field: "recorded_at_mono_ms",
            });
        }
        if let Some(kf_id) = frame.keyframe_blob_id {
            let valid = kf_id == frame.post_state_blake3
                && resolve_keyframe_bytes(kf_id)
                    .is_some_and(|bytes| *blake3::hash(&bytes).as_bytes() == kf_id);
            if !valid {
                return Err(GamePersistenceError::ReplayKeyframeDigestMismatch { seq: frame.seq });
            }
            keyframe_count = keyframe_count.saturating_add(1);
        }
        prev_tick = frame.tick;
        prev_ts = frame.recorded_at_mono_ms;
    }

    let (mut expected_next_frame, mut prev_root, mut prev_seg_end) =
        (0_u64, None::<[u8; 32]>, header.started_at_mono_ms);
    for (idx, seg) in segments.iter().enumerate() {
        check_contiguous_seq("segment", seg.segment_seq, idx as u64)?;
        if seg.prev_segment_root != prev_root {
            return Err(seg_mismatch(seg.segment_seq, "prev_segment_root mismatch"));
        }
        if seg.frame_count == 0 || seg.first_frame_seq != expected_next_frame {
            return Err(seg_mismatch(
                seg.segment_seq,
                "invalid frame range start or count",
            ));
        }
        let expected_last = seg
            .first_frame_seq
            .checked_add(seg.frame_count - 1)
            .ok_or_else(|| seg_mismatch(seg.segment_seq, "frame range overflow"))?;
        if seg.last_frame_seq != expected_last {
            return Err(seg_mismatch(seg.segment_seq, "last_frame_seq mismatch"));
        }
        let start_idx = usize::try_from(seg.first_frame_seq)
            .map_err(|_err| seg_mismatch(seg.segment_seq, "start index overflow"))?;
        let end_excl = usize::try_from(seg.last_frame_seq.saturating_add(1))
            .map_err(|_err| seg_mismatch(seg.segment_seq, "end index overflow"))?;
        if end_excl > frames.len() {
            return Err(seg_mismatch(
                seg.segment_seq,
                "segment extends past frame count",
            ));
        }
        let slice = &frames[start_idx..end_excl];
        if seg.start_mono_ms < prev_seg_end || seg.end_mono_ms < seg.start_mono_ms {
            return Err(seg_mismatch(
                seg.segment_seq,
                "segment timestamps out of order",
            ));
        }
        if let (Some(first_f), Some(last_f)) = (slice.first(), slice.last())
            && (seg.start_mono_ms != first_f.recorded_at_mono_ms
                || seg.end_mono_ms != last_f.recorded_at_mono_ms)
        {
            return Err(seg_mismatch(
                seg.segment_seq,
                "segment bounds disagree with frames",
            ));
        }
        let expected_root =
            compute_replay_segment_root(header, seg.segment_seq, seg.prev_segment_root, slice);
        if expected_root != seg.segment_root {
            return Err(seg_mismatch(seg.segment_seq, "segment_root mismatch"));
        }
        prev_root = Some(seg.segment_root);
        prev_seg_end = seg.end_mono_ms;
        expected_next_frame = seg.last_frame_seq.saturating_add(1);
    }

    Ok(ReplayVerificationReport {
        header_digest: header.header_digest(),
        frame_count: frames.len() as u64,
        segment_count: segments.len() as u64,
        keyframe_count,
        final_state_blake3: frames
            .last()
            .map_or(header.initial_state_blake3, |f| f.post_state_blake3),
        head_segment_root: prev_root,
    })
}

/// Deterministic seek plan returning the nearest preceding keyframe and tail frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplaySeekPlan {
    /// Target frame sequence number.
    pub target_seq: u64,
    /// Tick counter at `target_seq`.
    pub target_tick: u64,
    /// Nearest preceding keyframe sequence (`<= target_seq`), or `None` from initial state.
    pub base_keyframe_seq: Option<u64>,
    /// BLAKE3 blob digest of the base keyframe, if any.
    pub base_keyframe_blob_id: Option<[u8; 32]>,
    /// Ordered tail frames to apply after loading the base keyframe (or initial state).
    pub tail_frames: Vec<ReplayFrame>,
}

/// Plan a deterministic seek to exact frame sequence `target_seq`.
pub fn plan_replay_seek_by_seq(
    frames: &[ReplayFrame],
    target_seq: u64,
) -> Result<ReplaySeekPlan, GamePersistenceError> {
    if frames.is_empty() {
        return Err(GamePersistenceError::ReplayEmpty);
    }
    let target_idx =
        usize::try_from(target_seq).map_err(|_err| GamePersistenceError::SeekTargetOutOfRange {
            detail: format!("target_seq {target_seq} exceeds addressable range"),
        })?;
    if target_idx >= frames.len() || frames[target_idx].seq != target_seq {
        return Err(GamePersistenceError::SeekTargetOutOfRange {
            detail: format!("target_seq {target_seq} not in {} frames", frames.len()),
        });
    }
    let prefix = &frames[..=target_idx];
    let (base_keyframe_seq, base_keyframe_blob_id, tail_start) = prefix
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, f)| f.keyframe_blob_id.map(|b| (Some(f.seq), Some(b), i + 1)))
        .unwrap_or((None, None, 0));
    Ok(ReplaySeekPlan {
        target_seq,
        target_tick: frames[target_idx].tick,
        base_keyframe_seq,
        base_keyframe_blob_id,
        tail_frames: prefix[tail_start..].to_vec(),
    })
}

/// Plan a deterministic seek to the latest frame whose `tick <= target_tick`.
pub fn plan_replay_seek_by_tick(
    frames: &[ReplayFrame],
    target_tick: u64,
) -> Result<ReplaySeekPlan, GamePersistenceError> {
    if frames.is_empty() {
        return Err(GamePersistenceError::ReplayEmpty);
    }
    let Some(target) = frames.iter().rfind(|f| f.tick <= target_tick) else {
        return Err(GamePersistenceError::SeekTargetOutOfRange {
            detail: format!(
                "no frame <= tick {target_tick} (earliest {})",
                frames[0].tick
            ),
        });
    };
    plan_replay_seek_by_seq(frames, target.seq)
}

fn hash_bytes(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn hash_opt_32(hasher: &mut blake3::Hasher, val: Option<&[u8; 32]>) {
    match val {
        Some(bytes) => {
            hasher.update(&[1]);
            hasher.update(bytes);
        }
        None => {
            hasher.update(&[0]);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn sample_header() -> ReplayHeader {
        ReplayHeader {
            instance_id: "chess-match-1".into(),
            app_id: "chess".into(),
            app_version: "1.0.0".into(),
            world_id: "world-chess-1".into(),
            initial_seed: 42,
            initial_state_blake3: *blake3::hash(b"initial-board").as_bytes(),
            players: vec!["alice".into(), "bob".into()],
            started_at_mono_ms: 1_000,
            keyframe_interval: 3,
        }
    }

    #[test]
    fn policy_durability_separates_local_ownership_from_expiring_leases() {
        let eph = InstancePersistencePolicy::default_ephemeral();
        assert_eq!(
            eph.require_durability_lease_domain(),
            Ok(LeaseDomain::WorldSession)
        );
        assert_eq!(
            eph.writer_liveness_lease_domain(),
            LeaseDomain::WorldSession
        );
        assert!(!eph.is_local_non_expiring());

        let auto = InstancePersistencePolicy::default_autosaved();
        assert_eq!(
            auto.require_durability_lease_domain(),
            Err(GamePersistenceError::LocalOwnershipCannotExpire {
                policy: "auto_saved"
            })
        );
        assert_eq!(auto.writer_liveness_lease_domain(), LeaseDomain::WriteEpoch);
        assert!(auto.is_local_non_expiring());

        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "championship-final".into(),
            pinned_by: [7_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };
        assert_eq!(
            perm.require_durability_lease_domain(),
            Err(GamePersistenceError::LocalOwnershipCannotExpire {
                policy: "pinned_permanent"
            })
        );
        assert_eq!(perm.writer_liveness_lease_domain(), LeaseDomain::WriteEpoch);
        assert!(perm.is_pinned_permanent());
    }

    #[test]
    fn monotonic_promotion_and_audited_demotion_rules() {
        let eph = InstancePersistencePolicy::default_ephemeral();
        let auto = InstancePersistencePolicy::default_autosaved();
        let perm = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: "trophy-run".into(),
            pinned_by: [1_u8; 32],
            preserve_full_replay: true,
            preserve_all_checkpoints: true,
            replicate_to_hosted: true,
        };

        let p1 = PolicyTransitionRecord::new(
            "inst-1",
            1,
            eph.clone(),
            auto.clone(),
            "enable autosave",
            [1_u8; 32],
            false,
            100,
        )
        .unwrap();
        assert_eq!(p1.kind, PolicyTransitionKind::Promote);

        let p2 = PolicyTransitionRecord::new(
            "inst-1",
            2,
            auto.clone(),
            perm.clone(),
            "pin championship game",
            [1_u8; 32],
            false,
            200,
        )
        .unwrap();
        assert_eq!(p2.kind, PolicyTransitionKind::Promote);

        let direct = PolicyTransitionRecord::new(
            "inst-2",
            1,
            eph,
            perm.clone(),
            "direct pin",
            [2_u8; 32],
            false,
            300,
        )
        .unwrap();
        assert_eq!(direct.kind, PolicyTransitionKind::Promote);

        // Silent demotion MUST fail closed.
        let silent_demote = PolicyTransitionRecord::new(
            "inst-1",
            3,
            perm.clone(),
            auto.clone(),
            "cleanup",
            [1_u8; 32],
            false,
            400,
        );
        assert!(matches!(
            silent_demote,
            Err(GamePersistenceError::DemotionNotAuthorized { .. })
        ));

        // Demotion with empty reason fails closed even with allow_demotion = true.
        let empty_reason = PolicyTransitionRecord::new(
            "inst-1",
            3,
            perm.clone(),
            auto.clone(),
            "   ",
            [1_u8; 32],
            true,
            400,
        );
        assert!(matches!(
            empty_reason,
            Err(GamePersistenceError::InvalidField {
                field: "reason",
                ..
            })
        ));

        // Explicit audited demotion succeeds with non-empty reason and actor.
        let audited = PolicyTransitionRecord::new(
            "inst-1",
            3,
            perm,
            auto,
            "operator unpin after archive",
            [9_u8; 32],
            true,
            500,
        )
        .unwrap();
        assert_eq!(audited.kind, PolicyTransitionKind::AuditedDemote);
    }

    #[test]
    fn autosave_checkpoint_enforces_write_epoch_seq_and_chain_linkage() {
        let state1 = *blake3::hash(b"state-1").as_bytes();
        let cp1 = AutoSaveCheckpoint {
            instance_id: "inst-1".into(),
            app_id: "chess".into(),
            seq: 1,
            tick: 10,
            schema_version: 1,
            state_blake3: state1,
            prev_checkpoint_blake3: None,
            write_lease_epoch: 2,
            saved_at_mono_ms: 1_000,
            payload_blob_id: state1,
            milestone: false,
        };
        cp1.validate_next(None).unwrap();

        let state2 = *blake3::hash(b"state-2").as_bytes();
        let cp2 = AutoSaveCheckpoint {
            instance_id: "inst-1".into(),
            app_id: "chess".into(),
            seq: 2,
            tick: 20,
            schema_version: 1,
            state_blake3: state2,
            prev_checkpoint_blake3: Some(cp1.checkpoint_digest()),
            write_lease_epoch: 2,
            saved_at_mono_ms: 2_000,
            payload_blob_id: state2,
            milestone: false,
        };
        cp2.validate_next(Some(&cp1)).unwrap();

        // Stale epoch rejected fail-closed.
        let mut stale_epoch = cp2.clone();
        stale_epoch.write_lease_epoch = 1;
        assert_eq!(
            stale_epoch.validate_next(Some(&cp1)),
            Err(GamePersistenceError::StaleWriteEpoch {
                presented: 1,
                active: 2
            })
        );

        // Stale seq rejected fail-closed.
        let mut stale_seq = cp2.clone();
        stale_seq.seq = 1;
        assert_eq!(
            stale_seq.validate_next(Some(&cp1)),
            Err(GamePersistenceError::StaleCheckpointSeq {
                presented: 1,
                latest: 1
            })
        );

        // Broken chain link rejected fail-closed.
        let mut bad_link = cp2;
        bad_link.prev_checkpoint_blake3 = Some([0xaa_u8; 32]);
        assert_eq!(
            bad_link.validate_next(Some(&cp1)),
            Err(GamePersistenceError::CheckpointChainBroken)
        );
    }

    #[test]
    fn replay_verify_and_seek_cover_keyframes_segments_and_tamper_refusal() {
        let header = sample_header();
        let mut blobs: BTreeMap<[u8; 32], Vec<u8>> = BTreeMap::new();
        let mut frames = Vec::new();
        for seq in 0..7_u64 {
            let state = format!("board-state-after-{seq}").into_bytes();
            let digest = *blake3::hash(&state).as_bytes();
            let kf = (seq % 3 == 0).then(|| {
                blobs.insert(digest, state);
                digest
            });
            frames.push(ReplayFrame {
                seq,
                tick: (seq + 1) * 10,
                recorded_at_mono_ms: 1_000 + seq * 500,
                actor_id: if seq % 2 == 0 {
                    "alice".into()
                } else {
                    "bob".into()
                },
                action_json: format!(r#"{{"move":{seq}}}"#),
                post_state_blake3: digest,
                keyframe_blob_id: kf,
            });
        }

        let seg0_root = compute_replay_segment_root(&header, 0, None, &frames[0..4]);
        let seg0 = ReplaySegmentSummary {
            segment_seq: 0,
            first_frame_seq: 0,
            last_frame_seq: 3,
            frame_count: 4,
            start_mono_ms: frames[0].recorded_at_mono_ms,
            end_mono_ms: frames[3].recorded_at_mono_ms,
            prev_segment_root: None,
            segment_root: seg0_root,
            audit_blob_id: None,
        };
        let seg1_root = compute_replay_segment_root(&header, 1, Some(seg0_root), &frames[4..7]);
        let seg1 = ReplaySegmentSummary {
            segment_seq: 1,
            first_frame_seq: 4,
            last_frame_seq: 6,
            frame_count: 3,
            start_mono_ms: frames[4].recorded_at_mono_ms,
            end_mono_ms: frames[6].recorded_at_mono_ms,
            prev_segment_root: Some(seg0_root),
            segment_root: seg1_root,
            audit_blob_id: None,
        };
        let segments = vec![seg0, seg1];

        let report =
            verify_replay_tape(&header, &frames, &segments, |id| blobs.get(&id).cloned()).unwrap();
        assert_eq!(report.frame_count, 7);
        assert_eq!(report.segment_count, 2);
        assert_eq!(report.keyframe_count, 3);
        assert_eq!(report.head_segment_root, Some(seg1_root));

        // Off-boundary seek to seq 5 -> nearest preceding keyframe is seq 3 + tail [4, 5].
        let seek = plan_replay_seek_by_seq(&frames, 5).unwrap();
        assert_eq!(seek.base_keyframe_seq, Some(3));
        assert_eq!(seek.base_keyframe_blob_id, frames[3].keyframe_blob_id);
        assert_eq!(seek.tail_frames.len(), 2);
        assert_eq!(seek.tail_frames[0].seq, 4);
        assert_eq!(seek.tail_frames[1].seq, 5);

        // Seek by tick 55 -> resolves to frame 4 (tick 50).
        let seek_tick = plan_replay_seek_by_tick(&frames, 55).unwrap();
        assert_eq!(seek_tick.target_seq, 4);
        assert_eq!(seek_tick.base_keyframe_seq, Some(3));
        assert_eq!(seek_tick.tail_frames.len(), 1);

        // Tampered action breaks segment root verification!
        let mut tampered_frames = frames.clone();
        tampered_frames[2].action_json = r#"{"move":999}"#.into();
        let err = verify_replay_tape(&header, &tampered_frames, &segments, |id| {
            blobs.get(&id).cloned()
        })
        .unwrap_err();
        assert!(matches!(
            err,
            GamePersistenceError::ReplaySegmentMismatch { segment_seq: 0, .. }
        ));

        // Tampered keyframe bytes rejected fail-closed!
        let kf3 = frames[3].keyframe_blob_id.unwrap();
        let mut bad_blobs = blobs;
        bad_blobs.insert(kf3, b"corrupted-keyframe".to_vec());
        let kf_err = verify_replay_tape(&header, &frames, &segments, |id| {
            bad_blobs.get(&id).cloned()
        })
        .unwrap_err();
        assert_eq!(
            kf_err,
            GamePersistenceError::ReplayKeyframeDigestMismatch { seq: 3 }
        );
    }

    #[test]
    fn replay_verify_rejects_gaps_forks_and_tampered_headers_and_handles_boundary_seeks() {
        let header = sample_header();
        let mut blobs: BTreeMap<[u8; 32], Vec<u8>> = BTreeMap::new();
        let mut frames = Vec::new();
        // Frame 0 and 1 have NO keyframe; keyframe placed only at frame 2.
        for seq in 0..5_u64 {
            let state = format!("s-{seq}").into_bytes();
            let digest = *blake3::hash(&state).as_bytes();
            let kf = (seq == 2).then(|| {
                blobs.insert(digest, state);
                digest
            });
            frames.push(ReplayFrame {
                seq,
                tick: (seq + 1) * 10,
                recorded_at_mono_ms: 1_000 + seq * 100,
                actor_id: "alice".into(),
                action_json: format!(r#"{{"step":{seq}}}"#),
                post_state_blake3: digest,
                keyframe_blob_id: kf,
            });
        }

        // Gap in frame sequence (skip seq 1 -> [0, 2]) MUST return ReplaySequenceGap (kills M5!).
        let gapped = vec![frames[0].clone(), frames[2].clone()];
        assert_eq!(
            verify_replay_tape(&header, &gapped, &[], |id| blobs.get(&id).cloned()),
            Err(GamePersistenceError::ReplaySequenceGap {
                expected: 1,
                found: 2
            })
        );

        // Duplicate / forked frame sequence ([0, 0]) MUST return ReplayDuplicateOrFork.
        let forked = vec![frames[0].clone(), frames[0].clone()];
        assert_eq!(
            verify_replay_tape(&header, &forked, &[], |id| blobs.get(&id).cloned()),
            Err(GamePersistenceError::ReplayDuplicateOrFork {
                kind: "frame",
                seq: 0
            })
        );

        // Tampered ReplayHeader invalidates sealed segment root.
        let seg_root = compute_replay_segment_root(&header, 0, None, &frames);
        let seg = ReplaySegmentSummary {
            segment_seq: 0,
            first_frame_seq: 0,
            last_frame_seq: 4,
            frame_count: 5,
            start_mono_ms: frames[0].recorded_at_mono_ms,
            end_mono_ms: frames[4].recorded_at_mono_ms,
            prev_segment_root: None,
            segment_root: seg_root,
            audit_blob_id: None,
        };
        let mut tampered_hdr = header;
        tampered_hdr.initial_seed = 9999;
        assert!(matches!(
            verify_replay_tape(&tampered_hdr, &frames, &[seg], |id| blobs.get(&id).cloned()),
            Err(GamePersistenceError::ReplaySegmentMismatch { segment_seq: 0, .. })
        ));

        // Boundary seeks: empty tape, before first keyframe, exact keyframe, mid-segment, beyond last.
        assert_eq!(
            plan_replay_seek_by_seq(&[], 0),
            Err(GamePersistenceError::ReplayEmpty)
        );
        let before_kf = plan_replay_seek_by_seq(&frames, 1).unwrap();
        assert_eq!(before_kf.base_keyframe_seq, None);
        assert_eq!(before_kf.tail_frames.len(), 2);
        let exact_kf = plan_replay_seek_by_seq(&frames, 2).unwrap();
        assert_eq!(exact_kf.base_keyframe_seq, Some(2));
        assert_eq!(exact_kf.tail_frames, []);
        let mid_seg = plan_replay_seek_by_seq(&frames, 4).unwrap();
        assert_eq!(mid_seg.base_keyframe_seq, Some(2));
        assert_eq!(mid_seg.tail_frames.len(), 2);
        assert!(matches!(
            plan_replay_seek_by_seq(&frames, 5),
            Err(GamePersistenceError::SeekTargetOutOfRange { .. })
        ));
    }

    #[test]
    fn validate_identifier_and_autosave_payload_reject_unsafe_inputs() {
        for ok in ["chess-match_1:2.0", "world.alpha", "a", "0:1_2-3.4"] {
            assert!(
                validate_identifier("id", ok).is_ok(),
                "should accept {ok:?}"
            );
        }
        let too_long = "a".repeat(MAX_IDENTIFIER_BYTES + 1);
        for bad in [
            "",
            "   ",
            " lead",
            "trail ",
            ".",
            "..",
            "../escape",
            "a..b",
            "a/b",
            r"a\b",
            "a\0b",
            "a\nb",
            too_long.as_str(),
        ] {
            assert!(
                validate_identifier("id", bad).is_err(),
                "should reject {bad:?}"
            );
        }

        assert_eq!(
            validate_autosave_payload(b""),
            Err(GamePersistenceError::EmptyAutosavePayload)
        );
        assert!(validate_autosave_payload(b"ok").is_ok());
        let oversized = vec![0_u8; MAX_AUTOSAVE_PAYLOAD_BYTES + 1];
        assert_eq!(
            validate_autosave_payload(&oversized),
            Err(GamePersistenceError::AutosavePayloadTooLarge {
                actual: MAX_AUTOSAVE_PAYLOAD_BYTES + 1,
                limit: MAX_AUTOSAVE_PAYLOAD_BYTES
            })
        );
    }
}
