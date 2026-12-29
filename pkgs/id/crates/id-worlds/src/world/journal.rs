//! Durable world journal records.
//!
//! [`JournalEntry`] is the commit-ordered fact log a [`WorldJournal`]
//! appends, and the `JOURNAL_VERSION_*` constants with
//! [`journal_version_required_by`] carry the journal-format upgrade and
//! refusal contract (issue #227). The records live here so
//! `world/mod.rs` stays within the production-line limit; they are
//! re-exported from [`crate::world`], so every public path is unchanged.

use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use super::signed;
use super::{
    CheckpointBlobEntry, CheckpointKvEntry, CheckpointSchedule, FileScope, HandoffTransferState,
    Isolation, LeaseRejectionReason, ModuleProvenance, Participant, WorldEvent, WorldEventKind,
    WriteLease, hex_decode, hex_encode, replication,
};

/// One durable fact in the region coordinator's own journal (#3870 phase 1,
/// design #2818 §3). The coordinator records and recovers handoff progress;
/// it never stores entity payloads and never emulates a cross-region
/// transaction. Phase 4 of #3870 builds the coordinator state machine on
/// these records; this packet fixes their format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum CoordinatorJournalEntry {
    /// A handoff was requested. Persisted before any shard side effect.
    HandoffStarted {
        /// Random 128-bit handoff ID, as hex.
        handoff_id: String,
        /// Application-defined stable entity reference.
        entity_ref: String,
        /// Region the entity leaves.
        source_region: String,
        /// Region the entity enters.
        target_region: String,
        /// Explicit catalog-derived destination jurisdiction. Absent in legacy
        /// journals; never inferred from a region name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        destination_jurisdiction: Option<String>,
        /// Owner epoch the coordinator expects at the source.
        expected_owner_epoch: u64,
        /// Region-map epoch observed when the transfer was requested.
        region_map_epoch: u64,
        /// Program module hash both regions must run for v1.
        program_module_hash: String,
        /// Versioned payload schema name.
        payload_schema: String,
        /// Unix milliseconds the handoff was requested (operator
        /// visibility only; ordering comes from journal order).
        requested_at: u64,
    },
    /// The coordinator serialized the beginning of source export dispatch.
    /// Once this is journaled, cancellation refuses even before the source
    /// receipt arrives, closing the in-flight request race.
    HandoffExportDispatched {
        /// Handoff ID.
        handoff_id: String,
    },
    /// The coordinator verified the source's durable, applied export
    /// receipt for this handoff.
    HandoffExportObserved {
        /// Handoff ID.
        handoff_id: String,
        /// Digest of the exported payload.
        payload_digest: String,
        /// Unix milliseconds the receipt was observed.
        observed_at: u64,
    },
    /// The coordinator verified the destination's durable, applied import
    /// receipt for this handoff.
    HandoffImportObserved {
        /// Handoff ID.
        handoff_id: String,
        /// Digest of the imported payload.
        payload_digest: String,
        /// Unix milliseconds the receipt was observed.
        observed_at: u64,
    },
    /// The handoff completed: the destination's matching import is durable
    /// and applied. Persisted before the coordinator changes its in-memory
    /// owner map or exposes the destination.
    HandoffCompleted {
        /// Handoff ID.
        handoff_id: String,
        /// Application-defined stable entity reference.
        entity_ref: String,
        /// Region the entity left.
        source_region: String,
        /// Region the entity entered.
        target_region: String,
        /// Digest of the transferred payload.
        payload_digest: String,
        /// Owner epoch at the destination (`prior + 1`).
        new_owner_epoch: u64,
        /// Region-map epoch after this completion.
        new_region_map_epoch: u64,
        /// Program module hash the transfer ran under.
        program_module_hash: String,
        /// Versioned payload schema name.
        payload_schema: String,
    },
    /// A handoff was cancelled. Legal only before the source export
    /// committed; the coordinator must first prove no export exists.
    HandoffCancelled {
        /// Handoff ID.
        handoff_id: String,
        /// Application-defined stable entity reference.
        entity_ref: String,
        /// Why the handoff was cancelled.
        reason: String,
    },
}

/// The basis on which the module trust gate admitted a module (#1069).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustBasis {
    /// A publisher signature verified against the configured trust list.
    SignatureVerified,
    /// No trust list is configured, so the gate admits any module.
    NoTrustList,
    /// The server compiled the module from source itself, so the upload
    /// trust gate does not apply.
    ServerCompiled,
}

/// A trust gate decision recorded in the journal as part of the
/// install event it admitted (#1069): the basis, and the publisher key
/// when one verified.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustDecision {
    /// The basis on which the module was admitted.
    pub basis: TrustBasis,
    /// Hex public key of the verifying publisher, if any.
    pub publisher: Option<String>,
}

/// One accepted signed move as journaled (#4346): the journal form of
/// [`signed::SignedMoveRecord`], with the key, event id, and signed bytes
/// hex-encoded like the journal's other digests and payloads. Replay
/// converts it back and re-verifies the move against the author's chain
/// (see `WorldCore::restore`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalSignedMove {
    /// Host world sequence of the committed input event.
    pub world_sequence: u64,
    /// Server-assigned participant that submitted the move.
    pub participant_id: u64,
    /// The author's verifying key bytes (hex), as bound to the participant.
    pub author: String,
    /// The move's sequence in the author's own chain.
    pub author_seq: u32,
    /// The signed event's id (hex).
    pub event_id: String,
    /// The signed event's encoded header bytes (hex).
    pub bytes: String,
}

impl JournalSignedMove {
    /// The journal form of an accepted signed-move record.
    #[must_use]
    pub fn from_record(record: &signed::SignedMoveRecord) -> Self {
        Self {
            world_sequence: record.world_sequence,
            participant_id: record.participant_id,
            author: hex_encode(&record.author),
            author_seq: record.author_seq,
            event_id: record.event_id.to_string(),
            bytes: hex_encode(&record.bytes),
        }
    }

    /// Back to the runtime record, refusing malformed encodings.
    ///
    /// # Errors
    ///
    /// Returns an error when a hex field does not decode, the author key
    /// is not 32 bytes, or the event id does not parse.
    pub fn to_record(&self) -> Result<signed::SignedMoveRecord> {
        let author: [u8; 32] = hex_decode(&self.author)
            .and_then(|bytes| bytes.try_into().ok())
            .context("malformed author key in journaled signed move")?;
        let event_id: p2panda_core::Hash = self
            .event_id
            .parse()
            .map_err(|_| anyhow::anyhow!("malformed event id in journaled signed move"))?;
        let bytes = hex_decode(&self.bytes).context("malformed signed move bytes in journal")?;
        Ok(signed::SignedMoveRecord {
            world_sequence: self.world_sequence,
            participant_id: self.participant_id,
            author,
            author_seq: self.author_seq,
            event_id,
            bytes,
        })
    }
}

/// One durable fact about a world, in commit order.
///
/// Capability secrets are never journaled, only their SHA-256 digests, so a
/// leaked journal cannot be used to join. Replaying a journal rebuilds the
/// participants, the event sequence, and (with the module bytes) the program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case")]
pub enum JournalEntry {
    /// First entry of every journal.
    Created {
        /// World this journal belongs to.
        world_id: String,
        /// Journal format version.
        version: u32,
    },
    /// A capability was issued.
    Issued {
        /// The new participant.
        participant: Participant,
        /// Hex SHA-256 of the bearer capability.
        digest: String,
        /// Granted scopes (bit set).
        scopes: u8,
        /// The capability this one was delegated from, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<u64>,
        /// Unix milliseconds at which the capability stops working.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at: Option<u64>,
        /// Committed chat and input actions the capability may take. Host-local:
        /// only a capability the host issued has one, never a delegation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uses: Option<u32>,
        /// Actions already taken, written at checkpoint so counts survive compaction.
        /// Host-local, like `uses`.
        #[serde(default)]
        used: u32,
        /// Account the capability acts for; its ceiling and friendships bound it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subject: Option<String>,
        /// Unix milliseconds at which the world issued the capability, from
        /// the world clock (#11960). `None` for capabilities issued before
        /// times were recorded; never inferred. Requires
        /// [`JOURNAL_VERSION_JOIN_TIMES`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issued_at: Option<u64>,
    },
    /// A capability was revoked, with every capability delegated from it.
    /// Replay revokes the same tree.
    Revoked {
        /// Participant whose capability was revoked.
        participant_id: u64,
        /// The moderator participant who revoked it, when the revoke came
        /// from a moderator scope rather than the admin. `None` means admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<u64>,
        /// Unix milliseconds at which the revoke took effect, from the world
        /// clock (#11960). `None` for revokes recorded before times were.
        /// Requires [`JOURNAL_VERSION_JOIN_TIMES`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revoked_at: Option<u64>,
    },
    /// An account was expelled from the world (#18842, the governance
    /// action **expel**). The `Revoked` entries for its live capabilities
    /// come first; this entry records that the world mints no capability
    /// acting for the account until an `Admitted` entry lifts it. Requires
    /// [`JOURNAL_VERSION_MEMBERSHIP`].
    Expelled {
        /// The expelled account (a capability `subject`).
        subject: String,
        /// The signing key that expelled it, as lower-case hex. `None`
        /// means the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the expulsion, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// An expelled account was admitted again (#18842, the governance
    /// action **admit**): the world may mint capabilities for it once
    /// more. Requires [`JOURNAL_VERSION_MEMBERSHIP`].
    Admitted {
        /// The admitted account.
        subject: String,
        /// The signing key that admitted it, as lower-case hex. `None`
        /// means the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the admission, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// A domain's admission lock for one verb was set (#21488, design
    /// §4.3). The lock is stored canonical and already validated; the
    /// version is 1 when the verb had no lock and one more than the
    /// replaced lock's otherwise. Requires
    /// [`JOURNAL_VERSION_ADMISSION_LOCKS`].
    LockSet {
        /// The domain the lock guards. Only `world` today.
        domain: String,
        /// The verb the lock narrows.
        verb: id_caps::admission_lock::Verb,
        /// The lock expression.
        lock: id_caps::admission_lock::LockExpr,
        /// The lock's version.
        version: u64,
        /// The signing key that set it, as lower-case hex. `None` means
        /// the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the change, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// A domain's admission lock for one verb was cleared, so the verb
    /// admits whoever the scope check admits again (#21488). Requires
    /// [`JOURNAL_VERSION_ADMISSION_LOCKS`].
    LockCleared {
        /// The domain the lock guarded.
        domain: String,
        /// The verb whose lock was cleared.
        verb: id_caps::admission_lock::Verb,
        /// The signing key that cleared it; `None` for the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the change, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// The world put a tag on an account (#21488). Tags carry no authority
    /// of their own; they matter only through locks. Requires
    /// [`JOURNAL_VERSION_ADMISSION_LOCKS`].
    TagAdded {
        /// The tagged account (a capability `subject`).
        subject: String,
        /// The tag.
        tag: String,
        /// The signing key that tagged it; `None` for the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the change, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// The world took a tag off an account (#21488). Requires
    /// [`JOURNAL_VERSION_ADMISSION_LOCKS`].
    TagRemoved {
        /// The account.
        subject: String,
        /// The tag.
        tag: String,
        /// The signing key that removed it; `None` for the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the change, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// Explicit governance assignment, immutable for this participant. `None`
    /// is trusted root bootstrap; `Some` names a prior attenuating grant.
    /// Requires [`JOURNAL_VERSION_GOVERNANCE_GRANTS`].
    GovernanceGranted {
        participant_id: u64,
        scopes: id_caps::governance::GovernanceScopes,
        delegated_by: Option<u64>,
    },
    /// The world adopted a charter (#21495, the design's #6004 checklist):
    /// the world admin's first charter, or a community amendment that
    /// passed under the charter then in force. The charter is valid, the
    /// version is newer than the last adoption's, and it takes effect at
    /// `effective_at_ms`, replacing every earlier adoption that would only
    /// take effect at or after it. Requires
    /// [`JOURNAL_VERSION_CONSTITUTION`].
    CharterAdopted {
        /// The adopted charter.
        charter: id_caps::constitution::Charter,
        /// The adoption's version: 1 for the first, one more each time.
        version: u64,
        /// Unix milliseconds from which the charter is in force.
        effective_at_ms: u64,
        /// The signing key that recorded it, as lower-case hex. `None`
        /// means the process admin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        /// Unix milliseconds of the adoption, from the world clock.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    /// A builder-scoped participant installed a program. Journal-only: it is
    /// the audit record for the builder authority, written alongside the
    /// `ProgramInstalled` event that carries the install itself.
    BuilderInstalled {
        /// The builder participant who installed the program.
        by: u64,
        /// The hash of the installed module.
        module_hash: String,
        /// The seed the program was installed with.
        seed: u64,
    },
    /// The state an upgraded program starts from (#8546). Written in the
    /// same transaction as, and immediately after, the `Committed`
    /// `ProgramInstalled` event at `sequence`. The install event stays the
    /// ordinary one, so every reader that finds installs by it is
    /// unchanged; this entry only tells restore to start that replacement
    /// from `snapshot` instead of from `init(seed)`, because the upgrade
    /// carried the running program's state across. The snapshot already
    /// reflects every input and transfer the previous program applied, so
    /// restore replays nothing from before it. Requires
    /// [`JOURNAL_VERSION_PROGRAM_UPGRADE`].
    ProgramStateCarried {
        /// Sequence of the `ProgramInstalled` event this state belongs to.
        sequence: u64,
        /// Module hash of the program the state was carried from.
        from_module_hash: String,
        /// The replacement's starting state, as program snapshot text.
        snapshot: String,
    },
    /// The owner changed how the active bundle install follows later
    /// versions (#8546). Restore sets the policy on the install record of
    /// the install named by `module_hash`, and refuses an entry that names
    /// another module or follows an install with no bundle record. A
    /// checkpoint carries the record whole, so compaction keeps the policy
    /// without re-emitting this entry. Requires
    /// [`JOURNAL_VERSION_INSTALL_POLICY`].
    InstallPolicySet {
        /// Module hash of the active install the policy applies to.
        module_hash: String,
        /// The install's new policy.
        policy: super::InstallPolicy,
    },
    /// The world was forked from another world (F12.2). Journal-only: the
    /// copied entries already reproduce the parent's state, and this entry
    /// records the origin so a fork can trace its provenance.
    Forked {
        /// The world this one was forked from.
        from_world_id: String,
        /// The content hash of the module at the fork point.
        from_module_hash: String,
        /// Whether the fork was marked reusable as a template.
        template: bool,
        /// The sequence the parent had reached when the fork was taken.
        at_sequence: u64,
    },
    /// A sequenced event was committed.
    Committed {
        /// The event.
        event: WorldEvent,
    },
    /// A host event delivered to the program (capability result, tick,
    /// presence). Delivered with sequence 0; the program saw it, so replay
    /// must too.
    System {
        /// The event as it was delivered.
        event: WorldEvent,
    },
    /// The world's granted capability set, written whole on every change.
    CapsGranted {
        /// Capability names.
        granted: Vec<String>,
    },
    /// The world's capability ceiling, written whole on every change. Absent
    /// means the whole catalog. Checkpoints carry it in `caps_ceiling`.
    CapsCeiling {
        /// Capability names the world allows.
        ceiling: Vec<String>,
    },
    /// The world's requested execution profile. Limits are resolved against
    /// the current server hard ceilings when a program instance is created.
    ExecutionProfile {
        /// Per-world resource requests; omitted fields inherit server limits.
        profile: crate::world_limits::WorldExecutionProfile,
    },
    /// The world's isolation, written whole on every change. Absent means
    /// [`Isolation::Isolated`].
    Isolation {
        /// The new isolation.
        isolation: Isolation,
    },
    /// The world's presentation policy (#14731 slice 2b, design #5970 §5),
    /// written whole on every change. Absent means the default policy:
    /// user shaders and disguise-class filters denied, uploads allowed up
    /// to the rich rung. Compaction re-emits it when it is not the default.
    PresentationPolicy {
        /// The new policy.
        policy: id_core::presentation_policy::PresentationPolicy,
    },
    /// The active program's declared `http.fetch` source set (#18746,
    /// #18887), written whole whenever it changes, like the capability
    /// ceiling. `sources: None` clears the declaration (the operator
    /// allowlist alone decides); `Some` binds the intersection rule,
    /// and `Some(empty)` declares that the program fetches nothing. A
    /// world with no entry has no declaration. Compaction re-emits the
    /// entry before the checkpoint while a declaration is in force, so
    /// a compacted journal carries the set the same way.
    HttpFetchSources {
        /// The declared set, each entry in the allowlist's exact-match
        /// form; `None` when no declaration is in force.
        sources: Option<Vec<crate::world_caps::HttpFetchSource>>,
    },
    /// A chat message was refused by the shared abuse evaluator
    /// (#18853, IDEA-0510): the journaled-refusal leg of the abuse
    /// controls. Journal-only, like [`JournalEntry::BuilderInstalled`]:
    /// replay reads it and changes no restored state — the evaluator's
    /// buckets are runtime state, never journal-replayed. Written at
    /// most once per participant per refill window by the producing
    /// core (see `WorldCore::prepare_chat`), so a flooding sender
    /// cannot bloat the journal with the traffic being refused.
    ChatRefused {
        /// Participant whose chat was refused.
        participant_id: u64,
        /// The evaluator's refusal reason, as its stable debug name
        /// (for example `RateLimited`). A string, not the evaluator's
        /// enum, so the journal format does not version-lock to
        /// `id_core::abuse` internals.
        reason: String,
        /// Bounded retry delay the refusal carried, in milliseconds;
        /// `None` when no retry was offered.
        retry_after_ms: Option<u64>,
        /// World-clock time of the refusal, unix milliseconds.
        at_ms: u64,
    },
    /// One captured `http.fetch` response (#18993, the capture record
    /// #18888's lifetime enforcement attaches to). Written on every
    /// successful fetch, before the result is delivered. Metadata only:
    /// the response body itself reaches the journal once, through the
    /// request's `System` delivery event; this entry records that a
    /// capture exists, when the world clock said it was taken, and the
    /// declared lifetime in force for its source (`None` when the
    /// matched source — or the whole declaration — states none).
    /// Compaction re-emits every live capture before the checkpoint.
    HttpFetchCapture {
        /// The fetched URL, exactly as requested.
        url: String,
        /// World-clock milliseconds at capture.
        captured_at_ms: u64,
        /// The declared capture lifetime in force for the fetched
        /// source, in world-clock milliseconds, when one was stated.
        capture_lifetime_ms: Option<u64>,
    },
    /// A safety report was filed against this world (#18853, the
    /// report/block journal leg): the journaled form of one accepted
    /// report in the operator's `ReportLog` (`crate::safety_report`).
    /// Journal-only, like [`JournalEntry::BuilderInstalled`]: replay
    /// reads it and changes no restored state — the report itself, its
    /// content included, stays in the operator's log; this entry
    /// journals only the report's signed identity (its content-address
    /// id, the reporter key it names, and the subject as the target's
    /// display form) plus a digest of the signed document, never the
    /// report's detail text. Written once per accepted report by the
    /// filing path (see [`JournalEntry::safety_report_filed`]); a
    /// duplicate filing appends nothing, exactly as the log appends
    /// nothing. Requires [`JOURNAL_VERSION_SAFETY_RECORDS`].
    SafetyReportFiled {
        /// The report's content-address id (BLAKE3 of the signed
        /// document, lower-case hex), as `SignedReport::id` computes.
        report_id: String,
        /// The reporter Ed25519 public key the report names,
        /// lower-case hex.
        reporter: String,
        /// What the report is about, in the target's display form.
        subject: String,
        /// BLAKE3 digest of the signed report document, lower-case
        /// hex: the journal records the digest, never the content.
        report_digest: String,
        /// When the reporter filed it, unix milliseconds, as signed.
        filed_at_ms: u64,
    },
    /// An operator block (or unblock) naming this world's traffic was
    /// recorded (#18853, the report/block journal leg): the journaled
    /// form of one action taken through the `BlockList` holder (the
    /// event store's `add_block` and its removal path). Journal-only:
    /// replay reads it and changes no restored state — the block list
    /// itself stays behind the `BlockList` seam, consulted live at the
    /// serving edge; this entry makes the action auditable from the
    /// chain (which kind was named, by digest of the named value, and
    /// when), the way `CapsGranted`/`Revoked` make grants auditable.
    /// The named value itself is never journaled, only its BLAKE3
    /// digest, so a leaked journal cannot enumerate the operator's
    /// block list. Written by the recording path (see
    /// [`JournalEntry::block_recorded`]). Requires
    /// [`JOURNAL_VERSION_SAFETY_RECORDS`].
    BlockRecorded {
        /// The block kind's stable name (for example `peer_key`,
        /// `topic_tag`, `ip`): a string, not the event store's enum,
        /// so the journal format does not version-lock to id-events
        /// internals.
        kind: String,
        /// BLAKE3 digest of the named value's bytes, lower-case hex.
        value_digest: String,
        /// Whether the value is blocked after this entry (`false`
        /// records an unblock).
        blocked: bool,
        /// When the action was taken, unix milliseconds.
        at_ms: u64,
    },
    /// Template role definitions attached to a world created from a template
    /// (#8282 D5). Definitions are export metadata (name and purpose), not the
    /// access-control role configuration or membership; both are stored elsewhere.
    /// Written whole so the latest set can be projected and checkpointed.
    TemplateRolesSet {
        /// Role definitions; membership is deliberately not represented.
        roles: Vec<crate::world_template::RoleDefinition>,
    },
    /// Whether other unisolated worlds may write here, set by a moderator or
    /// the admin. `enabled: false` also clears a force. Absent means off.
    CrossWorldWrite {
        /// The new setting.
        enabled: bool,
    },
    /// The admin forced cross-world writes on. Absent means not forced.
    CrossWorldWriteForced,
    /// The world's file scope, written whole on every change. Absent means confined.
    FileScope {
        /// The new scope.
        scope: FileScope,
    },
    /// Whether the admin let an isolated world write files. Absent means off.
    FileWriteOverride {
        /// The new setting.
        enabled: bool,
    },
    /// A `schedule.at` request was accepted: `id` fires at `at_ms` (unix
    /// milliseconds). Written before the request's result is delivered.
    /// A recurring schedule (#1355) also carries `interval_ms` and
    /// `remaining` (total fires still to come, the pending one included);
    /// both are absent for a one-shot schedule, and in entries written
    /// before journal version 8.
    ScheduleSet {
        /// The schedule's id, unique among pending schedules.
        id: String,
        /// When it fires, in unix milliseconds.
        at_ms: u64,
        /// Fixed interval between fires, for a recurring schedule.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interval_ms: Option<u64>,
        /// Fires remaining including the pending one, for a recurring
        /// schedule. Absent means one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining: Option<u32>,
        /// The world the fire is delivered to, for a cross-world schedule
        /// (#1355 part 2). Absent means this world.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    /// The admin set this world's schedule-delivery consent for one peer
    /// world (#1355 part 2, the F12.14 reciprocal-grant shape): `send`
    /// lets this world's schedules target `peer`, `receive` lets `peer`'s
    /// schedules be delivered here. Written whole on every change; both
    /// false is a revocation. A cross-world fire needs the source's send
    /// consent and the target's receive consent for the same pair.
    ScheduleGrantSet {
        /// The peer world's name.
        peer: String,
        /// This world may pend schedule fires for `peer`.
        send: bool,
        /// `peer` may deliver schedule fires to this world.
        receive: bool,
    },
    /// The admin set this world's F12.14 portal grant for one peer
    /// world (code#1068 wiring slice): `granted: true` records the
    /// grant, `granted: false` records its revocation. Written only
    /// when the recorded state actually changes (a grant, or the
    /// revocation of a live grant), so replaying it restores the
    /// peer's exact `PortalGrantState` — a revoked peer replays as
    /// revoked, never as never-granted, keeping the two refusal
    /// codes distinct across restarts.
    PortalGrantSet {
        /// The peer world's name.
        peer: String,
        /// Whether the portal to `peer` is granted after this entry.
        granted: bool,
    },
    /// This world durably accepted a cross-world schedule fire from
    /// `source` (#1355 part 2): the receipt, keyed by source world,
    /// schedule id, and the fire's planned time (its occurrence). Written
    /// after the fire's `System` entry, so a source retry after a restart
    /// is answered from the receipt instead of delivering twice.
    ScheduleReceived {
        /// The world the schedule belongs to.
        source: String,
        /// The schedule's id in the source world.
        id: String,
        /// The fire's planned due time in the source world, in unix
        /// milliseconds: the occurrence key.
        at_ms: u64,
    },
    /// A pending schedule was cancelled before it fired.
    ScheduleCancelled {
        /// The cancelled schedule's id.
        id: String,
    },
    /// A pending schedule fired. It follows the fire's `System` entry, which
    /// the program accepted first, so the schedule is consumed only once its
    /// delivery is durable.
    ScheduleFired {
        /// The fired schedule's id.
        id: String,
    },
    /// A `kv.set` request was accepted (#1062): `key` now holds
    /// `value`, the stored value's JSON encoding. Written before the
    /// request's result is delivered. Setting an existing key replaces
    /// its value; replay applies entries in order, so the last write
    /// to a key is the store's state.
    KvSet {
        /// The key being set.
        key: String,
        /// The value's JSON encoding.
        value: String,
    },
    /// A `kv.delete` request removed a live entry (#1062). Written
    /// only when the key was present, before the request's result is
    /// delivered.
    KvDeleted {
        /// The key that was removed.
        key: String,
    },
    /// A `blob.put` request stored new content (#1062): the blob
    /// addressed by `hash` — the content's iroh-blobs hash, as
    /// lowercase hex — now holds `data`, the content as base64.
    /// Written before the request's result is delivered, and only
    /// when the world did not already hold the blob: putting content
    /// the world already holds is a no-op and journals nothing.
    /// Replay decodes `data` and refuses the entry unless it hashes
    /// back to `hash`, so the journal is self-verifying.
    BlobStored {
        /// The blob's content address: its hash as lowercase hex.
        hash: String,
        /// The content, as base64.
        data: String,
    },
    /// A `blob.delete` request removed a live blob (#1062). Written
    /// only when the blob was present, before the request's result
    /// is delivered.
    BlobRemoved {
        /// The hash of the blob that was removed.
        hash: String,
    },
    /// A participant's author key was bound for signed play (#2814,
    /// #4346). Written when the binding is first made; replaying it
    /// restores the binding and the author's (still empty) chain, so a
    /// bound participant's chain position survives a restart without
    /// re-anchoring. Re-binding the same key replays as a no-op, exactly
    /// as at runtime.
    AuthorKeyBound {
        /// The participant the key is bound to.
        participant_id: u64,
        /// The player's ed25519 verifying key bytes (hex).
        author: String,
    },
    /// A signed move was accepted (#2814, #4346): follows the `Committed`
    /// entry of the input event it cross-references, in the order the
    /// actor persisted them. Replay re-verifies the move against the
    /// author's restored chain before accepting it, so a journal whose
    /// signed history was tampered with is refused, not restored.
    SignedMoveAccepted {
        /// The accepted move, in journal form.
        record: JournalSignedMove,
    },
    /// An application-owned entity was exported to another region shard
    /// (#3870 phase 1, design #2818 §3). Written persist-before-apply: once
    /// this entry is durable the source is fenced for `entity_ref` and this
    /// entry is the durable recovery copy of the payload until the
    /// coordinator journals completion.
    EntityExported {
        /// Coordinator-generated handoff ID (hex); the receipt key.
        handoff_id: String,
        /// Application-defined stable entity reference.
        entity_ref: String,
        /// Region exporting the entity.
        source_region: String,
        /// Region importing the entity.
        target_region: String,
        /// Owner epoch at the source before this handoff.
        prior_owner_epoch: u64,
        /// The host-originated system event removing the entity; replay
        /// applies it from this same durable fact.
        source_event: WorldEvent,
        /// Versioned payload schema name.
        payload_schema: String,
        /// Program module hash the destination must match.
        program_module_hash: String,
        /// The complete entity snapshot (bounded by the transfer payload
        /// cap; the cap itself is enforced from phase 2 of #3870).
        payload: Vec<u8>,
        /// Digest of `payload`.
        payload_digest: String,
    },
    /// An application-owned entity was imported from another region shard
    /// (#3870 phase 1, design #2818 §3). Written persist-before-apply; the
    /// durable receipt for `handoff_id`. An exact retry returns the
    /// existing receipt; the same ID with a different digest is a hard
    /// conflict (phase 3 of #3870).
    EntityImported {
        /// Coordinator-generated handoff ID (hex); the dedupe key.
        handoff_id: String,
        /// Application-defined stable entity reference.
        entity_ref: String,
        /// Region that exported the entity.
        source_region: String,
        /// Region importing the entity.
        target_region: String,
        /// Owner epoch at the source before this handoff.
        prior_owner_epoch: u64,
        /// Owner epoch at this destination (`prior_owner_epoch + 1`).
        new_owner_epoch: u64,
        /// Program module hash, matched against the export before commit.
        program_module_hash: String,
        /// Versioned payload schema name.
        payload_schema: String,
        /// Digest of the imported payload.
        payload_digest: String,
        /// The host-originated system event adding the entity (it carries
        /// the payload, hex-encoded, per design #2818 §3).
        destination_event: WorldEvent,
    },
    /// A write lease was granted while no holder stood (design #2819,
    /// phase 2 of issue #3804). Authority-only: the append authority
    /// writes this, never a lease holder on its own behalf. `epoch` is
    /// the resulting epoch (`previous + 1`).
    LeaseGranted {
        /// The new holder's authenticated identity.
        holder: String,
        /// The resulting lease epoch.
        epoch: u64,
        /// When the granted term expires, in unix milliseconds on the
        /// authority's clock; absent for an untermed holder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at_ms: Option<u64>,
        /// The entry's durable per-world journal position (#13711):
        /// strictly increasing across lease entries in journal order,
        /// assigned by the append authority. `0` means unstamped: a
        /// lease entry written before positions existed.
        #[serde(default)]
        position: u64,
    },
    /// The current holder's lease term was renewed by the authority
    /// (design #2819). The epoch is unchanged.
    LeaseRenewed {
        /// The holder whose term was renewed.
        holder: String,
        /// The (unchanged) lease epoch.
        epoch: u64,
        /// The new term expiry, in unix milliseconds.
        expires_at_ms: u64,
        /// The entry's durable per-world journal position (#13711);
        /// `0` means unstamped (pre-positions entry).
        #[serde(default)]
        position: u64,
    },
    /// The write lease was handed from one holder to another
    /// (design #2819). This entry's journal position is the ownership
    /// boundary: before it only the old epoch passes the append gate,
    /// after it only the new one. `epoch` is the resulting epoch.
    LeaseHandedOff {
        /// The holder giving up execution.
        from: String,
        /// The holder taking over execution.
        to: String,
        /// The resulting lease epoch.
        epoch: u64,
        /// When the new holder's term expires, in unix milliseconds;
        /// absent for an untermed holder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at_ms: Option<u64>,
        /// The entry's durable per-world journal position (#13711);
        /// `0` means unstamped (pre-positions entry).
        #[serde(default)]
        position: u64,
    },
    /// The write lease was revoked by the authority (design #2819):
    /// the former holder is fenced at the resulting epoch and no
    /// holder stands until the next grant.
    LeaseRevoked {
        /// The holder whose lease was revoked.
        former_holder: String,
        /// The resulting lease epoch.
        epoch: u64,
        /// Why the lease was revoked.
        reason: String,
        /// The entry's durable per-world journal position (#13711);
        /// `0` means unstamped (pre-positions entry).
        #[serde(default)]
        position: u64,
    },
    /// An authenticated append attempt was refused by the append gate
    /// and the authority journaled the attempt as an audit record
    /// (design #2819). The attempted entry itself was not applied.
    /// Control metadata: replay rebuilds the audit, never the program.
    LeaseWriteRejected {
        /// The authenticated writer identity that was refused.
        writer: String,
        /// The epoch the writer presented.
        presented_epoch: u64,
        /// The client operation ID the writer presented.
        operation_id: String,
        /// The authority's epoch when the attempt was refused.
        observed_epoch: u64,
        /// Why the attempt was refused.
        reason: LeaseRejectionReason,
        /// When the authority received the attempt, in unix
        /// milliseconds on the authority's clock.
        received_at_ms: u64,
        /// The entry's durable per-world journal position (#13711);
        /// `0` means unstamped (pre-positions entry).
        #[serde(default)]
        position: u64,
    },
    /// The append funnel's stamp for the mutation entries that follow
    /// it (#13938 item 1): the authenticated writer, lease epoch and
    /// operation ID under which the covered appends were admitted.
    /// Emitted by the world actor's persist funnel from the write
    /// lease in force, so every mutation path carries the metadata
    /// without each entry kind growing its own copy. Replay validates
    /// that a stamp names the holder at its epoch and that the
    /// mutation entries after it are covered by it (see
    /// `WorldCore::restore`). Audit-only: applying a stamp changes no
    /// restored state beyond the stamp accounting itself. Requires
    /// [`JOURNAL_VERSION_APPEND_STAMP`]: a version-18 binary cannot
    /// parse the entry kind and would fail mid-replay, so a journal
    /// containing one must be refused at the header check instead.
    AppendStamp {
        /// The authenticated writer identity: the write-lease holder
        /// in force for the covered appends, or the DO authority
        /// ([`super::DO_WRITE_LEASE_HOLDER`]) when no holder stands —
        /// e.g. the stamp covering a lease grant itself.
        writer: String,
        /// The write-lease epoch in force for the covered appends.
        epoch: u64,
        /// The operation ID of the covered append operation, sourced
        /// at the lease boundary: `{writer}:{epoch}:{seq}`, where
        /// `seq` counts the journal's stamps in append order from 1.
        /// Client operation IDs reach the journal only through the
        /// lease rejection audit until the native-transport item of
        /// #13938 lands; the funnel's own sequence is the operation
        /// identity available at this boundary.
        operation_id: String,
    },
    /// A mirror sync round's confirmed position (#13938 item 2): the
    /// journal position — a [`super::ReplicationCursor`] ordinal, the
    /// count of journal entries the mirror has absorbed — that the
    /// mirror had durably confirmed for `writer`'s epoch when the
    /// round completed. Journaled with the journal's own metadata so
    /// a crash between the sync round and a lease handoff cannot lose
    /// the confirmed position: replay rebuilds the newest receipt for
    /// the current epoch, and the replay barrier armed by the handoff
    /// targets exactly this position. Control metadata like
    /// [`JournalEntry::AppendStamp`]: applying a receipt changes no
    /// restored state beyond the receipt/barrier accounting itself,
    /// and a receipt is exempt from append-stamp coverage. Requires
    /// [`JOURNAL_VERSION_MIRROR_RECEIPT`]: a version-19 binary cannot
    /// parse the entry kind and would fail mid-replay, so a journal
    /// containing one must be refused at the header check instead.
    MirrorPositionReceipt {
        /// The mirror-confirmed journal position: the ordinal of the
        /// last journal entry the mirror absorbed for this epoch.
        position: u64,
        /// The write-lease epoch the confirmed position belongs to.
        epoch: u64,
        /// The write-lease holder whose appends the mirror confirmed.
        writer: String,
    },
    /// One UTF-8-safe part of a compacted program snapshot. The complete set
    /// immediately precedes its checkpoint and is keyed by that checkpoint's
    /// sequence.
    CheckpointSnapshotPart {
        /// Sequence of the checkpoint these bytes belong to.
        sequence: u64,
        /// Zero-based position within this part set.
        part_index: u32,
        /// Number of parts in this set.
        part_count: u32,
        /// UTF-8 snapshot bytes for this part.
        bytes: String,
    },
    /// One bounded part of the retained participant-event window.
    CheckpointEventsPart {
        /// Sequence of the checkpoint these events belong to.
        sequence: u64,
        /// Zero-based position within this part set.
        part_index: u32,
        /// Number of parts in this set.
        part_count: u32,
        /// Ordered events in this part.
        events: Vec<WorldEvent>,
    },
    /// One bounded part of the retained admin-history window.
    CheckpointAdminPart {
        /// Sequence of the checkpoint these events belong to.
        sequence: u64,
        /// Zero-based position within this part set.
        part_index: u32,
        /// Number of parts in this set.
        part_count: u32,
        /// Ordered events in this part.
        events: Vec<WorldEvent>,
    },
    /// The world as of `sequence`, standing in for every event up to it. Only
    /// ever written by compaction, directly after the participant entries.
    Checkpoint {
        /// Sequence of the last event the checkpoint covers.
        sequence: u64,
        /// Active program.
        module_hash: String,
        /// Seed the program was initialized with.
        seed: u64,
        /// Provenance of the active module, if it was recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<ModuleProvenance>,
        /// Requested resource profile. Absent in older checkpoints.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        execution_profile: Option<crate::world_limits::WorldExecutionProfile>,
        /// The world's capability ceiling. Absent in older checkpoints, and
        /// when it is the whole catalog.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caps_ceiling: Option<Vec<String>>,
        /// Pending schedules. Absent when none are pending, and it must
        /// match the `ScheduleSet` entries before it. One-shot schedules
        /// serialize in the legacy `(id, at_ms)` pair form; recurring
        /// schedules (#1355) serialize as an object carrying their
        /// interval and remaining fires.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schedules: Option<Vec<CheckpointSchedule>>,
        /// Live `kv` store entries (#1062). Absent when the store is
        /// empty, and it must match the `KvSet` entries before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kv: Option<Vec<CheckpointKvEntry>>,
        /// Live blob index (#1062): hash and content size per live
        /// blob. Absent when the world holds no blobs, and it must
        /// match the `BlobStored` entries before it. Only the index
        /// is declared, never the content — the entries carry the
        /// bytes, and each is hash-verified as it replays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blobs: Option<Vec<CheckpointBlobEntry>>,
        /// Active region-seam handoffs (#3870 phase 1, design #2818 §3):
        /// export fences/payloads, import receipts/dedupe keys and owner
        /// epochs, so compaction cannot resurrect an exported entity or
        /// forget an import. Absent when no handoff is active, and in
        /// checkpoints written before journal version 3.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transfers: Option<Vec<HandoffTransferState>>,
        /// The journal-resident write lease as of this checkpoint
        /// (design #2819, phase 2 of issue #3804): current holder,
        /// epoch and term, the full transition history, and the
        /// rejection audit, so compaction cannot reset the epoch or
        /// lose proof of ownership. Absent when the lease is still the
        /// bootstrap state, and in checkpoints written before journal
        /// version 7.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lease: Option<WriteLease>,
        /// The program's own serialization of its state.
        snapshot: String,
        /// Recent events kept for reconnect catch-up.
        events: Vec<WorldEvent>,
        /// Ordered sequenced and host-originated events retained for the
        /// admin-only fixture export. Absent in older checkpoints.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        admin_history: Option<JournalAdminHistory>,
        /// Participants whose join the program has seen without a later leave.
        /// `Some(empty)` records a known-empty set; `None` is reserved for
        /// legacy checkpoints and triggers the documented migration fallback.
        /// See the journal-version contract.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open_presence: Option<Vec<u64>>,
    },
}

/// The bounded ordered event window carried across journal compaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalAdminHistory {
    pub(crate) events: Vec<WorldEvent>,
    pub(crate) complete: bool,
}

impl JournalAdminHistory {
    /// Build an admin-history window for a checkpoint.
    ///
    /// This is the public construction path for code outside
    /// `id-worlds` — benches, integration tests and downstream
    /// tooling writing journal fixtures (#13421): the fields stay
    /// crate-private so the window's contents are only ever set
    /// whole, here or by the journal writer itself. `events` is the
    /// ordered sequenced and host-originated window the checkpoint
    /// carries; `complete` states whether that window reaches back
    /// to the start of the world's history, the same claim the
    /// writer records from its own admin-history state.
    pub const fn new(events: Vec<WorldEvent>, complete: bool) -> Self {
        Self { events, complete }
    }

    /// The ordered events this window carries.
    pub fn events(&self) -> &[WorldEvent] {
        &self.events
    }

    /// Whether this window reaches back to the start of the
    /// world's history.
    pub const fn is_complete(&self) -> bool {
        self.complete
    }

    /// Consume the window, returning its events.
    pub fn into_events(self) -> Vec<WorldEvent> {
        self.events
    }
}

impl JournalEntry {
    /// The journal entry for one accepted safety report (#18853):
    /// the report's signed identity and a digest of the signed
    /// document, never its content. `report_id` is the report's
    /// content address as `SignedReport::id` computes it, `reporter`
    /// the key the report names, and `subject` the target's display
    /// form. The caller appends the entry to the journal of the world
    /// the report targets when the filing is accepted; a duplicate
    /// filing (the log returns the existing fact) appends nothing.
    #[must_use]
    pub fn safety_report_filed(
        report_id: &str,
        reporter: &str,
        subject: &str,
        signed_document: &[u8],
        filed_at_ms: u64,
    ) -> Self {
        Self::SafetyReportFiled {
            report_id: report_id.to_owned(),
            reporter: reporter.to_owned(),
            subject: subject.to_owned(),
            report_digest: hex_encode(blake3::hash(signed_document).as_bytes()),
            filed_at_ms,
        }
    }

    /// The journal entry for one operator block or unblock action
    /// (#18853): the block kind's stable name and a digest of the
    /// named value's bytes — the value itself is never journaled.
    /// The caller appends the entry to the journal of a world the
    /// action names when the action is taken through the `BlockList`
    /// holder.
    #[must_use]
    pub fn block_recorded(kind: &str, value: &[u8], blocked: bool, at_ms: u64) -> Self {
        Self::BlockRecorded {
            kind: kind.to_owned(),
            value_digest: hex_encode(blake3::hash(value).as_bytes()),
            blocked,
            at_ms,
        }
    }
}

/// Version written in a new journal's [`JournalEntry::Created`] header.
///
/// Journal upgrade/rollback contract (issue #227): a journal is created at
/// version 1 and stays at version 1 until it contains an entry kind a
/// version-1 binary cannot read. New entry kinds raise the header to the
/// highest required version *before* the entry is appended, by atomically
/// rewriting the journal (sibling temp file, fsync, rename), so a failed bump
/// leaves the old journal untouched. The first such entries were an
/// [`JournalEntry::ExecutionProfile`], a region-handoff entry, an entry
/// carrying a per-world total memory budget, and a checkpoint carrying
/// open program-visible presence. A binary refuses any journal newer than
/// [`MAX_JOURNAL_VERSION`] at the header check in [`crate::world::WorldCore::restore`],
/// never mid-read. New binaries accept versions 1..=[`MAX_JOURNAL_VERSION`],
/// so existing journals stay readable and a journal that never needs a newer
/// entry kind is never migrated.
pub const JOURNAL_VERSION: u32 = 1;

/// Header version of a journal that contains a
/// [`JournalEntry::ExecutionProfile`] or [`JournalEntry::BuilderInstalled`]:
/// entry kinds a version-1 binary cannot read. See the contract on
/// [`JOURNAL_VERSION`].
pub const JOURNAL_VERSION_EXECUTION_PROFILE: u32 = 2;

/// Header version of a journal that contains a region-seam handoff entry
/// ([`JournalEntry::EntityExported`] / [`JournalEntry::EntityImported`], an
/// entity-addressed [`WorldEventKind::EntityInput`] event, or a checkpoint
/// carrying handoff transfers): the first entry kinds a version-2 binary
/// cannot read (#3870 phase 1, design #2818 §3). See the contract on
/// [`JOURNAL_VERSION`].
pub const JOURNAL_VERSION_REGION_HANDOFF: u32 = 3;

/// Header version of a journal that persists a per-world total memory
/// budget (#557 Phase 1, design `doc/2026-11-01_design_id557.md`): an
/// [`JournalEntry::ExecutionProfile`] or [`JournalEntry::Checkpoint`]
/// whose profile sets `total_memory_bytes`. An older binary would parse
/// the entry yet silently ignore the budget it cannot account for, so the
/// budget requires a version the old binary refuses at the header check.
/// Profiles and checkpoints without a budget keep their existing version.
pub const JOURNAL_VERSION_WORLD_BUDGET: u32 = 4;

/// Header version of a checkpoint that carries open program-visible presence.
/// Version-4 binaries would ignore the field and fail to close those joins on
/// restart, so such checkpoints must be refused by them. This follows the
/// world-budget journal version so both features retain distinct contracts.
/// (Renumbered from 4 to 5 when this branch merged main: main had already
/// assigned version 4 to the world-budget contract above.)
pub const JOURNAL_VERSION_OPEN_PRESENCE: u32 = 5;

/// Header version required by compacted checkpoint part entries. Older
/// binaries refuse these entries at the header check instead of silently
/// restoring an incomplete checkpoint.
pub const JOURNAL_VERSION_CHECKPOINT_PARTS: u32 = 6;

/// Header version of a journal that contains a native-spill write
/// lease entry ([`JournalEntry::LeaseGranted`] and its siblings), or a
/// checkpoint carrying a non-bootstrap [`WriteLease`] (design #2819,
/// phase 2 of issue #3804). Version-6 binaries cannot read the lease
/// records and would restore a world with no fencing state, so they
/// must refuse the journal at the header check.
pub const JOURNAL_VERSION_WRITE_LEASE: u32 = 7;

/// Header version of a journal that contains a recurring schedule: a
/// [`JournalEntry::ScheduleSet`] carrying an interval / remaining count,
/// or a checkpoint declaring one (#1355). Version-7 binaries would parse
/// the entry yet silently restore the series as a one-shot schedule, so
/// they must refuse the journal at the header check.
pub const JOURNAL_VERSION_SCHEDULE_RECURRENCE: u32 = 8;

/// Header version of a journal that contains a signed-play entry
/// ([`JournalEntry::AuthorKeyBound`] / [`JournalEntry::SignedMoveAccepted`],
/// issue #4346). Version-8 binaries cannot read these entries and would
/// restore a world whose signed chains were silently lost, so they must
/// refuse the journal at the header check. (Signed play originally also
/// claimed version 8 in PR #9037; the rebase onto the #1355 recurrence
/// bump renumbered it to 9.)
pub const JOURNAL_VERSION_SIGNED_PLAY: u32 = 9;

/// Header version of a journal that contains a portal-grant entry
/// ([`JournalEntry::PortalGrantSet`], F12.14 wiring, code#1068).
/// Version-9 binaries cannot read these entries and would restore a
/// world whose portal grants were silently lost, so they must refuse
/// the journal at the header check.
pub const JOURNAL_VERSION_PORTALS: u32 = 10;

/// Header version of a journal that records a program-bundle install.
///
/// That is a `ProgramInstalled` event, or a checkpoint, whose provenance is
/// [`ModuleProvenance::Bundle`] (#8280). Version-10 binaries cannot parse
/// that provenance and would fail mid-replay, so they must refuse the
/// journal at the header check.
pub const JOURNAL_VERSION_PROGRAM_BUNDLE: u32 = 11;

/// Journal version 12 (#11960): `Issued` entries carry `issued_at` and
/// `Revoked` entries carry `revoked_at`. The fields are optional, so a
/// version-11 reader would parse such an entry, drop the time and lose it
/// at its next checkpoint; an entry that carries a time therefore requires
/// this version, and an older binary refuses the journal at the header
/// check instead.
pub const JOURNAL_VERSION_JOIN_TIMES: u32 = 12;

/// Journal version 13 (#1062): the `kv` store entries
/// ([`JournalEntry::KvSet`] / [`JournalEntry::KvDeleted`]) and a
/// checkpoint carrying a `kv` field. A version-12 binary cannot parse
/// the new entry kinds and would fail mid-replay, so a journal
/// containing them must be refused at the header check instead.
pub const JOURNAL_VERSION_KV: u32 = 13;

/// Journal version 14 (#1062): the `blob` store entries
/// ([`JournalEntry::BlobStored`] / [`JournalEntry::BlobRemoved`])
/// and a checkpoint carrying a `blobs` field. A version-13 binary
/// cannot parse the new entry kinds and would fail mid-replay, so a
/// journal containing them must be refused at the header check
/// instead.
pub const JOURNAL_VERSION_BLOB: u32 = 14;

/// Journal version 15 (#1062): a journal that carries a
/// `notify` provider event — a committed (or retained) event of
/// kind [`WorldEventKind::Notification`]. The entry kinds are the
/// old ones; the *event* kind is new, exactly as an
/// entity-addressed input event required
/// [`JOURNAL_VERSION_REGION_HANDOFF`]. A version-14 binary cannot
/// parse the event kind and would fail mid-replay, so a journal
/// containing one must be refused at the header check instead.
pub const JOURNAL_VERSION_NOTIFY: u32 = 15;

/// Journal version 16 (#13711): a lease entry
/// ([`JournalEntry::LeaseGranted`] and its siblings) carrying a
/// stamped journal `position`, or a checkpoint carrying a lease
/// history with stamped positions. The field is optional, so a
/// version-15 binary would parse such an entry yet drop the
/// position at its next checkpoint — silently unmooring the
/// replay barrier the position names — so a journal containing a
/// stamped position must be refused at the header check instead.
/// Unstamped (position 0) lease entries keep version 7.
pub const JOURNAL_VERSION_LEASE_POSITION: u32 = 16;

/// Journal version 17 (#14731 slice 2b): a
/// [`JournalEntry::PresentationPolicy`] entry. A version-16 binary cannot
/// parse the entry kind and would fail mid-replay, so a journal containing
/// one must be refused at the header check instead.
pub const JOURNAL_VERSION_PRESENTATION_POLICY: u32 = 17;

/// Journal version 18 (#8282 slice 6): template role-definition records.
/// Older readers cannot parse the entry kind and must refuse such journals.
pub const JOURNAL_VERSION_TEMPLATE_ROLES: u32 = 18;

/// Journal version 19 (#13938 item 1): an
/// [`JournalEntry::AppendStamp`] entry. A version-18 binary cannot
/// parse the entry kind and would fail mid-replay, so a journal
/// containing one must be refused at the header check instead.
pub const JOURNAL_VERSION_APPEND_STAMP: u32 = 19;

/// Journal version 20 (#13938 item 2): a
/// [`JournalEntry::MirrorPositionReceipt`] entry. A version-19 binary
/// cannot parse the entry kind and would fail mid-replay, so a journal
/// containing one must be refused at the header check instead.
pub const JOURNAL_VERSION_MIRROR_RECEIPT: u32 = 20;

/// Journal version 21 (#18887): a [`JournalEntry::HttpFetchSources`]
/// entry. A version-20 binary cannot parse the entry kind and would fail
/// mid-replay, or, worse, a reader that skipped it would restore a world
/// with no declared source set and fetch beyond what the app declared, so
/// a journal containing one must be refused at the header check instead.
pub const JOURNAL_VERSION_HTTP_FETCH_SOURCES: u32 = 21;

/// Journal version 22 (#8546): a [`JournalEntry::ProgramStateCarried`]
/// entry. A version-21 binary cannot parse the entry kind, and if it
/// skipped it the upgraded program would restart from `init(seed)` and
/// silently lose the state the upgrade carried, so a journal containing
/// one must be refused at the header check instead.
pub const JOURNAL_VERSION_PROGRAM_UPGRADE: u32 = 22;

/// Journal version 23 (#18993): a [`JournalEntry::HttpFetchCapture`]
/// entry. A version-22 binary cannot parse the entry kind and would fail
/// mid-replay, or, worse, a reader that skipped it would restore a world
/// with no capture records and #18888's lifetime enforcement would have
/// nothing to attach to, so a journal containing one must be refused at
/// the header check instead. (Renumbered from 22 on merge: #18982 took
/// version 22 for carried program state first.)
pub const JOURNAL_VERSION_HTTP_FETCH_CAPTURE: u32 = 23;

/// Journal version 24 (#18853): a [`JournalEntry::ChatRefused`] entry.
/// A version-23 binary cannot parse the entry kind and would fail
/// mid-replay, so a journal containing one must be refused at the
/// header check instead. (Renumbered from 23 on merge: #18993 took
/// version 23 for the http.fetch capture record first.)
pub const JOURNAL_VERSION_CHAT_REFUSAL: u32 = 24;

/// Journal version 25 (#18853): a [`JournalEntry::SafetyReportFiled`]
/// or [`JournalEntry::BlockRecorded`] entry. A version-24 binary
/// cannot parse the entry kinds and would fail mid-replay, so a
/// journal containing one must be refused at the header check
/// instead. (Version 24 was taken by the `ChatRefused` entry of the
/// #18853 journaled-refusal slice, PR #19005, in landing order; this
/// constant is the next integer after it.)
pub const JOURNAL_VERSION_SAFETY_RECORDS: u32 = 25;

/// Journal version 26 (#8546): a [`JournalEntry::InstallPolicySet`]
/// entry. A version-25 binary cannot parse the entry kind, and if it
/// skipped it the install would restore with the policy it had before the
/// owner changed it, so a journal containing one must be refused at the
/// header check instead.
pub const JOURNAL_VERSION_INSTALL_POLICY: u32 = 26;

/// Journal version 27 (#18842): the [`JournalEntry::Expelled`] and
/// [`JournalEntry::Admitted`] membership entries. A version-26 binary
/// cannot parse them, and if it skipped them an expelled account could
/// be issued a capability again after a restart, so a journal containing
/// one must be refused at the header check instead.
pub const JOURNAL_VERSION_MEMBERSHIP: u32 = 27;

/// Version 28: explicit participant governance assignments (#18842).
/// Older readers must refuse rather than discard a grant's ancestry.
pub const JOURNAL_VERSION_GOVERNANCE_GRANTS: u32 = 28;

/// Version 29 (#21488): admission locks and account tags, the
/// [`JournalEntry::LockSet`], [`JournalEntry::LockCleared`],
/// [`JournalEntry::TagAdded`] and [`JournalEntry::TagRemoved`] entries.
/// A version-28 binary that skipped them would admit agents a lock
/// refuses, so it must refuse the journal at the header check instead.
pub const JOURNAL_VERSION_ADMISSION_LOCKS: u32 = 29;

/// Version 30 (#21495): the [`JournalEntry::CharterAdopted`] entry. A
/// version-29 binary that skipped it would run the world under its old
/// charter, so it must refuse the journal at the header check instead.
pub const JOURNAL_VERSION_CONSTITUTION: u32 = 30;

/// Newest journal version this binary can read. Journals with a higher
/// header version are refused at the header check, before any entry is
/// applied.
pub const MAX_JOURNAL_VERSION: u32 = JOURNAL_VERSION_CONSTITUTION;

/// The header version a journal must carry once it contains `entry`: version 2
/// for execution-profile entries, version 3 for region-handoff entries,
/// version 4 for entries persisting a per-world total memory budget, version 5
/// for checkpoints with open-presence metadata, and version 6 for checkpoint
/// part entries. Checkpoints combine the requirements of their transfers,
/// retained events, profile and presence field. A lease entry carrying a
/// stamped journal position requires version 16, as does a checkpoint whose
/// lease history carries one; unstamped lease entries keep version 7.
/// A presentation-policy entry requires version 17. A template-roles
/// entry requires version 18. An append-stamp entry requires
/// version 19. A mirror-position-receipt entry requires version 20. An
/// `http.fetch` source-set entry requires version 21. A
/// carried-program-state entry requires version 22. An
/// `http.fetch` capture entry requires version 23. A chat-refusal
/// audit entry requires version 24. A safety-report or block audit
/// entry requires version 25. An install-policy entry requires version 26,
/// membership admission/expulsion entries require version 27, governance
/// grant entries require version 28, admission-lock and tag entries require
/// version 29, and charter adoption entries require version 30.
///
/// Any entry that records a program-bundle install additionally requires
/// [`JOURNAL_VERSION_PROGRAM_BUNDLE`].
#[must_use]
pub fn journal_version_required_by(entry: &JournalEntry) -> u32 {
    let kind = entry_kind_version(entry);
    if records_bundle_install(entry) {
        kind.max(JOURNAL_VERSION_PROGRAM_BUNDLE)
    } else {
        kind
    }
}

/// Whether `event` installs a program from a bundle.
const fn is_bundle_install(event: &WorldEvent) -> bool {
    matches!(
        &event.kind,
        WorldEventKind::ProgramInstalled {
            provenance: Some(provenance),
            ..
        } if provenance.is_bundle()
    )
}

/// Whether `entry` carries bundle provenance anywhere a reader must parse it.
fn records_bundle_install(entry: &JournalEntry) -> bool {
    match entry {
        JournalEntry::Committed { event } | JournalEntry::System { event } => {
            is_bundle_install(event)
        }
        JournalEntry::EntityExported { source_event, .. } => is_bundle_install(source_event),
        JournalEntry::EntityImported {
            destination_event, ..
        } => is_bundle_install(destination_event),
        JournalEntry::CheckpointEventsPart { events, .. }
        | JournalEntry::CheckpointAdminPart { events, .. } => events.iter().any(is_bundle_install),
        JournalEntry::Checkpoint {
            provenance,
            events,
            admin_history,
            ..
        } => {
            provenance.as_ref().is_some_and(ModuleProvenance::is_bundle)
                || events.iter().any(is_bundle_install)
                || admin_history
                    .as_ref()
                    .is_some_and(|history| history.events.iter().any(is_bundle_install))
        }
        _ => false,
    }
}

/// The version `entry`'s own kind and fields require, before provenance.
fn entry_kind_version(entry: &JournalEntry) -> u32 {
    // A persisted budget always requires the budget version, on top of any
    // version the entry kind itself already requires.
    let budget_version = |profile: Option<&crate::world_limits::WorldExecutionProfile>| {
        if profile.is_some_and(|p| p.total_memory_bytes.is_some()) {
            JOURNAL_VERSION_WORLD_BUDGET
        } else {
            JOURNAL_VERSION
        }
    };
    match entry {
        JournalEntry::EntityExported { .. } | JournalEntry::EntityImported { .. } => {
            JOURNAL_VERSION_REGION_HANDOFF
        }
        JournalEntry::LeaseGranted { position, .. }
        | JournalEntry::LeaseRenewed { position, .. }
        | JournalEntry::LeaseHandedOff { position, .. }
        | JournalEntry::LeaseRevoked { position, .. }
        | JournalEntry::LeaseWriteRejected { position, .. } => {
            if *position == 0 {
                JOURNAL_VERSION_WRITE_LEASE
            } else {
                JOURNAL_VERSION_LEASE_POSITION
            }
        }
        JournalEntry::AuthorKeyBound { .. } | JournalEntry::SignedMoveAccepted { .. } => {
            JOURNAL_VERSION_SIGNED_PLAY
        }
        JournalEntry::CheckpointSnapshotPart { .. }
        | JournalEntry::CheckpointEventsPart { .. }
        | JournalEntry::CheckpointAdminPart { .. } => JOURNAL_VERSION_CHECKPOINT_PARTS,
        JournalEntry::Committed { event } | JournalEntry::System { event } => match &event.kind {
            WorldEventKind::EntityInput { .. } => JOURNAL_VERSION_REGION_HANDOFF,
            WorldEventKind::Notification { .. } => JOURNAL_VERSION_NOTIFY,
            _ => JOURNAL_VERSION,
        },
        // A checkpoint stands in for the entries it compacted, so it must
        // require every version its contents require: its transfer list,
        // and its retained events — a retained `EntityInput` event is a
        // version-3 kind even when no handoff is active (Codex review on
        // PR #3922).
        JournalEntry::ScheduleSet {
            interval_ms,
            remaining,
            target,
            ..
        } if interval_ms.is_some() || remaining.is_some() || target.is_some() => {
            JOURNAL_VERSION_SCHEDULE_RECURRENCE
        }
        JournalEntry::ScheduleGrantSet { .. } | JournalEntry::ScheduleReceived { .. } => {
            JOURNAL_VERSION_SCHEDULE_RECURRENCE
        }
        JournalEntry::KvSet { .. } | JournalEntry::KvDeleted { .. } => JOURNAL_VERSION_KV,
        JournalEntry::BlobStored { .. } | JournalEntry::BlobRemoved { .. } => JOURNAL_VERSION_BLOB,
        JournalEntry::PortalGrantSet { .. } => JOURNAL_VERSION_PORTALS,
        JournalEntry::PresentationPolicy { .. } => JOURNAL_VERSION_PRESENTATION_POLICY,
        JournalEntry::TemplateRolesSet { .. } => JOURNAL_VERSION_TEMPLATE_ROLES,
        JournalEntry::AppendStamp { .. } => JOURNAL_VERSION_APPEND_STAMP,
        JournalEntry::MirrorPositionReceipt { .. } => JOURNAL_VERSION_MIRROR_RECEIPT,
        JournalEntry::HttpFetchSources { .. } => JOURNAL_VERSION_HTTP_FETCH_SOURCES,
        JournalEntry::ProgramStateCarried { .. } => JOURNAL_VERSION_PROGRAM_UPGRADE,
        JournalEntry::HttpFetchCapture { .. } => JOURNAL_VERSION_HTTP_FETCH_CAPTURE,
        JournalEntry::ChatRefused { .. } => JOURNAL_VERSION_CHAT_REFUSAL,
        JournalEntry::SafetyReportFiled { .. } | JournalEntry::BlockRecorded { .. } => {
            JOURNAL_VERSION_SAFETY_RECORDS
        }
        JournalEntry::InstallPolicySet { .. } => JOURNAL_VERSION_INSTALL_POLICY,
        JournalEntry::Expelled { .. } | JournalEntry::Admitted { .. } => JOURNAL_VERSION_MEMBERSHIP,
        JournalEntry::GovernanceGranted { .. } => JOURNAL_VERSION_GOVERNANCE_GRANTS,
        JournalEntry::CharterAdopted { .. } => JOURNAL_VERSION_CONSTITUTION,
        JournalEntry::LockSet { .. }
        | JournalEntry::LockCleared { .. }
        | JournalEntry::TagAdded { .. }
        | JournalEntry::TagRemoved { .. } => JOURNAL_VERSION_ADMISSION_LOCKS,
        JournalEntry::Checkpoint {
            transfers,
            lease,
            events,
            open_presence,
            execution_profile,
            schedules,
            kv,
            blobs,
            admin_history,
            ..
        } => {
            // A checkpoint with a stamped lease history requires
            // version 16, above every other content version: the
            // check is ordered highest-first, so this arm comes
            // before the notify/blob/kv arms below.
            let base = if lease
                .as_ref()
                .is_some_and(|lease| lease.last_position() > 0)
            {
                JOURNAL_VERSION_LEASE_POSITION
            // A retained `Notification` event is a version-15 kind
            // wherever the checkpoint carries it — the retained
            // events or the admin history (the both-places check
            // the bundle-provenance rule uses).
            } else if events
                .iter()
                .any(|event| matches!(event.kind, WorldEventKind::Notification { .. }))
                || admin_history.as_ref().is_some_and(|history| {
                    history
                        .events
                        .iter()
                        .any(|event| matches!(event.kind, WorldEventKind::Notification { .. }))
                })
            {
                JOURNAL_VERSION_NOTIFY
            } else if blobs.is_some() {
                JOURNAL_VERSION_BLOB
            } else if kv.is_some() {
                JOURNAL_VERSION_KV
            } else if schedules.as_ref().is_some_and(|declared| {
                declared
                    .iter()
                    .any(|schedule| schedule.interval_ms.is_some() || schedule.remaining != 1)
            }) {
                JOURNAL_VERSION_SCHEDULE_RECURRENCE
            } else if lease.is_some() {
                JOURNAL_VERSION_WRITE_LEASE
            } else if open_presence.is_some() {
                JOURNAL_VERSION_OPEN_PRESENCE
            } else if transfers.is_some()
                || events
                    .iter()
                    .any(|event| matches!(event.kind, WorldEventKind::EntityInput { .. }))
            {
                JOURNAL_VERSION_REGION_HANDOFF
            } else {
                JOURNAL_VERSION
            };
            base.max(budget_version(execution_profile.as_ref()))
        }
        JournalEntry::ExecutionProfile { profile } => {
            JOURNAL_VERSION_EXECUTION_PROFILE.max(budget_version(Some(profile)))
        }
        JournalEntry::BuilderInstalled { .. } => JOURNAL_VERSION_EXECUTION_PROFILE,
        JournalEntry::Issued {
            issued_at: Some(_), ..
        }
        | JournalEntry::Revoked {
            revoked_at: Some(_),
            ..
        } => JOURNAL_VERSION_JOIN_TIMES,
        _ => JOURNAL_VERSION,
    }
}

/// When a journal acknowledges an append relative to the sync that
/// makes it durable (#557; design record
/// `doc/2026-11-23T00-24-00Z_design_journal_ack_modes`).
///
/// The mode is a property of the journal, chosen per world at open
/// time (see `WorldLimits::journal_ack_mode`). It is runtime
/// configuration, never journaled state: the entry bytes, the journal
/// format and the recovery scan are identical in every mode, so
/// reopening a journal under a different mode re-reads exactly the
/// entries that survived — a mode changes what a *future*
/// acknowledgement promises, never what existing bytes mean.
///
/// The three durability levers, side by side:
///
/// - **The sync primitive** is `fdatasync` per sync, in every mode.
///   Sharing one `syncfs` across journals was measured on three
///   filesystems and lost to `fdatasync` on all of them (fleet runner
///   ~2.5x, sandbox btrfs ~1.26x, reference-laptop ext4 1.07x median /
///   1.44x p99), so it is not used; the question reopens only if
///   `syncfs` gets cheaper than `fdatasync`.
/// - **Sync sharing** (group commit) needs appends to queue behind an
///   in-flight sync; a journal's only producer is its owning actor,
///   blocked until the in-flight append returns, so per-journal
///   concurrency is 1 by construction and the measured batching
///   headroom at the F12.12 operating point is zero. `append_batch`
///   already lands a caller-formed batch with a single sync.
/// - **Ack timing** — this enum — is the remaining lever: how much
///   durability an acknowledgement waits for. It is a semantics
///   choice, so it is opt-in per world and the default does not move.
///
/// Guarantees that hold in **every** mode: appends land in call order
/// and a completed sync always covers a prefix of the history, so
/// recovery never sees a later entry without its predecessors; a
/// *process* crash loses nothing already written (the bytes are in the
/// OS page cache) — the loss window below is an OS crash or power
/// loss; transactions and compaction always build, sync and rename a
/// complete journal, regardless of mode. One honesty note for the
/// relaxed modes: the replication feed reads written journal bytes,
/// so a replica can receive an entry before it is durable on the
/// source, and after a source OS crash can hold an entry the source's
/// recovered journal no longer has. Worlds that replicate for
/// durability rather than liveness should stay in `Sync` mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalAckMode {
    /// Acknowledge only after a sync covering the entry completes:
    /// one `write_all` + one `sync_data` per append, one sync per
    /// batch. Acknowledged means durable, unconditionally — the
    /// original `WorldJournal` contract, byte-for-byte.
    ///
    /// Cost: one sync latency on every input's ack path (the #557
    /// profile: the ack essentially *is* the sync wait). Choose this
    /// unless a world has a measured reason not to; it is the default
    /// because it is the only mode that never loses an acknowledged
    /// input.
    #[default]
    Sync,
    /// Acknowledge after the write; sync once per
    /// `crate::world_store::JOURNAL_ACK_BATCH_SIZE` appends. An
    /// acknowledged append is durable once its batch's sync completes;
    /// until then it is written but not durable.
    ///
    /// Guarantee: recovery after a crash sees a prefix of the
    /// acknowledged history — loss is bounded to the unsynced tail,
    /// at most `JOURNAL_ACK_BATCH_SIZE - 1` acknowledged appends plus
    /// the one in flight, never a hole in the middle. Choose this for
    /// high-rate worlds whose inputs are individually cheap to lose in
    /// a bounded tail and whose bottleneck is sync latency: it pays
    /// one sync per batch of inputs instead of one per input. (With a
    /// single sequential producer the win is sync *count*, not sync
    /// sharing.)
    Batched,
    /// Acknowledge after the write, with no sync on the append path at
    /// all. Durability arrives only at sync points: an explicit
    /// [`WorldJournal::sync`], a checkpoint/compaction, or a
    /// transaction.
    ///
    /// Guarantee: acknowledged means written to the OS, in order —
    /// nothing more. An OS crash can lose every input since the last
    /// sync point (in practice bounded by checkpoint cadence, since a
    /// checkpoint compaction syncs in full). Choose this only for
    /// worlds whose journal is a rebuildable cache — throwaway or dev
    /// worlds — never for history anyone will audit.
    Async,
}

/// Durable, append-only record of a world's history.
///
/// The actor calls `append` before acknowledging or broadcasting a mutation.
/// If `append` fails, the world turns read-only: acknowledged history must
/// never get ahead of durable history — in the journal's
/// [`JournalAckMode`] the ack may get ahead of *durability* only as far
/// as that mode's documented bound, and never ahead of the journal
/// itself.
pub trait WorldJournal: Send + 'static {
    /// The directory for host-private durable sidecars, when this journal is
    /// file-backed. These files are not journal events and are not included
    /// in participant-visible replication snapshots.
    fn host_private_state_dir(&self) -> Option<&Path> {
        None
    }

    /// Synced journal cursor used to fence host-private function checkpoints.
    #[cfg(feature = "sandbox-exec")]
    fn function_tick_position(
        &mut self,
    ) -> Result<crate::world_store::FunctionTickJournalPosition> {
        anyhow::bail!("journal does not support private function runtime durability")
    }

    /// The acknowledgement mode this journal runs (see
    /// [`JournalAckMode`]). The default is [`JournalAckMode::Sync`],
    /// the original durability-before-ack contract; a journal that
    /// relaxes it says so here, where any reader can see it.
    fn ack_mode(&self) -> JournalAckMode {
        JournalAckMode::Sync
    }

    /// Make every append acknowledged so far durable. In
    /// [`JournalAckMode::Sync`] this is a no-op by construction (each
    /// append synced before it returned); relaxed modes flush their
    /// unsynced tail here. Checkpoints, transactions and compaction
    /// are also sync points and never need this call first.
    ///
    /// # Errors
    ///
    /// Any I/O failure from the flush; the actor then refuses further
    /// mutations, as for a failed append.
    fn sync(&mut self) -> Result<()> {
        Ok(())
    }

    /// Append one entry, acknowledging it under this journal's
    /// [`JournalAckMode`](Self::ack_mode): in the default
    /// [`JournalAckMode::Sync`] the entry is durable before this
    /// returns.
    ///
    /// # Errors
    ///
    /// Any I/O failure; the actor then refuses further mutations.
    fn append(&mut self, entry: &JournalEntry) -> Result<()>;

    /// Append a batch of entries in order (group commit, #8239):
    /// where the journal can, the batch lands with a single sync. In
    /// [`JournalAckMode::Sync`] durability-before-ack applies to the
    /// batch as a whole - either every entry is durable or the batch
    /// has failed and none may be acknowledged; relaxed modes count
    /// the batch's entries toward their own sync accounting (see
    /// [`JournalAckMode`]). The default is the per-entry append loop,
    /// which is always correct, just slower.
    ///
    /// # Errors
    ///
    /// Any I/O failure; the actor then refuses further mutations.
    fn append_batch(&mut self, entries: &[JournalEntry]) -> Result<()> {
        for entry in entries {
            self.append(entry)?;
        }
        Ok(())
    }

    /// Capture the exact durable journal bytes and their header version.
    /// Implementations that do not own a readable journal may leave this
    /// unsupported; the replication feed is available only for durable
    /// journals that can provide an atomic snapshot from the world actor.
    fn replication_snapshot(&mut self) -> Result<JournalSnapshot> {
        bail!("this journal cannot provide a replication snapshot")
    }

    /// Capture a lightweight, readable source for a replication snapshot
    /// image — the initial replication feed, and the image a header-version
    /// or compaction reset republishes. Durable file journals should pin the
    /// file and its current length here, then defer reading the bytes until
    /// the network layer requests it. The default serves the owned bytes of
    /// [`replication_snapshot`](Self::replication_snapshot) back as a source,
    /// which is correct for journals whose image already lives in memory;
    /// journals that can provide neither should leave both unsupported
    /// rather than materializing a durable journal in the actor.
    fn replication_snapshot_source(&mut self) -> Result<JournalSnapshotSource> {
        let snapshot = self.replication_snapshot()?;
        Ok(JournalSnapshotSource::from_bytes(snapshot))
    }

    /// Current journal header version, when the implementation can report it.
    fn replication_header_version(&self) -> Option<u32> {
        None
    }

    /// Durably append a group of entries as one all-or-nothing transaction.
    /// Journals that cannot guarantee atomicity must leave the default in
    /// place; an install requiring paired event and audit records will then
    /// fail closed instead of falling back to separate appends.
    ///
    /// # Errors
    ///
    /// Any I/O failure, or if this journal does not support atomic groups.
    fn append_transaction(&mut self, _entries: &[JournalEntry]) -> Result<()> {
        bail!("this journal does not support atomic entry transactions")
    }

    /// Atomically replace the whole journal with `entries` (a header, the
    /// participants and a [`JournalEntry::Checkpoint`]). Either the old or
    /// the new journal survives a crash, never a mixture.
    ///
    /// # Errors
    ///
    /// Journals that cannot compact (the default), or any I/O failure. After
    /// an error the journal must still be a complete record of the world.
    fn compact(&mut self, _entries: &[JournalEntry]) -> Result<()> {
        bail!("this journal cannot be compacted")
    }
}

/// A byte-exact, newline-terminated journal image captured by the actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalSnapshot {
    /// Version in the journal's `Created` header.
    pub header_version: u32,
    /// Exact JSONL bytes, including every entry's newline.
    pub bytes: Vec<u8>,
}

/// A captured snapshot reader. File-backed journals keep only a pinned file
/// handle and the captured byte length in the actor; the network layer reads
/// the bytes after the actor has resumed handling commands.
///
/// A source is re-openable: every [`read`](Self::read) or scan starts a fresh
/// reader over the same captured image, so one captured source can be cloned
/// (for example into a broadcast reset update) and materialized independently
/// by every consumer, each off the actor's serial command path.
pub struct JournalSnapshotSource {
    /// Version in the journal's `Created` header.
    pub header_version: u32,
    /// Number of bytes belonging to this captured image.
    pub byte_len: u64,
    opener: Arc<dyn Fn() -> std::io::Result<Box<dyn Read + Send>> + Send + Sync>,
}

impl Clone for JournalSnapshotSource {
    fn clone(&self) -> Self {
        Self {
            header_version: self.header_version,
            byte_len: self.byte_len,
            opener: Arc::clone(&self.opener),
        }
    }
}

impl std::fmt::Debug for JournalSnapshotSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("JournalSnapshotSource")
            .field("header_version", &self.header_version)
            .field("byte_len", &self.byte_len)
            .finish_non_exhaustive()
    }
}

impl JournalSnapshotSource {
    /// Build a source from a reader factory. The factory is called once per
    /// materialization and must return a reader positioned at the start of
    /// the same captured image every time — for a file journal, a fresh
    /// position-independent reader over the pinned file; the captured length
    /// bounds what any one materialization reads.
    pub(crate) fn from_opener<F>(header_version: u32, byte_len: u64, opener: F) -> Self
    where
        F: Fn() -> std::io::Result<Box<dyn Read + Send>> + Send + Sync + 'static,
    {
        Self {
            header_version,
            byte_len,
            opener: Arc::new(opener),
        }
    }

    /// Build a source that serves an already-owned snapshot image. This is
    /// the fallback for journals whose image lives in memory (see the
    /// [`WorldJournal::replication_snapshot_source`] default); durable file
    /// journals override it with a pinned deferred source instead.
    pub(crate) fn from_bytes(snapshot: JournalSnapshot) -> Self {
        let bytes: Arc<[u8]> = Arc::from(snapshot.bytes);
        let byte_len = bytes.len() as u64;
        Self::from_opener(snapshot.header_version, byte_len, move || {
            Ok(Box::new(Cursor::new(Arc::clone(&bytes))) as Box<dyn Read + Send>)
        })
    }

    /// Open a fresh reader over the captured image, positioned at its start.
    ///
    /// # Errors
    ///
    /// If the underlying pinned image can no longer be opened for reading.
    fn open(&self) -> Result<Box<dyn Read + Send>> {
        (self.opener)().context("open captured journal snapshot source")
    }

    /// Read exactly the captured image. This consumes the source, so its file
    /// handle and the resulting byte buffer have one clear owner at a time.
    ///
    /// # Errors
    ///
    /// If the source cannot be read completely, is too large for this target,
    /// or does not end at a journal-entry boundary.
    pub fn read(self) -> Result<JournalSnapshot> {
        let capacity = usize::try_from(self.byte_len).context("journal snapshot is too large")?;
        let mut bytes = Vec::with_capacity(capacity);
        self.open()?
            .take(self.byte_len)
            .read_to_end(&mut bytes)
            .context("read captured journal snapshot")?;
        ensure!(
            bytes.len() == capacity,
            "captured journal snapshot changed while reading"
        );
        ensure!(
            bytes.is_empty() || bytes.ends_with(b"\n"),
            "captured journal snapshot has an unterminated final entry"
        );
        Ok(JournalSnapshot {
            header_version: self.header_version,
            bytes,
        })
    }

    /// Scan the captured file for its first entry above the v1 payload bound
    /// without materializing the full journal image. The caller creates a
    /// separate source for this probe and retains its original source for the
    /// network transfer.
    ///
    /// Returns `(ordinal, encoded_size)` with a zero-based ordinal and size
    /// including the trailing newline.
    pub(crate) fn first_oversized_entry(self) -> Result<Option<(usize, usize)>> {
        let mut reader = self.open()?.take(self.byte_len);
        let mut remaining = self.byte_len;
        let mut buffer = [0_u8; 8192];
        let mut line = Vec::new();
        let mut entry_size = 0_usize;
        let mut ordinal = 0_usize;
        let mut oversized = None;

        while remaining > 0 {
            let requested = usize::try_from(remaining.min(buffer.len() as u64))
                .context("journal snapshot scan length does not fit this target")?;
            let read = reader
                .read(&mut buffer[..requested])
                .context("scan captured journal snapshot")?;
            ensure!(read > 0, "captured journal snapshot changed while scanning");
            remaining -= read as u64;

            for byte in &buffer[..read] {
                line.push(*byte);
                entry_size = entry_size
                    .checked_add(1)
                    .context("journal entry size overflow while scanning")?;
                if *byte == b'\n' {
                    if entry_size > replication::MAX_REPLICATION_PAYLOAD_BYTES {
                        serde_json::from_slice::<JournalEntry>(&line).with_context(|| {
                            format!("oversized journal entry at ordinal {ordinal} is malformed")
                        })?;
                        if oversized.is_none() {
                            oversized = Some((ordinal, entry_size));
                        }
                    }
                    entry_size = 0;
                    ordinal = ordinal
                        .checked_add(1)
                        .context("journal entry ordinal overflow while scanning")?;
                    line.clear();
                }
            }
        }

        ensure!(
            entry_size == 0,
            "captured journal snapshot has an unterminated final entry"
        );
        Ok(oversized)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_trust_basis() -> impl Strategy<Value = TrustBasis> {
        prop_oneof![
            Just(TrustBasis::SignatureVerified),
            Just(TrustBasis::NoTrustList),
            Just(TrustBasis::ServerCompiled),
        ]
    }

    fn arb_ack_mode() -> impl Strategy<Value = JournalAckMode> {
        prop_oneof![
            Just(JournalAckMode::Sync),
            Just(JournalAckMode::Batched),
            Just(JournalAckMode::Async),
        ]
    }

    proptest! {
        #[test]
        fn trust_decision_json_roundtrip(
            basis in arb_trust_basis(),
            publisher in prop::option::of("[0-9a-f]{0,64}"),
        ) {
            let decision = TrustDecision { basis, publisher };
            let encoded = serde_json::to_string(&decision).unwrap();
            let decoded: TrustDecision = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, decision);
        }

        #[test]
        fn journal_ack_mode_json_roundtrip(mode in arb_ack_mode()) {
            let encoded = serde_json::to_string(&mode).unwrap();
            let decoded: JournalAckMode = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, mode);
            prop_assert_eq!(JournalAckMode::default(), JournalAckMode::Sync);
        }

        #[test]
        fn journal_signed_move_roundtrip_and_malformed_rejection(
            world_sequence in any::<u64>(),
            participant_id in any::<u64>(),
            author in prop::array::uniform32(any::<u8>()),
            author_seq in any::<u32>(),
            digest_input in prop::collection::vec(any::<u8>(), 0..64),
            bytes in prop::collection::vec(any::<u8>(), 0..128),
        ) {
            let record = signed::SignedMoveRecord {
                world_sequence,
                participant_id,
                author,
                author_seq,
                event_id: p2panda_core::Hash::digest(&digest_input),
                bytes,
            };
            let journaled = JournalSignedMove::from_record(&record);
            let roundtripped = journaled.to_record().unwrap();
            prop_assert_eq!(roundtripped, record);

            // Odd-length or wrong-length author hex must fail.
            let mut bad_author = journaled.clone();
            bad_author.author = "deadbeef".to_owned();
            prop_assert!(bad_author.to_record().is_err());

            // Non-hex event id must fail.
            let mut bad_event_id = journaled.clone();
            bad_event_id.event_id = "not-a-valid-hash".to_owned();
            prop_assert!(bad_event_id.to_record().is_err());

            // Invalid payload hex must fail.
            let mut bad_bytes = journaled;
            bad_bytes.bytes = "zz".to_owned();
            prop_assert!(bad_bytes.to_record().is_err());
        }

        #[test]
        fn safety_and_block_entries_hash_deterministically_and_require_v25(
            report_id in "[a-z0-9_-]{1,32}",
            reporter in "[0-9a-f]{1,32}",
            subject in "[a-z0-9:/_-]{1,32}",
            doc_bytes in prop::collection::vec(any::<u8>(), 0..256),
            filed_at_ms in any::<u64>(),
            kind in "[a-z_]{1,24}",
            value_bytes in prop::collection::vec(any::<u8>(), 0..256),
            blocked in any::<bool>(),
            at_ms in any::<u64>(),
        ) {
            let report_entry = JournalEntry::safety_report_filed(
                &report_id,
                &reporter,
                &subject,
                &doc_bytes,
                filed_at_ms,
            );
            prop_assert_eq!(
                journal_version_required_by(&report_entry),
                JOURNAL_VERSION_SAFETY_RECORDS
            );
            if let JournalEntry::SafetyReportFiled { report_digest, .. } = &report_entry {
                prop_assert_eq!(report_digest.len(), 64);
                prop_assert!(report_digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            } else {
                prop_assert!(false, "expected SafetyReportFiled variant");
            }

            let block_entry = JournalEntry::block_recorded(&kind, &value_bytes, blocked, at_ms);
            prop_assert_eq!(
                journal_version_required_by(&block_entry),
                JOURNAL_VERSION_SAFETY_RECORDS
            );
            if let JournalEntry::BlockRecorded { value_digest, .. } = &block_entry {
                prop_assert_eq!(value_digest.len(), 64);
                prop_assert!(value_digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            } else {
                prop_assert!(false, "expected BlockRecorded variant");
            }
        }

        #[test]
        fn admin_history_accessors_and_json_roundtrip(complete in any::<bool>()) {
            let history = JournalAdminHistory::new(Vec::new(), complete);
            prop_assert!(history.events().is_empty());
            prop_assert_eq!(history.is_complete(), complete);
            let encoded = serde_json::to_string(&history).unwrap();
            let decoded: JournalAdminHistory = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, history.clone());
            prop_assert!(history.into_events().is_empty());
        }

        #[test]
        fn snapshot_source_roundtrip_and_unterminated_rejection(
            header_version in 1_u32..=MAX_JOURNAL_VERSION,
            lines in prop::collection::vec("[a-z0-9 {}\":,]{1,64}", 0..8),
        ) {
            let mut terminated = Vec::new();
            for line in &lines {
                terminated.extend_from_slice(line.as_bytes());
                terminated.push(b'\n');
            }
            let expected = JournalSnapshot {
                header_version,
                bytes: terminated.clone(),
            };
            let source = JournalSnapshotSource::from_bytes(expected.clone());
            prop_assert_eq!(source.read().unwrap(), expected);

            let scan_source = JournalSnapshotSource::from_bytes(JournalSnapshot {
                header_version,
                bytes: terminated,
            });
            prop_assert_eq!(scan_source.first_oversized_entry().unwrap(), None);

            if !lines.is_empty() {
                let mut unterminated = lines[0].as_bytes().to_vec();
                if unterminated.ends_with(b"\n") {
                    unterminated.pop();
                }
                if !unterminated.is_empty() {
                    let bad_read = JournalSnapshotSource::from_bytes(JournalSnapshot {
                        header_version,
                        bytes: unterminated.clone(),
                    });
                    prop_assert!(bad_read.read().is_err());

                    let bad_scan = JournalSnapshotSource::from_bytes(JournalSnapshot {
                        header_version,
                        bytes: unterminated,
                    });
                    prop_assert!(bad_scan.first_oversized_entry().is_err());
                }
            }
        }
    }

    #[test]
    fn journal_trust_and_signed_move_types_reject_unknown_fields() {
        let decision = TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some("deadbeef".to_owned()),
        };
        let mut decision_val = serde_json::to_value(&decision).unwrap();
        assert_eq!(
            serde_json::from_value::<TrustDecision>(decision_val.clone()).unwrap(),
            decision
        );
        decision_val
            .as_object_mut()
            .unwrap()
            .insert("override_trust".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<TrustDecision>(decision_val).is_err());

        let signed_move = JournalSignedMove {
            world_sequence: 1,
            participant_id: 2,
            author: "00".repeat(32),
            author_seq: 1,
            event_id: "11".repeat(32),
            bytes: "22".repeat(8),
        };
        let mut move_val = serde_json::to_value(&signed_move).unwrap();
        assert_eq!(
            serde_json::from_value::<JournalSignedMove>(move_val.clone()).unwrap(),
            signed_move
        );
        move_val
            .as_object_mut()
            .unwrap()
            .insert("spoofed_author".to_owned(), serde_json::json!("ff"));
        assert!(serde_json::from_value::<JournalSignedMove>(move_val).is_err());

        let history = JournalAdminHistory::new(Vec::new(), true);
        let mut history_val = serde_json::to_value(&history).unwrap();
        assert_eq!(
            serde_json::from_value::<JournalAdminHistory>(history_val.clone()).unwrap(),
            history
        );
        history_val
            .as_object_mut()
            .unwrap()
            .insert("truncated_override".to_owned(), serde_json::json!(false));
        assert!(serde_json::from_value::<JournalAdminHistory>(history_val).is_err());
    }
}
