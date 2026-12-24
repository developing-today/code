//! Closed canonical CBOR wire records for witness-set handover checkpoints and
//! verifiable prefix-pruning tombstones (`IDEA-0655`).

use ed25519_dalek::SigningKey;

use crate::canonical_cbor::{Value, encode_canonical};
use crate::id_shape::DIGEST_BYTES;
use crate::signed_envelope::EnvelopeId;

use super::super::journal::{JournalCheckpointPolicy, JournalId, OpenedJournalCheckpoint};
use super::codec::{
    CborFields, cbor_map, check_bounded_label, check_raw_blake3_id, checkpoint_policy_from_cbor,
    checkpoint_policy_to_cbor, encode_cbor_map, envelope_id_from_bytes, witness_sigs_from_cbor,
    witness_sigs_to_cbor,
};
use super::{
    HANDOVER_ID_DIGEST_DOMAIN, HANDOVER_INCOMING_SIGNING_DOMAIN, HANDOVER_OUTGOING_SIGNING_DOMAIN,
    HandoverError, HandoverId, HandoverWitnessSig, JOURNAL_HANDOVER_WIRE_VERSION,
    MAX_HANDOVER_REASON_BYTES, PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN, PRUNE_TOMBSTONE_SIGNING_DOMAIN,
    PruneTombstoneId, blake3_domain_digest, compute_anchor_digest, policy_digest,
    sign_with_witnesses, validate_checkpoint_policy, verify_quorum_signatures,
};

const HANDOVER_PAYLOAD_KEYS: &[&str] = &[
    "v",
    "journal_id",
    "from_epoch",
    "to_epoch",
    "prev_handover_id",
    "anchor_seq",
    "anchor_entry_id",
    "anchor_chain_acc_hash",
    "anchor_checkpoint_id",
    "prev_policy_digest",
    "next_policy",
    "reason",
];

const HANDOVER_CHECKPOINT_KEYS: &[&str] = &["payload", "prev_epoch_sigs", "next_epoch_sigs"];

const PRUNE_PAYLOAD_KEYS: &[&str] = &[
    "v",
    "journal_id",
    "pruned_through_seq",
    "retained_from_seq",
    "anchor_entry_id",
    "anchor_chain_acc_hash",
    "anchor_checkpoint_digest",
    "anchor_checkpoint_id",
    "witness_epoch",
    "witness_policy_digest",
    "prev_tombstone_id",
    "cold_archive_digest",
    "reason",
];

const PRUNE_TOMBSTONE_KEYS: &[&str] = &["payload", "witness_sigs"];

/// Unsigned payload of a dual-quorum [`WitnessHandoverCheckpoint`].
///
/// Carries zero wall-clock timestamps and binds the witness-set transition
/// `from_epoch -> to_epoch` to a concrete journal anchor `(anchor_seq,
/// anchor_entry_id, anchor_chain_acc_hash)` and both policy commitments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WitnessHandoverPayload {
    /// Wire schema version (must equal [`JOURNAL_HANDOVER_WIRE_VERSION`]).
    pub v: u64,
    /// Genesis `starting_id` of the journal undergoing witness rotation.
    pub journal_id: JournalId,
    /// Outgoing witness-set epoch (`0` for genesis witness policy).
    pub from_epoch: u64,
    /// Incoming witness-set epoch (must strictly equal `from_epoch + 1`).
    pub to_epoch: u64,
    /// Prior handover ID (`None` iff `from_epoch == 0`, `Some` iff `from_epoch > 0`).
    pub prev_handover_id: Option<HandoverId>,
    /// Journal sequence number anchoring this witness handover (`>= 1`).
    pub anchor_seq: u64,
    /// Entry envelope ID committed at `anchor_seq` (`!= journal_id`).
    pub anchor_entry_id: EnvelopeId,
    /// Running `CHAIN_ACC_DOMAIN` accumulator hash through `anchor_entry_id`.
    pub anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Optional `JournalCheckpoint` envelope ID materialized at `anchor_seq`.
    pub anchor_checkpoint_id: Option<EnvelopeId>,
    /// Canonical [`policy_digest`] of the outgoing `from_epoch` policy.
    pub prev_policy_digest: [u8; DIGEST_BYTES],
    /// Incoming `to_epoch` checkpoint/witness quorum policy (`quorum_m >= 1`).
    pub next_policy: JournalCheckpointPolicy,
    /// Bounded non-blank control-free human rationale (`1..=256` UTF-8 bytes).
    pub reason: String,
}

impl WitnessHandoverPayload {
    /// Validate all intrinsic payload invariants (independent of signatures).
    pub fn validate(&self) -> Result<(), HandoverError> {
        if self.v != JOURNAL_HANDOVER_WIRE_VERSION {
            return Err(HandoverError::UnsupportedVersion { found: self.v });
        }
        check_raw_blake3_id(&self.journal_id, "journal_id")?;
        check_raw_blake3_id(&self.anchor_entry_id, "anchor_entry_id")?;
        if let Some(cp_id) = &self.anchor_checkpoint_id {
            check_raw_blake3_id(cp_id, "anchor_checkpoint_id")?;
        }

        let Some(expected_to) = self.from_epoch.checked_add(1) else {
            return Err(HandoverError::InvalidField {
                field: "from_epoch",
                detail: "from_epoch overflowed u64::MAX".to_owned(),
            });
        };
        if self.to_epoch != expected_to {
            return Err(HandoverError::InvalidField {
                field: "to_epoch",
                detail: format!(
                    "to_epoch {} must equal from_epoch + 1 ({expected_to})",
                    self.to_epoch
                ),
            });
        }

        if self.from_epoch == 0 && self.prev_handover_id.is_some() {
            return Err(HandoverError::BrokenHandoverChain {
                epoch: 0,
                detail: "epoch 0 handover must not specify prev_handover_id".to_owned(),
            });
        }
        if self.from_epoch > 0 && self.prev_handover_id.is_none() {
            return Err(HandoverError::BrokenHandoverChain {
                epoch: self.from_epoch,
                detail: "handover from epoch > 0 must specify prev_handover_id".to_owned(),
            });
        }

        if self.anchor_seq == 0 {
            return Err(HandoverError::InvalidField {
                field: "anchor_seq",
                detail: "anchor_seq must be >= 1".to_owned(),
            });
        }
        if self.anchor_entry_id == self.journal_id {
            return Err(HandoverError::InvalidField {
                field: "anchor_entry_id",
                detail: "anchor_entry_id must not equal journal_id".to_owned(),
            });
        }

        validate_checkpoint_policy(&self.next_policy, "next_policy")?;
        if self.next_policy.quorum_m == 0 {
            return Err(HandoverError::InsufficientQuorum {
                required: 1,
                verified: 0,
            });
        }
        check_bounded_label(&self.reason, "reason", MAX_HANDOVER_REASON_BYTES)?;
        Ok(())
    }

    /// Encode this validated payload as a canonical CBOR [`Value`].
    pub(crate) fn to_value(&self) -> Result<Value, HandoverError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.v)),
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            ("from_epoch", Value::UInt(self.from_epoch)),
            ("to_epoch", Value::UInt(self.to_epoch)),
            ("anchor_seq", Value::UInt(self.anchor_seq)),
            (
                "anchor_entry_id",
                Value::Bytes(self.anchor_entry_id.content_id().digest().to_vec()),
            ),
            (
                "anchor_chain_acc_hash",
                Value::Bytes(self.anchor_chain_acc_hash.to_vec()),
            ),
            (
                "prev_policy_digest",
                Value::Bytes(self.prev_policy_digest.to_vec()),
            ),
            ("next_policy", checkpoint_policy_to_cbor(&self.next_policy)),
            ("reason", Value::Text(self.reason.clone())),
        ];
        if let Some(prev_id) = self.prev_handover_id {
            entries.push((
                "prev_handover_id",
                Value::Bytes(prev_id.as_bytes().to_vec()),
            ));
        }
        if let Some(cp_id) = self.anchor_checkpoint_id {
            entries.push((
                "anchor_checkpoint_id",
                Value::Bytes(cp_id.content_id().digest().to_vec()),
            ));
        }
        Ok(cbor_map(entries))
    }

    /// Decode and validate a [`WitnessHandoverPayload`] from a closed CBOR [`Value`].
    pub(crate) fn from_value(value: Value) -> Result<Self, HandoverError> {
        let mut fields = CborFields::from_value(value, HANDOVER_PAYLOAD_KEYS)?;
        let v = fields.req_u64("v")?;
        if v != JOURNAL_HANDOVER_WIRE_VERSION {
            return Err(HandoverError::UnsupportedVersion { found: v });
        }
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let from_epoch = fields.req_u64("from_epoch")?;
        let to_epoch = fields.req_u64("to_epoch")?;
        let prev_handover_id = fields
            .opt_bytes::<DIGEST_BYTES>("prev_handover_id")?
            .map(HandoverId::new);
        let anchor_seq = fields.req_u64("anchor_seq")?;
        let anchor_entry_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("anchor_entry_id")?);
        let anchor_chain_acc_hash = fields.req_bytes::<DIGEST_BYTES>("anchor_chain_acc_hash")?;
        let anchor_checkpoint_id = fields
            .opt_bytes::<DIGEST_BYTES>("anchor_checkpoint_id")?
            .map(envelope_id_from_bytes);
        let prev_policy_digest = fields.req_bytes::<DIGEST_BYTES>("prev_policy_digest")?;
        let next_policy =
            checkpoint_policy_from_cbor(fields.req_value("next_policy")?, "next_policy")?;
        let reason = fields.req_text("reason")?;
        fields.finish()?;

        let payload = Self {
            v,
            journal_id,
            from_epoch,
            to_epoch,
            prev_handover_id,
            anchor_seq,
            anchor_entry_id,
            anchor_chain_acc_hash,
            anchor_checkpoint_id,
            prev_policy_digest,
            next_policy,
            reason,
        };
        payload.validate()?;
        Ok(payload)
    }

    /// Encode this validated payload to canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, HandoverError> {
        encode_canonical(&self.to_value()?).map_err(HandoverError::Cbor)
    }

    /// Strictly decode and validate a [`WitnessHandoverPayload`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, HandoverError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(HandoverError::Cbor)?;
        Self::from_value(value)
    }
}

/// Dual-quorum signed witness-set rotation checkpoint (`IDEA-0655`).
///
/// Both `prev_epoch_sigs` (under [`HANDOVER_OUTGOING_SIGNING_DOMAIN`]) and
/// `next_epoch_sigs` (under [`HANDOVER_INCOMING_SIGNING_DOMAIN`]) must reach
/// their respective witness quorums.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WitnessHandoverCheckpoint {
    /// Handover payload binding epoch transition, anchor, and policies.
    pub payload: WitnessHandoverPayload,
    /// Outgoing (`from_epoch`) witness quorum signatures (sorted ascending by key).
    pub prev_epoch_sigs: Vec<HandoverWitnessSig>,
    /// Incoming (`to_epoch`) witness quorum acknowledgements (sorted ascending by key).
    pub next_epoch_sigs: Vec<HandoverWitnessSig>,
}

impl WitnessHandoverCheckpoint {
    /// Sign a [`WitnessHandoverPayload`] with both outgoing and incoming witness
    /// quorums and immediately self-verify (`#6487`).
    pub fn sign(
        payload: WitnessHandoverPayload,
        outgoing_policy: &JournalCheckpointPolicy,
        outgoing_signers: &[&SigningKey],
        incoming_signers: &[&SigningKey],
    ) -> Result<Self, HandoverError> {
        payload.validate()?;
        let expected_prev_digest = policy_digest(outgoing_policy)?;
        if payload.prev_policy_digest != expected_prev_digest {
            return Err(HandoverError::PolicyDigestMismatch {
                epoch: payload.from_epoch,
            });
        }
        let payload_cbor = payload.to_canonical_cbor()?;
        let prev_epoch_sigs = sign_with_witnesses(
            HANDOVER_OUTGOING_SIGNING_DOMAIN,
            &payload_cbor,
            outgoing_signers,
            "prev_epoch_sigs",
        )?;
        let next_epoch_sigs = sign_with_witnesses(
            HANDOVER_INCOMING_SIGNING_DOMAIN,
            &payload_cbor,
            incoming_signers,
            "next_epoch_sigs",
        )?;
        let checkpoint = Self {
            payload,
            prev_epoch_sigs,
            next_epoch_sigs,
        };
        checkpoint.verify_against_policy(outgoing_policy)?;
        Ok(checkpoint)
    }

    /// Strictly verify this handover checkpoint against `outgoing_policy` and
    /// its own `payload.next_policy`.
    pub fn verify_against_policy(
        &self,
        outgoing_policy: &JournalCheckpointPolicy,
    ) -> Result<(), HandoverError> {
        self.payload.validate()?;
        let expected_prev_digest = policy_digest(outgoing_policy)?;
        if self.payload.prev_policy_digest != expected_prev_digest {
            return Err(HandoverError::PolicyDigestMismatch {
                epoch: self.payload.from_epoch,
            });
        }
        let payload_cbor = self.payload.to_canonical_cbor()?;
        let _outgoing_verified = verify_quorum_signatures(
            outgoing_policy,
            HANDOVER_OUTGOING_SIGNING_DOMAIN,
            &payload_cbor,
            &self.prev_epoch_sigs,
            "prev_epoch_sigs",
        )?;
        let _incoming_verified = verify_quorum_signatures(
            &self.payload.next_policy,
            HANDOVER_INCOMING_SIGNING_DOMAIN,
            &payload_cbor,
            &self.next_epoch_sigs,
            "next_epoch_sigs",
        )?;
        Ok(())
    }

    /// Encode this handover checkpoint as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, HandoverError> {
        let payload_val = self.payload.to_value()?;
        let prev_val = witness_sigs_to_cbor(&self.prev_epoch_sigs, "prev_epoch_sigs")?;
        let next_val = witness_sigs_to_cbor(&self.next_epoch_sigs, "next_epoch_sigs")?;
        encode_cbor_map(vec![
            ("payload", payload_val),
            ("prev_epoch_sigs", prev_val),
            ("next_epoch_sigs", next_val),
        ])
    }

    /// Strictly decode a [`WitnessHandoverCheckpoint`] from closed canonical CBOR bytes.
    ///
    /// Structural validation runs on decode; callers must still call
    /// [`Self::verify_against_policy`] or [`super::verify_handover_chain`] before trusting.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, HandoverError> {
        let mut fields = CborFields::decode_closed(bytes, HANDOVER_CHECKPOINT_KEYS)?;
        let payload = WitnessHandoverPayload::from_value(fields.req_value("payload")?)?;
        let prev_epoch_sigs =
            witness_sigs_from_cbor(fields.req_array("prev_epoch_sigs")?, "prev_epoch_sigs")?;
        let next_epoch_sigs =
            witness_sigs_from_cbor(fields.req_array("next_epoch_sigs")?, "next_epoch_sigs")?;
        fields.finish()?;
        Ok(Self {
            payload,
            prev_epoch_sigs,
            next_epoch_sigs,
        })
    }

    /// Compute the deterministic [`HandoverId`] over the canonical CBOR bytes.
    pub fn handover_id(&self) -> Result<HandoverId, HandoverError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(HandoverId::new(blake3_domain_digest(
            HANDOVER_ID_DIGEST_DOMAIN,
            &cbor,
        )))
    }
}

/// Unsigned payload of a verifiable [`PrefixPruneTombstone`].
///
/// Records the exact pruned boundary (`1..=pruned_through_seq`), the first
/// retained sequence (`retained_from_seq == pruned_through_seq + 1`), the
/// anchor entry and `chain_acc_hash`, the checkpoint attestation digest, and
/// the authorizing witness epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixPrunePayload {
    /// Wire schema version (must equal [`JOURNAL_HANDOVER_WIRE_VERSION`]).
    pub v: u64,
    /// Genesis `starting_id` of the compacted journal.
    pub journal_id: JournalId,
    /// Last raw sequence number physically pruned (`>= 1`, `< u64::MAX`).
    pub pruned_through_seq: u64,
    /// First retained suffix sequence number (must equal `pruned_through_seq + 1`).
    pub retained_from_seq: u64,
    /// Entry envelope ID at `pruned_through_seq` (`!= journal_id`).
    pub anchor_entry_id: EnvelopeId,
    /// Running `CHAIN_ACC_DOMAIN` accumulator hash through `anchor_entry_id`.
    pub anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    /// Non-zero digest binding the anchor checkpoint (`cp.checkpoint.attestation_digest()`
    /// or [`compute_anchor_digest`]).
    pub anchor_checkpoint_digest: [u8; DIGEST_BYTES],
    /// Optional `JournalCheckpoint` envelope ID materialized at `pruned_through_seq`.
    pub anchor_checkpoint_id: Option<EnvelopeId>,
    /// Witness epoch whose quorum authorized this prune tombstone.
    pub witness_epoch: u64,
    /// Canonical [`policy_digest`] of the authorizing witness epoch policy.
    pub witness_policy_digest: [u8; DIGEST_BYTES],
    /// Optional prior prune tombstone ID for monotonic incremental compaction chains.
    pub prev_tombstone_id: Option<PruneTombstoneId>,
    /// Optional content digest of a cold-tier archive containing the pruned prefix (`IDEA-0633`).
    pub cold_archive_digest: Option<[u8; DIGEST_BYTES]>,
    /// Bounded non-blank control-free human rationale (`1..=256` UTF-8 bytes).
    pub reason: String,
}

impl PrefixPrunePayload {
    /// Build a [`PrefixPrunePayload`] bound verbatim to an [`OpenedJournalCheckpoint`].
    pub fn from_checkpoint(
        checkpoint: &OpenedJournalCheckpoint,
        witness_epoch: u64,
        policy: &JournalCheckpointPolicy,
        prev_tombstone_id: Option<PruneTombstoneId>,
        cold_archive_digest: Option<[u8; DIGEST_BYTES]>,
        reason: impl Into<String>,
    ) -> Result<Self, HandoverError> {
        let pruned_through_seq = checkpoint.checkpoint.checkpoint_seq;
        let retained_from_seq =
            pruned_through_seq
                .checked_add(1)
                .ok_or(HandoverError::InvalidPruneBoundary {
                    pruned_through_seq,
                    retained_from_seq: pruned_through_seq,
                })?;
        let witness_policy_digest = policy_digest(policy)?;
        let payload = Self {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: checkpoint.checkpoint.journal_id,
            pruned_through_seq,
            retained_from_seq,
            anchor_entry_id: checkpoint.checkpoint.entry_id,
            anchor_chain_acc_hash: checkpoint.checkpoint.chain_acc_hash,
            anchor_checkpoint_digest: checkpoint.checkpoint.attestation_digest(),
            anchor_checkpoint_id: Some(checkpoint.id),
            witness_epoch,
            witness_policy_digest,
            prev_tombstone_id,
            cold_archive_digest,
            reason: reason.into(),
        };
        payload.validate()?;
        Ok(payload)
    }

    /// Build a [`PrefixPrunePayload`] anchored directly at `(anchor_seq, anchor_entry_id,
    /// anchor_chain_acc_hash)` using [`compute_anchor_digest`] when no standalone
    /// `JournalCheckpoint` envelope is materialized.
    pub fn from_anchor(
        journal_id: JournalId,
        pruned_through_seq: u64,
        anchor_entry_id: EnvelopeId,
        anchor_chain_acc_hash: [u8; DIGEST_BYTES],
        witness_epoch: u64,
        policy: &JournalCheckpointPolicy,
        prev_tombstone_id: Option<PruneTombstoneId>,
        cold_archive_digest: Option<[u8; DIGEST_BYTES]>,
        reason: impl Into<String>,
    ) -> Result<Self, HandoverError> {
        let retained_from_seq =
            pruned_through_seq
                .checked_add(1)
                .ok_or(HandoverError::InvalidPruneBoundary {
                    pruned_through_seq,
                    retained_from_seq: pruned_through_seq,
                })?;
        let anchor_checkpoint_digest = compute_anchor_digest(
            &journal_id,
            pruned_through_seq,
            &anchor_entry_id,
            &anchor_chain_acc_hash,
        )?;
        let witness_policy_digest = policy_digest(policy)?;
        let payload = Self {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id,
            pruned_through_seq,
            retained_from_seq,
            anchor_entry_id,
            anchor_chain_acc_hash,
            anchor_checkpoint_digest,
            anchor_checkpoint_id: None,
            witness_epoch,
            witness_policy_digest,
            prev_tombstone_id,
            cold_archive_digest,
            reason: reason.into(),
        };
        payload.validate()?;
        Ok(payload)
    }

    /// Validate all intrinsic prune payload invariants.
    pub fn validate(&self) -> Result<(), HandoverError> {
        if self.v != JOURNAL_HANDOVER_WIRE_VERSION {
            return Err(HandoverError::UnsupportedVersion { found: self.v });
        }
        check_raw_blake3_id(&self.journal_id, "journal_id")?;
        check_raw_blake3_id(&self.anchor_entry_id, "anchor_entry_id")?;
        if let Some(cp_id) = &self.anchor_checkpoint_id {
            check_raw_blake3_id(cp_id, "anchor_checkpoint_id")?;
        }
        if self.pruned_through_seq == 0 {
            return Err(HandoverError::InvalidPruneBoundary {
                pruned_through_seq: self.pruned_through_seq,
                retained_from_seq: self.retained_from_seq,
            });
        }
        let Some(expected_retained) = self.pruned_through_seq.checked_add(1) else {
            return Err(HandoverError::InvalidPruneBoundary {
                pruned_through_seq: self.pruned_through_seq,
                retained_from_seq: self.retained_from_seq,
            });
        };
        if self.retained_from_seq != expected_retained {
            return Err(HandoverError::InvalidPruneBoundary {
                pruned_through_seq: self.pruned_through_seq,
                retained_from_seq: self.retained_from_seq,
            });
        }
        if self.anchor_entry_id == self.journal_id {
            return Err(HandoverError::InvalidField {
                field: "anchor_entry_id",
                detail: "anchor_entry_id must not equal journal_id".to_owned(),
            });
        }
        if self.anchor_checkpoint_digest == [0u8; DIGEST_BYTES] {
            return Err(HandoverError::InvalidField {
                field: "anchor_checkpoint_digest",
                detail: "anchor_checkpoint_digest must be non-zero".to_owned(),
            });
        }
        check_bounded_label(&self.reason, "reason", MAX_HANDOVER_REASON_BYTES)?;
        Ok(())
    }

    pub(crate) fn to_value(&self) -> Result<Value, HandoverError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.v)),
            (
                "journal_id",
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            ("pruned_through_seq", Value::UInt(self.pruned_through_seq)),
            ("retained_from_seq", Value::UInt(self.retained_from_seq)),
            (
                "anchor_entry_id",
                Value::Bytes(self.anchor_entry_id.content_id().digest().to_vec()),
            ),
            (
                "anchor_chain_acc_hash",
                Value::Bytes(self.anchor_chain_acc_hash.to_vec()),
            ),
            (
                "anchor_checkpoint_digest",
                Value::Bytes(self.anchor_checkpoint_digest.to_vec()),
            ),
            ("witness_epoch", Value::UInt(self.witness_epoch)),
            (
                "witness_policy_digest",
                Value::Bytes(self.witness_policy_digest.to_vec()),
            ),
            ("reason", Value::Text(self.reason.clone())),
        ];
        if let Some(cp_id) = self.anchor_checkpoint_id {
            entries.push((
                "anchor_checkpoint_id",
                Value::Bytes(cp_id.content_id().digest().to_vec()),
            ));
        }
        if let Some(prev_id) = self.prev_tombstone_id {
            entries.push((
                "prev_tombstone_id",
                Value::Bytes(prev_id.as_bytes().to_vec()),
            ));
        }
        if let Some(cold) = self.cold_archive_digest {
            entries.push(("cold_archive_digest", Value::Bytes(cold.to_vec())));
        }
        Ok(cbor_map(entries))
    }

    pub(crate) fn from_value(value: Value) -> Result<Self, HandoverError> {
        let mut fields = CborFields::from_value(value, PRUNE_PAYLOAD_KEYS)?;
        let v = fields.req_u64("v")?;
        if v != JOURNAL_HANDOVER_WIRE_VERSION {
            return Err(HandoverError::UnsupportedVersion { found: v });
        }
        let journal_id = envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("journal_id")?);
        let pruned_through_seq = fields.req_u64("pruned_through_seq")?;
        let retained_from_seq = fields.req_u64("retained_from_seq")?;
        let anchor_entry_id =
            envelope_id_from_bytes(fields.req_bytes::<DIGEST_BYTES>("anchor_entry_id")?);
        let anchor_chain_acc_hash = fields.req_bytes::<DIGEST_BYTES>("anchor_chain_acc_hash")?;
        let anchor_checkpoint_digest =
            fields.req_bytes::<DIGEST_BYTES>("anchor_checkpoint_digest")?;
        let anchor_checkpoint_id = fields
            .opt_bytes::<DIGEST_BYTES>("anchor_checkpoint_id")?
            .map(envelope_id_from_bytes);
        let witness_epoch = fields.req_u64("witness_epoch")?;
        let witness_policy_digest = fields.req_bytes::<DIGEST_BYTES>("witness_policy_digest")?;
        let prev_tombstone_id = fields
            .opt_bytes::<DIGEST_BYTES>("prev_tombstone_id")?
            .map(PruneTombstoneId::new);
        let cold_archive_digest = fields.opt_bytes::<DIGEST_BYTES>("cold_archive_digest")?;
        let reason = fields.req_text("reason")?;
        fields.finish()?;

        let payload = Self {
            v,
            journal_id,
            pruned_through_seq,
            retained_from_seq,
            anchor_entry_id,
            anchor_chain_acc_hash,
            anchor_checkpoint_digest,
            anchor_checkpoint_id,
            witness_epoch,
            witness_policy_digest,
            prev_tombstone_id,
            cold_archive_digest,
            reason,
        };
        payload.validate()?;
        Ok(payload)
    }

    /// Encode this validated prune payload to canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, HandoverError> {
        encode_canonical(&self.to_value()?).map_err(HandoverError::Cbor)
    }

    /// Strictly decode and validate a [`PrefixPrunePayload`] from canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, HandoverError> {
        let value = crate::canonical_cbor::decode_canonical(bytes).map_err(HandoverError::Cbor)?;
        Self::from_value(value)
    }
}

/// Quorum-signed tombstone certifying verifiable pruning of raw journal entries
/// `1..=pruned_through_seq` (`IDEA-0655`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixPruneTombstone {
    /// Prune payload committing the boundary, anchor, and witness epoch.
    pub payload: PrefixPrunePayload,
    /// Witness quorum signatures over [`PRUNE_TOMBSTONE_SIGNING_DOMAIN`] (sorted ascending by key).
    pub witness_sigs: Vec<HandoverWitnessSig>,
}

impl PrefixPruneTombstone {
    /// Sign a [`PrefixPrunePayload`] under `witness_epoch` and `policy` and
    /// immediately self-verify (`#6487`).
    pub fn sign(
        payload: PrefixPrunePayload,
        witness_epoch: u64,
        policy: &JournalCheckpointPolicy,
        signers: &[&SigningKey],
    ) -> Result<Self, HandoverError> {
        payload.validate()?;
        if payload.witness_epoch != witness_epoch {
            return Err(HandoverError::InvalidField {
                field: "witness_epoch",
                detail: format!(
                    "payload witness_epoch {} does not match signing epoch {witness_epoch}",
                    payload.witness_epoch
                ),
            });
        }
        let expected_policy_digest = policy_digest(policy)?;
        if payload.witness_policy_digest != expected_policy_digest {
            return Err(HandoverError::PolicyDigestMismatch {
                epoch: witness_epoch,
            });
        }
        let payload_cbor = payload.to_canonical_cbor()?;
        let witness_sigs = sign_with_witnesses(
            PRUNE_TOMBSTONE_SIGNING_DOMAIN,
            &payload_cbor,
            signers,
            "witness_sigs",
        )?;
        let tombstone = Self {
            payload,
            witness_sigs,
        };
        tombstone.verify_against_policy(witness_epoch, policy)?;
        Ok(tombstone)
    }

    /// Strictly verify this prune tombstone against `expected_epoch` and `policy`.
    pub fn verify_against_policy(
        &self,
        expected_epoch: u64,
        policy: &JournalCheckpointPolicy,
    ) -> Result<(), HandoverError> {
        self.payload.validate()?;
        if self.payload.witness_epoch != expected_epoch {
            return Err(HandoverError::InvalidField {
                field: "witness_epoch",
                detail: format!(
                    "tombstone witness_epoch {} does not match expected epoch {expected_epoch}",
                    self.payload.witness_epoch
                ),
            });
        }
        let expected_policy_digest = policy_digest(policy)?;
        if self.payload.witness_policy_digest != expected_policy_digest {
            return Err(HandoverError::PolicyDigestMismatch {
                epoch: expected_epoch,
            });
        }
        let payload_cbor = self.payload.to_canonical_cbor()?;
        let _verified = verify_quorum_signatures(
            policy,
            PRUNE_TOMBSTONE_SIGNING_DOMAIN,
            &payload_cbor,
            &self.witness_sigs,
            "witness_sigs",
        )?;
        Ok(())
    }

    /// Encode this prune tombstone to closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, HandoverError> {
        let payload_val = self.payload.to_value()?;
        let sigs_val = witness_sigs_to_cbor(&self.witness_sigs, "witness_sigs")?;
        encode_cbor_map(vec![("payload", payload_val), ("witness_sigs", sigs_val)])
    }

    /// Strictly decode a [`PrefixPruneTombstone`] from closed canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, HandoverError> {
        let mut fields = CborFields::decode_closed(bytes, PRUNE_TOMBSTONE_KEYS)?;
        let payload = PrefixPrunePayload::from_value(fields.req_value("payload")?)?;
        let witness_sigs =
            witness_sigs_from_cbor(fields.req_array("witness_sigs")?, "witness_sigs")?;
        fields.finish()?;
        Ok(Self {
            payload,
            witness_sigs,
        })
    }

    /// Compute the deterministic [`PruneTombstoneId`] over the canonical CBOR bytes.
    pub fn tombstone_id(&self) -> Result<PruneTombstoneId, HandoverError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(PruneTombstoneId::new(blake3_domain_digest(
            PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN,
            &cbor,
        )))
    }
}
