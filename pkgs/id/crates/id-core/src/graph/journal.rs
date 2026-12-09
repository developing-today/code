//! Graph-native app journal contract (`id.journal/v1`, `IDEA-0449`).
//!
//! Replaces ad-hoc JSON/JSONL app logs with content-addressed, signed canonical
//! CBOR graph records (`JournalGenesis`, `JournalEntry`, `JournalCheckpoint`)
//! governed by a four-layer predecessor-claim forgery defense:
//!
//! 1. **Canonical strict Ed25519 signatures** via [`Envelope::verify`] (`verify_strict`).
//! 2. **Writer-set capability filtering:** unauthorized entries in an
//!    accept-all store are deterministically invisible to the journal fold.
//! 3. **Hash-chaining + equivocation freeze:** two distinct valid entries by the
//!    same authorized writer at the same `seq` produce a deterministic
//!    [`JournalForkProof`] (`entry_a < entry_b`) and freeze the applied prefix
//!    cleanly at the fork point ([`JournalStatus::Forked`]) — never silent LWW.
//!    Under [`JournalMode::CausalDag`], distinct authorized writers sharing
//!    predecessors form valid concurrent branches ordered deterministically by
//!    `(causal_depth, BLAKE3(EnvelopeId))`.
//! 4. **Chained checkpoints + rollback monotonicity pin:** rejects cross-journal
//!    checkpoint splicing, broken `prev_checkpoint_id` chains, insufficient
//!    witness quorum, and hub rollbacks below a node's locally pinned
//!    [`JournalHighWater`].
//!
//! Signing follows `#6487` (*sign only what receipt would accept*).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use thiserror::Error;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{
    Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

pub use super::journal_batch::{
    BatchVerifyFailure, BatchVerifyFailureKind, DEFAULT_ED25519_BATCH_SIZE, Ed25519BatchItem,
    MAX_ED25519_BATCH_SIZE, MIN_ED25519_BATCH_SIZE, open_checkpoints_batch,
    open_checkpoints_batch_with_chunk_size, open_entries_batch, open_entries_batch_with_chunk_size,
    validate_ed25519_public_key, verify_checkpoint_attestations_batch, verify_ed25519_batch,
    verify_ed25519_batch_with_chunk_size,
};

/// Canonical CBOR schema string for [`JournalGenesis`].
pub const JOURNAL_GENESIS_SCHEMA: &str = "id.journal.genesis/v1";

/// Canonical CBOR schema string for [`JournalEntry`].
pub const JOURNAL_ENTRY_SCHEMA: &str = "id.journal.entry/v1";

/// Canonical CBOR schema string for [`JournalCheckpoint`].
pub const JOURNAL_CHECKPOINT_SCHEMA: &str = "id.journal.checkpoint/v1";

/// Signing domain for [`JournalGenesis`] envelopes.
pub const JOURNAL_GENESIS_DOMAIN: &str = "id/journal-genesis";

/// Signing domain for [`JournalEntry`] envelopes.
pub const JOURNAL_ENTRY_DOMAIN: &str = "id/journal-entry";

/// Signing domain for [`JournalCheckpoint`] envelopes.
pub const JOURNAL_CHECKPOINT_DOMAIN: &str = "id/journal-checkpoint";

/// Maximum size of an inline canonical CBOR journal entry payload (`48 KiB`).
pub const MAX_INLINE_PAYLOAD_BYTES: usize = 48 * 1024;

/// Maximum number of causal parents (`prev`) in one [`JournalEntry`].
pub const MAX_CAUSAL_PARENTS: usize = 32;

/// Maximum number of authorized writer keys in a [`WriterSetSpec`].
pub const MAX_WRITER_SET_SIZE: usize = 256;

/// Maximum number of witness attestations in one [`JournalCheckpoint`].
pub const MAX_WITNESS_SIGS: usize = 64;

/// Domain-separation prefix for the running journal chain accumulator hash.
pub const CHAIN_ACC_DOMAIN: &[u8] = b"id/journal-chain-acc/v1\0";

/// Domain-separation prefix for witness checkpoint attestations.
const WITNESS_ATTESTATION_DOMAIN: &[u8] = b"id/journal-witness/v1\0";

/// Stable identifier of a journal — equal to its [`JournalGenesis`] envelope ID.
pub type JournalId = EnvelopeId;

/// Logical scope bound into a [`JournalGenesis`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JournalScope {
    /// Scoped to a specific world run.
    WorldRun {
        /// World identifier.
        world_id: String,
        /// Run identifier.
        run_id: String,
    },
    /// Scoped to a user account + app.
    User {
        /// Account identifier.
        account_id: String,
        /// App identifier.
        app_id: String,
    },
    /// Scoped to one interactive session.
    Session {
        /// Session identifier.
        session_id: String,
    },
    /// Scoped to a `(world, user, session)` triple.
    Composite {
        /// World identifier.
        world_id: String,
        /// User identifier.
        user_id: String,
        /// Session identifier.
        session_id: String,
    },
}

impl JournalScope {
    fn validate(&self) -> Result<(), JournalError> {
        match self {
            Self::WorldRun { world_id, run_id } => {
                check_non_empty_scope(world_id, "scope.world_id")?;
                check_non_empty_scope(run_id, "scope.run_id")
            }
            Self::User { account_id, app_id } => {
                check_non_empty_scope(account_id, "scope.account_id")?;
                check_non_empty_scope(app_id, "scope.app_id")
            }
            Self::Session { session_id } => check_non_empty_scope(session_id, "scope.session_id"),
            Self::Composite {
                world_id,
                user_id,
                session_id,
            } => {
                check_non_empty_scope(world_id, "scope.world_id")?;
                check_non_empty_scope(user_id, "scope.user_id")?;
                check_non_empty_scope(session_id, "scope.session_id")
            }
        }
    }

    fn to_cbor(&self) -> Value {
        match self {
            Self::WorldRun { world_id, run_id } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("world_run".to_owned()),
                ),
                (
                    Value::Text("world_id".to_owned()),
                    Value::Text(world_id.clone()),
                ),
                (
                    Value::Text("run_id".to_owned()),
                    Value::Text(run_id.clone()),
                ),
            ]),
            Self::User { account_id, app_id } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("user".to_owned()),
                ),
                (
                    Value::Text("account_id".to_owned()),
                    Value::Text(account_id.clone()),
                ),
                (
                    Value::Text("app_id".to_owned()),
                    Value::Text(app_id.clone()),
                ),
            ]),
            Self::Session { session_id } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("session".to_owned()),
                ),
                (
                    Value::Text("session_id".to_owned()),
                    Value::Text(session_id.clone()),
                ),
            ]),
            Self::Composite {
                world_id,
                user_id,
                session_id,
            } => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("composite".to_owned()),
                ),
                (
                    Value::Text("world_id".to_owned()),
                    Value::Text(world_id.clone()),
                ),
                (
                    Value::Text("user_id".to_owned()),
                    Value::Text(user_id.clone()),
                ),
                (
                    Value::Text("session_id".to_owned()),
                    Value::Text(session_id.clone()),
                ),
            ]),
        }
    }

    fn from_cbor(value: &Value) -> Result<Self, JournalError> {
        let map = expect_map(value, "scope")?;
        let kind = get_req_text(map, "kind")?;
        let scope = match kind {
            "world_run" => {
                check_allowed_keys(map, &["kind", "world_id", "run_id"], "scope")?;
                Self::WorldRun {
                    world_id: get_req_text(map, "world_id")?.to_owned(),
                    run_id: get_req_text(map, "run_id")?.to_owned(),
                }
            }
            "user" => {
                check_allowed_keys(map, &["kind", "account_id", "app_id"], "scope")?;
                Self::User {
                    account_id: get_req_text(map, "account_id")?.to_owned(),
                    app_id: get_req_text(map, "app_id")?.to_owned(),
                }
            }
            "session" => {
                check_allowed_keys(map, &["kind", "session_id"], "scope")?;
                Self::Session {
                    session_id: get_req_text(map, "session_id")?.to_owned(),
                }
            }
            "composite" => {
                check_allowed_keys(map, &["kind", "world_id", "user_id", "session_id"], "scope")?;
                Self::Composite {
                    world_id: get_req_text(map, "world_id")?.to_owned(),
                    user_id: get_req_text(map, "user_id")?.to_owned(),
                    session_id: get_req_text(map, "session_id")?.to_owned(),
                }
            }
            other => {
                return Err(JournalError::InvalidField {
                    field: "scope.kind",
                    detail: format!("unknown journal scope `{other}`"),
                });
            }
        };
        scope.validate()?;
        Ok(scope)
    }
}

/// Ordering topology enforced for a journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JournalMode {
    /// Strictly linear single-writer chain (`prev.len() == 1`, global `seq`).
    StrictChain,
    /// Multi-writer causal DAG (`1..=32` unique `prev` tips, per-author `seq`).
    CausalDag,
}

impl JournalMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::StrictChain => "strict_chain",
            Self::CausalDag => "causal_dag",
        }
    }

    fn parse(s: &str) -> Result<Self, JournalError> {
        match s {
            "strict_chain" => Ok(Self::StrictChain),
            "causal_dag" => Ok(Self::CausalDag),
            other => Err(JournalError::InvalidField {
                field: "mode",
                detail: format!("unknown journal mode `{other}`"),
            }),
        }
    }
}

/// Authorized writer-key set at an explicit capability epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterSetSpec {
    /// Monotonic writer-set epoch (starts at `0`).
    pub epoch: u64,
    /// Authorized Ed25519 public keys.
    pub writers: BTreeSet<[u8; 32]>,
}

impl WriterSetSpec {
    /// Validate writer-set bounds, Ed25519 key validity, and mode constraints.
    pub fn validate(&self, mode: JournalMode) -> Result<(), JournalError> {
        if self.writers.is_empty() {
            return Err(JournalError::InvalidField {
                field: "writer_set.writers",
                detail: "writer set must contain at least one key".to_owned(),
            });
        }
        if self.writers.len() > MAX_WRITER_SET_SIZE {
            return Err(JournalError::InvalidField {
                field: "writer_set.writers",
                detail: format!(
                    "writer set size {} exceeds maximum {MAX_WRITER_SET_SIZE}",
                    self.writers.len()
                ),
            });
        }
        if mode == JournalMode::StrictChain && self.writers.len() != 1 {
            return Err(JournalError::InvalidField {
                field: "writer_set.writers",
                detail: "StrictChain genesis requires exactly one authorized writer".to_owned(),
            });
        }
        for key in &self.writers {
            validate_ed25519_public_key(key, "writer_set.writers")?;
        }
        Ok(())
    }

    /// True iff `key` is authorized to write entries in this writer set.
    #[must_use]
    pub fn contains(&self, key: &[u8; 32]) -> bool {
        self.writers.contains(key)
    }

    fn to_cbor(&self) -> Value {
        Value::Map(vec![
            (Value::Text("epoch".to_owned()), Value::UInt(self.epoch)),
            (
                Value::Text("writers".to_owned()),
                Value::Array(
                    self.writers
                        .iter()
                        .map(|k| Value::Bytes(k.to_vec()))
                        .collect(),
                ),
            ),
        ])
    }

    fn from_cbor(value: &Value) -> Result<Self, JournalError> {
        let map = expect_map(value, "initial_writer_set")?;
        check_allowed_keys(map, &["epoch", "writers"], "initial_writer_set")?;
        let epoch = get_req_u64(map, "epoch")?;
        let arr = get_req_array(map, "writers")?;
        let mut writers = BTreeSet::new();
        for item in arr {
            let key = expect_bytes_32(item, "writer_set.writers")?;
            if !writers.insert(key) {
                return Err(JournalError::InvalidField {
                    field: "writer_set.writers",
                    detail: "duplicate writer key".to_owned(),
                });
            }
        }
        Ok(Self { epoch, writers })
    }
}

/// Checkpoint cadence and witness quorum policy bound into [`JournalGenesis`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalCheckpointPolicy {
    /// Target maximum entries between checkpoints (`>= 1`).
    pub max_entries: u64,
    /// Minimum distinct witness signatures required for [`CheckpointTrustPolicy::TrustedQuorum`].
    pub quorum_m: u16,
    /// Authorized witness Ed25519 public keys.
    pub witness_keys: BTreeSet<[u8; 32]>,
}

impl JournalCheckpointPolicy {
    /// Validate cadence, witness key set, and quorum feasibility.
    pub fn validate(&self) -> Result<(), JournalError> {
        if self.max_entries == 0 {
            return Err(JournalError::InvalidField {
                field: "checkpoint_policy.max_entries",
                detail: "max_entries must be >= 1".to_owned(),
            });
        }
        if self.witness_keys.len() > MAX_WITNESS_SIGS {
            return Err(JournalError::InvalidField {
                field: "checkpoint_policy.witness_keys",
                detail: format!(
                    "witness key count {} exceeds maximum {MAX_WITNESS_SIGS}",
                    self.witness_keys.len()
                ),
            });
        }
        if usize::from(self.quorum_m) > self.witness_keys.len() {
            return Err(JournalError::InvalidField {
                field: "checkpoint_policy.quorum_m",
                detail: format!(
                    "quorum_m {} exceeds witness count {}",
                    self.quorum_m,
                    self.witness_keys.len()
                ),
            });
        }
        for key in &self.witness_keys {
            validate_ed25519_public_key(key, "checkpoint_policy.witness_keys")?;
        }
        Ok(())
    }

    fn to_cbor(&self) -> Value {
        Value::Map(vec![
            (
                Value::Text("max_entries".to_owned()),
                Value::UInt(self.max_entries),
            ),
            (
                Value::Text("quorum_m".to_owned()),
                Value::UInt(u64::from(self.quorum_m)),
            ),
            (
                Value::Text("witness_keys".to_owned()),
                Value::Array(
                    self.witness_keys
                        .iter()
                        .map(|k| Value::Bytes(k.to_vec()))
                        .collect(),
                ),
            ),
        ])
    }

    fn from_cbor(value: &Value) -> Result<Self, JournalError> {
        let map = expect_map(value, "checkpoint_policy")?;
        check_allowed_keys(
            map,
            &["max_entries", "quorum_m", "witness_keys"],
            "checkpoint_policy",
        )?;
        let max_entries = get_req_u64(map, "max_entries")?;
        let quorum_u64 = get_req_u64(map, "quorum_m")?;
        let quorum_m = u16::try_from(quorum_u64).map_err(|_err| JournalError::InvalidField {
            field: "checkpoint_policy.quorum_m",
            detail: "quorum_m out of u16 range".to_owned(),
        })?;
        let arr = get_req_array(map, "witness_keys")?;
        let mut witness_keys = BTreeSet::new();
        for item in arr {
            let key = expect_bytes_32(item, "checkpoint_policy.witness_keys")?;
            if !witness_keys.insert(key) {
                return Err(JournalError::InvalidField {
                    field: "checkpoint_policy.witness_keys",
                    detail: "duplicate witness key".to_owned(),
                });
            }
        }
        Ok(Self {
            max_entries,
            quorum_m,
            witness_keys,
        })
    }
}

/// Entry payload: bounded canonical CBOR inline bytes or a `BlobObjectV1` reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalPayload {
    /// Inline canonical CBOR bytes (`<= MAX_INLINE_PAYLOAD_BYTES`, strictly canonical).
    InlineCbor(Vec<u8>),
    /// Reference to an `id.blob/v1` [`EnvelopeId`] for payloads exceeding inline bounds.
    BlobRef(EnvelopeId),
}

impl JournalPayload {
    /// Validate payload size and canonical CBOR well-formedness.
    pub fn validate(&self) -> Result<(), JournalError> {
        match self {
            Self::InlineCbor(bytes) => {
                if bytes.len() > MAX_INLINE_PAYLOAD_BYTES {
                    return Err(JournalError::PayloadTooLarge {
                        len: bytes.len(),
                        max: MAX_INLINE_PAYLOAD_BYTES,
                    });
                }
                let _ = decode_canonical(bytes)?;
            }
            Self::BlobRef(id) => {
                if id.content_id().profile() != HashProfile::RawBlake3_256 {
                    return Err(JournalError::InvalidField {
                        field: "payload.blob_ref",
                        detail: "blob_ref must use raw-blake3-256 profile".to_owned(),
                    });
                }
            }
        }
        Ok(())
    }

    fn to_cbor(&self) -> Value {
        match self {
            Self::InlineCbor(bytes) => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("inline_cbor".to_owned()),
                ),
                (Value::Text("bytes".to_owned()), Value::Bytes(bytes.clone())),
            ]),
            Self::BlobRef(id) => Value::Map(vec![
                (
                    Value::Text("kind".to_owned()),
                    Value::Text("blob_ref".to_owned()),
                ),
                (
                    Value::Text("envelope_id".to_owned()),
                    Value::Bytes(id.content_id().digest().to_vec()),
                ),
            ]),
        }
    }

    fn from_cbor(value: &Value) -> Result<Self, JournalError> {
        let map = expect_map(value, "payload")?;
        let kind = get_req_text(map, "kind")?;
        let payload = match kind {
            "inline_cbor" => {
                check_allowed_keys(map, &["kind", "bytes"], "payload")?;
                let bytes = match find_field(map, "bytes") {
                    Some(Value::Bytes(b)) => b.clone(),
                    _ => {
                        return Err(JournalError::InvalidField {
                            field: "payload.bytes",
                            detail: "expected CBOR byte string".to_owned(),
                        });
                    }
                };
                Self::InlineCbor(bytes)
            }
            "blob_ref" => {
                check_allowed_keys(map, &["kind", "envelope_id"], "payload")?;
                let digest = get_req_bytes_32(map, "envelope_id")?;
                Self::BlobRef(EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    digest,
                )))
            }
            other => {
                return Err(JournalError::InvalidField {
                    field: "payload.kind",
                    detail: format!("unknown payload kind `{other}`"),
                });
            }
        };
        payload.validate()?;
        Ok(payload)
    }
}

/// Genesis record (`id.journal.genesis/v1`) defining a journal's identity,
/// scope, mode, writer set, and checkpoint policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalGenesis {
    /// Scope bound into this journal.
    pub scope: JournalScope,
    /// Ordering mode (`StrictChain` or `CausalDag`).
    pub mode: JournalMode,
    /// Content hash of the app/world module producing entries.
    pub app_module_hash: ContentId,
    /// Initial authorized writer set.
    pub initial_writer_set: WriterSetSpec,
    /// Checkpoint cadence and witness quorum policy.
    pub checkpoint_policy: JournalCheckpointPolicy,
}

impl JournalGenesis {
    /// Validate all genesis invariants.
    pub fn validate(&self) -> Result<(), JournalError> {
        self.scope.validate()?;
        if self.app_module_hash.profile() != HashProfile::RawBlake3_256 {
            return Err(JournalError::InvalidField {
                field: "app_module_hash",
                detail: "must use raw-blake3-256 profile".to_owned(),
            });
        }
        self.initial_writer_set.validate(self.mode)?;
        self.checkpoint_policy.validate()?;
        Ok(())
    }

    /// Encode this validated genesis record to canonical CBOR bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, JournalError> {
        self.validate()?;
        let val = Value::Map(vec![
            (
                Value::Text("schema".to_owned()),
                Value::Text(JOURNAL_GENESIS_SCHEMA.to_owned()),
            ),
            (Value::Text("scope".to_owned()), self.scope.to_cbor()),
            (
                Value::Text("mode".to_owned()),
                Value::Text(self.mode.as_str().to_owned()),
            ),
            (
                Value::Text("app_module_hash".to_owned()),
                Value::Bytes(self.app_module_hash.digest().to_vec()),
            ),
            (
                Value::Text("initial_writer_set".to_owned()),
                self.initial_writer_set.to_cbor(),
            ),
            (
                Value::Text("checkpoint_policy".to_owned()),
                self.checkpoint_policy.to_cbor(),
            ),
        ]);
        Ok(encode_canonical(&val)?)
    }

    /// Strictly decode and validate a [`JournalGenesis`] from canonical CBOR bytes.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, JournalError> {
        let val = decode_canonical(bytes)?;
        let map = expect_map(&val, "journal_genesis")?;
        check_allowed_keys(
            map,
            &[
                "schema",
                "scope",
                "mode",
                "app_module_hash",
                "initial_writer_set",
                "checkpoint_policy",
            ],
            "journal_genesis",
        )?;
        let schema = get_req_text(map, "schema")?;
        if schema != JOURNAL_GENESIS_SCHEMA {
            return Err(JournalError::UnsupportedSchema(schema.to_owned()));
        }
        let scope = JournalScope::from_cbor(req_field(map, "scope")?)?;
        let mode = JournalMode::parse(get_req_text(map, "mode")?)?;
        let app_hash_bytes = get_req_bytes_32(map, "app_module_hash")?;
        let initial_writer_set = WriterSetSpec::from_cbor(req_field(map, "initial_writer_set")?)?;
        let checkpoint_policy =
            JournalCheckpointPolicy::from_cbor(req_field(map, "checkpoint_policy")?)?;
        let genesis = Self {
            scope,
            mode,
            app_module_hash: ContentId::new(HashProfile::RawBlake3_256, app_hash_bytes),
            initial_writer_set,
            checkpoint_policy,
        };
        genesis.validate()?;
        Ok(genesis)
    }

    /// Sign this genesis record into a verified [`OpenedJournalGenesis`] (`#6487`).
    pub fn sign(
        &self,
        graph: LogicalGraphId,
        context: impl Into<String>,
        signer_id: impl Into<String>,
        key: &SigningKey,
    ) -> Result<OpenedJournalGenesis, JournalError> {
        let payload = self.payload_bytes()?;
        let payload_id =
            PayloadId::of(HashProfile::RawBlake3_256, &payload).map_err(EnvelopeError::Id)?;
        let body = Body {
            domain: JOURNAL_GENESIS_DOMAIN.to_owned(),
            context: context.into(),
            subject: None,
            graph: Some(graph),
            predecessor: None,
            signer_id: signer_id.into(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        open_genesis(envelope, &ProfileDispatch::default())
    }
}

/// Verified [`JournalGenesis`] envelope paired with its `starting_id` (`id`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedJournalGenesis {
    /// The journal's `starting_id` / `journal_id`.
    pub id: JournalId,
    /// Decoded genesis record.
    pub genesis: JournalGenesis,
    /// Verified signed envelope.
    pub envelope: Envelope,
}

/// Verify and open a [`JournalGenesis`] envelope.
pub fn open_genesis(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedJournalGenesis, JournalError> {
    if envelope.body.domain != JOURNAL_GENESIS_DOMAIN {
        return Err(JournalError::WrongDomain(envelope.body.domain));
    }
    validate_ed25519_public_key(&envelope.body.key, "body.key")?;
    envelope.verify(dispatch)?;
    let genesis = JournalGenesis::from_payload(&envelope.payload)?;
    let id = envelope.id(HashProfile::RawBlake3_256)?;
    Ok(OpenedJournalGenesis {
        id,
        genesis,
        envelope,
    })
}

/// Append-only journal entry (`id.journal.entry/v1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    /// Genesis `starting_id` this entry belongs to.
    pub journal_id: JournalId,
    /// Strictly positive sequence number (`>= 1`; global in `StrictChain`, per-author in `CausalDag`).
    pub seq: u64,
    /// Non-empty unique predecessor envelope IDs (`len == 1` in `StrictChain`, `1..=32` in `CausalDag`).
    pub prev: Vec<EnvelopeId>,
    /// Optional power-of-2 skip link `(skip_seq, entry_id)` for $O(\log N)$ bisection.
    pub skip_prev: Option<(u64, EnvelopeId)>,
    /// Writer-set epoch under which this entry was authored.
    pub writer_set_epoch: u64,
    /// Inline canonical CBOR payload or `BlobObjectV1` reference.
    pub payload: JournalPayload,
}

impl JournalEntry {
    /// Validate intrinsic entry invariants (independent of mode).
    pub fn validate(&self) -> Result<(), JournalError> {
        if self.journal_id.content_id().profile() != HashProfile::RawBlake3_256 {
            return Err(JournalError::InvalidField {
                field: "journal_id",
                detail: "must use raw-blake3-256 profile".to_owned(),
            });
        }
        if self.seq == 0 {
            return Err(JournalError::InvalidField {
                field: "seq",
                detail: "entry seq must be >= 1".to_owned(),
            });
        }
        if self.prev.is_empty() || self.prev.len() > MAX_CAUSAL_PARENTS {
            return Err(JournalError::InvalidField {
                field: "prev",
                detail: format!("prev count must be 1..={MAX_CAUSAL_PARENTS}"),
            });
        }
        let mut seen_prev = BTreeSet::new();
        for p in &self.prev {
            if p.content_id().profile() != HashProfile::RawBlake3_256 {
                return Err(JournalError::InvalidField {
                    field: "prev",
                    detail: "prev envelope IDs must use raw-blake3-256 profile".to_owned(),
                });
            }
            if !seen_prev.insert(*p.content_id().digest()) {
                return Err(JournalError::InvalidField {
                    field: "prev",
                    detail: "duplicate prev envelope ID".to_owned(),
                });
            }
        }
        if let Some((skip_seq, skip_id)) = self.skip_prev {
            if skip_seq == 0 || skip_seq >= self.seq {
                return Err(JournalError::InvalidSkipLink {
                    seq: self.seq,
                    skip_seq,
                });
            }
            let stride = self.seq - skip_seq;
            if !stride.is_power_of_two() {
                return Err(JournalError::InvalidSkipLink {
                    seq: self.seq,
                    skip_seq,
                });
            }
            if skip_id.content_id().profile() != HashProfile::RawBlake3_256 {
                return Err(JournalError::InvalidField {
                    field: "skip_prev",
                    detail: "skip_prev ID must use raw-blake3-256 profile".to_owned(),
                });
            }
        }
        self.payload.validate()?;
        Ok(())
    }

    /// Validate mode-specific entry rules (`StrictChain` vs `CausalDag`).
    pub fn validate_for_mode(&self, mode: JournalMode) -> Result<(), JournalError> {
        self.validate()?;
        if mode == JournalMode::StrictChain {
            if self.prev.len() != 1 {
                return Err(JournalError::InvalidField {
                    field: "prev",
                    detail: "StrictChain entry must have exactly one prev".to_owned(),
                });
            }
            if self.seq == 1 && self.prev[0] != self.journal_id {
                return Err(JournalError::InvalidField {
                    field: "prev",
                    detail: "StrictChain seq=1 must link prev[0] == journal_id".to_owned(),
                });
            }
            if self.seq > 1 && self.prev[0] == self.journal_id {
                return Err(JournalError::InvalidField {
                    field: "prev",
                    detail: "StrictChain seq > 1 cannot link directly to genesis".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Encode this validated entry to canonical CBOR bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, JournalError> {
        self.validate()?;
        let mut entries = vec![
            (
                Value::Text("schema".to_owned()),
                Value::Text(JOURNAL_ENTRY_SCHEMA.to_owned()),
            ),
            (
                Value::Text("journal_id".to_owned()),
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            (Value::Text("seq".to_owned()), Value::UInt(self.seq)),
            (
                Value::Text("prev".to_owned()),
                Value::Array(
                    self.prev
                        .iter()
                        .map(|p| Value::Bytes(p.content_id().digest().to_vec()))
                        .collect(),
                ),
            ),
            (
                Value::Text("writer_set_epoch".to_owned()),
                Value::UInt(self.writer_set_epoch),
            ),
            (Value::Text("payload".to_owned()), self.payload.to_cbor()),
        ];
        if let Some((skip_seq, skip_id)) = self.skip_prev {
            entries.push((
                Value::Text("skip_prev".to_owned()),
                Value::Array(vec![
                    Value::UInt(skip_seq),
                    Value::Bytes(skip_id.content_id().digest().to_vec()),
                ]),
            ));
        }
        Ok(encode_canonical(&Value::Map(entries))?)
    }

    /// Strictly decode and validate a [`JournalEntry`] from canonical CBOR bytes.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, JournalError> {
        let val = decode_canonical(bytes)?;
        let map = expect_map(&val, "journal_entry")?;
        check_allowed_keys(
            map,
            &[
                "schema",
                "journal_id",
                "seq",
                "prev",
                "skip_prev",
                "writer_set_epoch",
                "payload",
            ],
            "journal_entry",
        )?;
        let schema = get_req_text(map, "schema")?;
        if schema != JOURNAL_ENTRY_SCHEMA {
            return Err(JournalError::UnsupportedSchema(schema.to_owned()));
        }
        let journal_id = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            get_req_bytes_32(map, "journal_id")?,
        ));
        let seq = get_req_u64(map, "seq")?;
        let prev_arr = get_req_array(map, "prev")?;
        let mut prev = Vec::with_capacity(prev_arr.len());
        for item in prev_arr {
            let digest = expect_bytes_32(item, "prev")?;
            prev.push(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                digest,
            )));
        }
        let skip_prev = match find_field(map, "skip_prev") {
            Some(Value::Array(items)) if items.len() == 2 => {
                let skip_seq = expect_u64(&items[0], "skip_prev.seq")?;
                let skip_digest = expect_bytes_32(&items[1], "skip_prev.id")?;
                Some((
                    skip_seq,
                    EnvelopeId::from_content_id(ContentId::new(
                        HashProfile::RawBlake3_256,
                        skip_digest,
                    )),
                ))
            }
            Some(_) => {
                return Err(JournalError::InvalidField {
                    field: "skip_prev",
                    detail: "expected 2-element array [skip_seq, entry_id]".to_owned(),
                });
            }
            None => None,
        };
        let writer_set_epoch = get_req_u64(map, "writer_set_epoch")?;
        let payload = JournalPayload::from_cbor(req_field(map, "payload")?)?;
        let entry = Self {
            journal_id,
            seq,
            prev,
            skip_prev,
            writer_set_epoch,
            payload,
        };
        entry.validate()?;
        Ok(entry)
    }

    /// Sign this entry into a verified [`OpenedJournalEntry`] (`#6487`).
    pub fn sign(
        &self,
        graph: LogicalGraphId,
        context: impl Into<String>,
        signer_id: impl Into<String>,
        key: &SigningKey,
    ) -> Result<OpenedJournalEntry, JournalError> {
        let payload = self.payload_bytes()?;
        let payload_id =
            PayloadId::of(HashProfile::RawBlake3_256, &payload).map_err(EnvelopeError::Id)?;
        let body = Body {
            domain: JOURNAL_ENTRY_DOMAIN.to_owned(),
            context: context.into(),
            subject: Some(*self.journal_id.content_id()),
            graph: Some(graph),
            predecessor: self.prev.first().copied(),
            signer_id: signer_id.into(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        open_entry(envelope, &ProfileDispatch::default())
    }

    /// Seam-checked sign (`#6487`): additionally validates mode constraints,
    /// epoch equality, and signer membership in `writer_set` before signing.
    pub fn sign_checked(
        &self,
        graph: LogicalGraphId,
        context: impl Into<String>,
        signer_id: impl Into<String>,
        key: &SigningKey,
        mode: JournalMode,
        writer_set: &WriterSetSpec,
    ) -> Result<OpenedJournalEntry, JournalError> {
        self.validate_for_mode(mode)?;
        if self.writer_set_epoch != writer_set.epoch {
            return Err(JournalError::InvalidField {
                field: "writer_set_epoch",
                detail: format!(
                    "entry epoch {} does not match writer set epoch {}",
                    self.writer_set_epoch, writer_set.epoch
                ),
            });
        }
        let pubkey = key.verifying_key().to_bytes();
        if !writer_set.contains(&pubkey) {
            return Err(JournalError::UnauthorizedSigner);
        }
        self.sign(graph, context, signer_id, key)
    }
}

/// Verified [`JournalEntry`] envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedJournalEntry {
    /// Entry envelope ID.
    pub id: EnvelopeId,
    /// Decoded entry payload.
    pub entry: JournalEntry,
    /// Verified signed envelope.
    pub envelope: Envelope,
}

impl OpenedJournalEntry {
    /// Ed25519 public key that signed this entry.
    #[must_use]
    pub const fn signer_key(&self) -> &[u8; 32] {
        &self.envelope.body.key
    }
}

/// Verify and open a [`JournalEntry`] envelope.
pub fn open_entry(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedJournalEntry, JournalError> {
    if envelope.body.domain != JOURNAL_ENTRY_DOMAIN {
        return Err(JournalError::WrongDomain(envelope.body.domain));
    }
    validate_ed25519_public_key(&envelope.body.key, "body.key")?;
    envelope.verify(dispatch)?;
    let entry = JournalEntry::from_payload(&envelope.payload)?;
    if envelope.body.subject != Some(*entry.journal_id.content_id()) {
        return Err(JournalError::InvalidField {
            field: "body.subject",
            detail: "envelope subject must match entry journal_id".to_owned(),
        });
    }
    let id = envelope.id(HashProfile::RawBlake3_256)?;
    Ok(OpenedJournalEntry {
        id,
        entry,
        envelope,
    })
}

/// Strict Ed25519 witness attestation over a [`JournalCheckpoint`] digest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WitnessAttestation {
    /// Witness Ed25519 public key.
    pub key: [u8; 32],
    /// Strict Ed25519 signature over `checkpoint_attestation_preimage`.
    pub signature: [u8; 64],
}

impl WitnessAttestation {
    /// Create a strict Ed25519 witness attestation for `checkpoint_digest`.
    #[must_use]
    pub fn sign(key: &SigningKey, checkpoint_digest: &[u8; DIGEST_BYTES]) -> Self {
        let preimage = witness_preimage(checkpoint_digest);
        let sig = key.sign(&preimage).to_bytes();
        Self {
            key: key.verifying_key().to_bytes(),
            signature: sig,
        }
    }

    /// Strictly verify this attestation against `checkpoint_digest`.
    pub fn verify(&self, checkpoint_digest: &[u8; DIGEST_BYTES]) -> Result<(), JournalError> {
        let vk =
            validate_ed25519_public_key(&self.key, "witness_attestation.key").map_err(|err| {
                match err {
                    JournalError::WeakKey { field } => JournalError::WeakKey { field },
                    _ => JournalError::BadWitnessKey,
                }
            })?;
        let preimage = witness_preimage(checkpoint_digest);
        vk.verify_strict(&preimage, &Signature::from_bytes(&self.signature))
            .map_err(|_err| JournalError::BadWitnessSignature)
    }

    fn to_cbor(self) -> Value {
        Value::Map(vec![
            (
                Value::Text("key".to_owned()),
                Value::Bytes(self.key.to_vec()),
            ),
            (
                Value::Text("signature".to_owned()),
                Value::Bytes(self.signature.to_vec()),
            ),
        ])
    }

    fn from_cbor(value: &Value) -> Result<Self, JournalError> {
        let map = expect_map(value, "witness_attestation")?;
        check_allowed_keys(map, &["key", "signature"], "witness_attestation")?;
        let key = get_req_bytes_32(map, "key")?;
        let Some(Value::Bytes(sig_bytes)) = find_field(map, "signature") else {
            return Err(JournalError::InvalidField {
                field: "witness_attestation.signature",
                detail: "expected 64-byte signature".to_owned(),
            });
        };
        let signature = <[u8; 64]>::try_from(sig_bytes.as_slice()).map_err(|_err| {
            JournalError::InvalidField {
                field: "witness_attestation.signature",
                detail: format!("expected 64 bytes, got {}", sig_bytes.len()),
            }
        })?;
        Ok(Self { key, signature })
    }
}

/// Chained journal checkpoint (`id.journal.checkpoint/v1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalCheckpoint {
    /// Genesis `starting_id` this checkpoint belongs to.
    pub journal_id: JournalId,
    /// Sequence number of `entry_id` (`>= 1`).
    pub checkpoint_seq: u64,
    /// Entry envelope ID committed at `checkpoint_seq`.
    pub entry_id: EnvelopeId,
    /// Prior checkpoint envelope ID, forming an unbroken checkpoint chain.
    pub prev_checkpoint_id: Option<EnvelopeId>,
    /// Running domain-separated chain accumulator hash through `entry_id`.
    pub chain_acc_hash: [u8; DIGEST_BYTES],
    /// Optional `BlobObjectV1` envelope ID storing a materialized state snapshot.
    pub state_snapshot: Option<EnvelopeId>,
    /// Witness attestations over [`Self::attestation_digest`].
    pub witness_sigs: Vec<WitnessAttestation>,
}

impl JournalCheckpoint {
    /// Compute the canonical digest signed by witnesses (covers all checkpoint
    /// fields except `witness_sigs`).
    #[must_use]
    pub fn attestation_digest(&self) -> [u8; DIGEST_BYTES] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(WITNESS_ATTESTATION_DOMAIN);
        hasher.update(self.journal_id.content_id().digest());
        hasher.update(&self.checkpoint_seq.to_be_bytes());
        hasher.update(self.entry_id.content_id().digest());
        match self.prev_checkpoint_id {
            Some(prev) => {
                hasher.update(&[1]);
                hasher.update(prev.content_id().digest());
            }
            None => {
                hasher.update(&[0]);
            }
        }
        hasher.update(&self.chain_acc_hash);
        match self.state_snapshot {
            Some(snap) => {
                hasher.update(&[1]);
                hasher.update(snap.content_id().digest());
            }
            None => {
                hasher.update(&[0]);
            }
        }
        *hasher.finalize().as_bytes()
    }

    /// Validate intrinsic checkpoint invariants.
    pub fn validate(&self) -> Result<(), JournalError> {
        if self.journal_id.content_id().profile() != HashProfile::RawBlake3_256
            || self.entry_id.content_id().profile() != HashProfile::RawBlake3_256
        {
            return Err(JournalError::InvalidField {
                field: "checkpoint",
                detail: "journal_id and entry_id must use raw-blake3-256 profile".to_owned(),
            });
        }
        if let Some(prev) = self.prev_checkpoint_id
            && prev.content_id().profile() != HashProfile::RawBlake3_256
        {
            return Err(JournalError::InvalidField {
                field: "prev_checkpoint_id",
                detail: "prev_checkpoint_id must use raw-blake3-256 profile".to_owned(),
            });
        }
        if let Some(snap) = self.state_snapshot
            && snap.content_id().profile() != HashProfile::RawBlake3_256
        {
            return Err(JournalError::InvalidField {
                field: "state_snapshot",
                detail: "state_snapshot must use raw-blake3-256 profile".to_owned(),
            });
        }
        if self.checkpoint_seq == 0 {
            return Err(JournalError::InvalidField {
                field: "checkpoint_seq",
                detail: "checkpoint_seq must be >= 1".to_owned(),
            });
        }
        if self.witness_sigs.len() > MAX_WITNESS_SIGS {
            return Err(JournalError::InvalidField {
                field: "witness_sigs",
                detail: format!(
                    "witness_sigs count {} exceeds maximum {MAX_WITNESS_SIGS}",
                    self.witness_sigs.len()
                ),
            });
        }
        let mut seen_witnesses = BTreeSet::new();
        for att in &self.witness_sigs {
            validate_ed25519_public_key(&att.key, "witness_sigs.key")?;
            if !seen_witnesses.insert(att.key) {
                return Err(JournalError::DuplicateWitness);
            }
        }
        Ok(())
    }

    /// Encode this validated checkpoint to canonical CBOR bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, JournalError> {
        self.validate()?;
        let mut entries = vec![
            (
                Value::Text("schema".to_owned()),
                Value::Text(JOURNAL_CHECKPOINT_SCHEMA.to_owned()),
            ),
            (
                Value::Text("journal_id".to_owned()),
                Value::Bytes(self.journal_id.content_id().digest().to_vec()),
            ),
            (
                Value::Text("checkpoint_seq".to_owned()),
                Value::UInt(self.checkpoint_seq),
            ),
            (
                Value::Text("entry_id".to_owned()),
                Value::Bytes(self.entry_id.content_id().digest().to_vec()),
            ),
            (
                Value::Text("chain_acc_hash".to_owned()),
                Value::Bytes(self.chain_acc_hash.to_vec()),
            ),
            (
                Value::Text("witness_sigs".to_owned()),
                Value::Array(
                    self.witness_sigs
                        .iter()
                        .copied()
                        .map(WitnessAttestation::to_cbor)
                        .collect(),
                ),
            ),
        ];
        if let Some(prev) = self.prev_checkpoint_id {
            entries.push((
                Value::Text("prev_checkpoint_id".to_owned()),
                Value::Bytes(prev.content_id().digest().to_vec()),
            ));
        }
        if let Some(snap) = self.state_snapshot {
            entries.push((
                Value::Text("state_snapshot".to_owned()),
                Value::Bytes(snap.content_id().digest().to_vec()),
            ));
        }
        Ok(encode_canonical(&Value::Map(entries))?)
    }

    /// Strictly decode and validate a [`JournalCheckpoint`] from canonical CBOR bytes.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, JournalError> {
        let val = decode_canonical(bytes)?;
        let map = expect_map(&val, "journal_checkpoint")?;
        check_allowed_keys(
            map,
            &[
                "schema",
                "journal_id",
                "checkpoint_seq",
                "entry_id",
                "prev_checkpoint_id",
                "chain_acc_hash",
                "state_snapshot",
                "witness_sigs",
            ],
            "journal_checkpoint",
        )?;
        let schema = get_req_text(map, "schema")?;
        if schema != JOURNAL_CHECKPOINT_SCHEMA {
            return Err(JournalError::UnsupportedSchema(schema.to_owned()));
        }
        let journal_id = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            get_req_bytes_32(map, "journal_id")?,
        ));
        let checkpoint_seq = get_req_u64(map, "checkpoint_seq")?;
        let entry_id = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            get_req_bytes_32(map, "entry_id")?,
        ));
        let prev_checkpoint_id = match find_field(map, "prev_checkpoint_id") {
            Some(v) => Some(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                expect_bytes_32(v, "prev_checkpoint_id")?,
            ))),
            None => None,
        };
        let chain_acc_hash = get_req_bytes_32(map, "chain_acc_hash")?;
        let state_snapshot = match find_field(map, "state_snapshot") {
            Some(v) => Some(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                expect_bytes_32(v, "state_snapshot")?,
            ))),
            None => None,
        };
        let sig_arr = get_req_array(map, "witness_sigs")?;
        let mut witness_sigs = Vec::with_capacity(sig_arr.len());
        for item in sig_arr {
            witness_sigs.push(WitnessAttestation::from_cbor(item)?);
        }
        let cp = Self {
            journal_id,
            checkpoint_seq,
            entry_id,
            prev_checkpoint_id,
            chain_acc_hash,
            state_snapshot,
            witness_sigs,
        };
        cp.validate()?;
        Ok(cp)
    }

    /// Sign this checkpoint into a verified [`OpenedJournalCheckpoint`] (`#6487`).
    pub fn sign(
        &self,
        graph: LogicalGraphId,
        context: impl Into<String>,
        signer_id: impl Into<String>,
        key: &SigningKey,
    ) -> Result<OpenedJournalCheckpoint, JournalError> {
        let payload = self.payload_bytes()?;
        let payload_id =
            PayloadId::of(HashProfile::RawBlake3_256, &payload).map_err(EnvelopeError::Id)?;
        let body = Body {
            domain: JOURNAL_CHECKPOINT_DOMAIN.to_owned(),
            context: context.into(),
            subject: Some(*self.journal_id.content_id()),
            graph: Some(graph),
            predecessor: self.prev_checkpoint_id,
            signer_id: signer_id.into(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        open_checkpoint(envelope, &ProfileDispatch::default())
    }
}

/// Verified [`JournalCheckpoint`] envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedJournalCheckpoint {
    /// Checkpoint envelope ID.
    pub id: EnvelopeId,
    /// Decoded checkpoint payload.
    pub checkpoint: JournalCheckpoint,
    /// Verified signed envelope.
    pub envelope: Envelope,
}

/// Verify and open a [`JournalCheckpoint`] envelope.
pub fn open_checkpoint(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedJournalCheckpoint, JournalError> {
    if envelope.body.domain != JOURNAL_CHECKPOINT_DOMAIN {
        return Err(JournalError::WrongDomain(envelope.body.domain));
    }
    validate_ed25519_public_key(&envelope.body.key, "body.key")?;
    envelope.verify(dispatch)?;
    let checkpoint = JournalCheckpoint::from_payload(&envelope.payload)?;
    if envelope.body.subject != Some(*checkpoint.journal_id.content_id()) {
        return Err(JournalError::InvalidField {
            field: "body.subject",
            detail: "envelope subject must match checkpoint journal_id".to_owned(),
        });
    }
    let id = envelope.id(HashProfile::RawBlake3_256)?;
    Ok(OpenedJournalCheckpoint {
        id,
        checkpoint,
        envelope,
    })
}

/// Deterministic cryptographic proof of authorized writer equivocation.
///
/// Always normalized so `entry_a.content_id().digest() < entry_b.content_id().digest()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalForkProof {
    /// Journal where equivocation occurred.
    pub journal_id: JournalId,
    /// Equivocating authorized writer key.
    pub signer: [u8; 32],
    /// Conflicting sequence number.
    pub seq: u64,
    /// Lexicographically smaller conflicting entry ID.
    pub entry_a: EnvelopeId,
    /// Lexicographically larger conflicting entry ID.
    pub entry_b: EnvelopeId,
}

impl JournalForkProof {
    /// Construct a canonically ordered fork proof (`entry_a < entry_b`).
    #[must_use]
    pub fn canonical(
        journal_id: JournalId,
        signer: [u8; 32],
        seq: u64,
        first: EnvelopeId,
        second: EnvelopeId,
    ) -> Self {
        let (entry_a, entry_b) = if first.content_id().digest() <= second.content_id().digest() {
            (first, second)
        } else {
            (second, first)
        };
        Self {
            journal_id,
            signer,
            seq,
            entry_a,
            entry_b,
        }
    }
}

/// Locally pinned monotonic high-water mark defeating hub rollback attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalHighWater {
    /// Highest verified sequence number observed locally.
    pub seq: u64,
    /// Entry ID observed at `seq`.
    pub entry_id: EnvelopeId,
    /// Running chain accumulator hash at `seq`.
    pub chain_acc_hash: [u8; DIGEST_BYTES],
}

impl JournalHighWater {
    /// Encode as deterministic canonical CBOR bytes for local persistence.
    pub fn to_cbor_bytes(&self) -> Result<Vec<u8>, JournalError> {
        if self.entry_id.content_id().profile() != HashProfile::RawBlake3_256 {
            return Err(JournalError::InvalidField {
                field: "entry_id",
                detail: "entry_id must use raw-blake3-256 profile".to_owned(),
            });
        }
        let val = Value::Map(vec![
            (Value::Text("seq".to_owned()), Value::UInt(self.seq)),
            (
                Value::Text("entry_id".to_owned()),
                Value::Bytes(self.entry_id.content_id().digest().to_vec()),
            ),
            (
                Value::Text("chain_acc_hash".to_owned()),
                Value::Bytes(self.chain_acc_hash.to_vec()),
            ),
        ]);
        Ok(encode_canonical(&val)?)
    }

    /// Decode from canonical CBOR bytes.
    pub fn from_cbor_bytes(bytes: &[u8]) -> Result<Self, JournalError> {
        let val = decode_canonical(bytes)?;
        let map = expect_map(&val, "journal_high_water")?;
        check_allowed_keys(
            map,
            &["seq", "entry_id", "chain_acc_hash"],
            "journal_high_water",
        )?;
        Ok(Self {
            seq: get_req_u64(map, "seq")?,
            entry_id: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                get_req_bytes_32(map, "entry_id")?,
            )),
            chain_acc_hash: get_req_bytes_32(map, "chain_acc_hash")?,
        })
    }
}

/// Reader trust policy for checkpoint fast-resume vs full cold audit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointTrustPolicy {
    /// Ignore checkpoints and audit every entry from `starting_id` forward ($O(N)$).
    FullChainOnly,
    /// Trust a quorum-attested checkpoint chain and verify only the tail ($O(K)$).
    TrustedQuorum,
}

/// How the returned journal state was verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationMode {
    /// Audited from `starting_id` across every entry.
    FullChainVerified,
    /// Resumed from a quorum-verified checkpoint and validated through the tail.
    CheckpointTrusted {
        /// Checkpoint envelope ID trusted as resume anchor.
        checkpoint_id: EnvelopeId,
        /// Sequence number of the trusted checkpoint.
        checkpoint_seq: u64,
    },
}

/// Final status of a journal fold/replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalStatus {
    /// Genesis exists with zero authorized entries applied.
    Empty,
    /// Clean, unforked journal state.
    Clean {
        /// Highest applied sequence number.
        head_seq: u64,
        /// Current tip envelope ID(s) (`len == 1` for `StrictChain`, `>= 1` for `CausalDag`).
        heads: Vec<EnvelopeId>,
        /// Running chain accumulator hash at the head(s).
        chain_acc_hash: [u8; DIGEST_BYTES],
        /// Full audit or checkpoint fast-resume mode.
        verified_mode: VerificationMode,
    },
    /// Equivocation detected: applied prefix is frozen cleanly at `fork_point`.
    Forked {
        /// Sequence number where equivocation occurred.
        fork_seq: u64,
        /// Last clean entry (or genesis ID if fork at `seq == 1`) before the fork.
        fork_point: EnvelopeId,
        /// Canonical cryptographic fork proof (`entry_a < entry_b`).
        proof: JournalForkProof,
    },
}

/// Outcome of replaying/folding a journal from its genesis and available records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalReplayResult {
    /// Journal genesis ID.
    pub journal_id: JournalId,
    /// Final replay status (`Empty`, `Clean`, or `Forked`).
    pub status: JournalStatus,
    /// Authorized entries applied in deterministic replay order (tail only when
    /// resuming from a trusted checkpoint).
    pub applied_entries: Vec<OpenedJournalEntry>,
    /// Number of unauthorized entries safely ignored by the writer-set filter.
    pub ignored_unauthorized: usize,
}

/// Typed error for `id.journal/v1` encoding, verification, checkpoints, and replay.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum JournalError {
    /// Canonical CBOR decoding or encoding failed.
    #[error("journal CBOR error: {0}")]
    Cbor(#[from] CborError),
    /// Signed envelope validation or signing failed.
    #[error("journal envelope error: {0}")]
    Envelope(#[from] EnvelopeError),
    /// Unsupported payload schema string.
    #[error("unsupported journal schema `{0}`")]
    UnsupportedSchema(String),
    /// Envelope signing domain did not match the expected journal record type.
    #[error("wrong journal signing domain `{0}`")]
    WrongDomain(String),
    /// Field missing, unknown, or malformed.
    #[error("invalid journal field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Problem description.
        detail: String,
    },
    /// Inline CBOR payload exceeded [`MAX_INLINE_PAYLOAD_BYTES`].
    #[error("inline journal payload length {len} exceeds maximum {max}")]
    PayloadTooLarge {
        /// Actual length.
        len: usize,
        /// Maximum allowed.
        max: usize,
    },
    /// Malformed `skip_prev` pointer (forward, zero, or non-power-of-2 stride).
    #[error("invalid skip_prev link at seq {seq} -> {skip_seq}")]
    InvalidSkipLink {
        /// Entry sequence number.
        seq: u64,
        /// Claimed skip target sequence number.
        skip_seq: u64,
    },
    /// Signer is not a member of the effective writer set.
    #[error("signer is not authorized in the journal writer set")]
    UnauthorizedSigner,
    /// Record belongs to a different journal (`journal_id != starting_id`).
    #[error("journal ID mismatch: expected {expected:?}, found {found:?}")]
    JournalMismatch {
        /// Expected genesis ID.
        expected: JournalId,
        /// Found journal ID.
        found: JournalId,
    },
    /// Mode mismatch (e.g. calling `fold_strict_chain` on a `CausalDag` genesis).
    #[error("journal mode mismatch")]
    ModeMismatch,
    /// Witness public key is malformed or not in the genesis witness set.
    #[error("invalid or unauthorized witness key")]
    BadWitnessKey,
    /// Witness Ed25519 signature failed strict verification.
    #[error("witness signature failed strict verification")]
    BadWitnessSignature,
    /// Duplicate witness key in checkpoint attestations.
    #[error("duplicate witness attestation in checkpoint")]
    DuplicateWitness,
    /// Checkpoint carried fewer valid witness attestations than `quorum_m`.
    #[error("insufficient witness quorum: needed {required}, verified {verified}")]
    InsufficientQuorum {
        /// Required `quorum_m`.
        required: u16,
        /// Verified distinct witness count.
        verified: usize,
    },
    /// Checkpoint chain (`prev_checkpoint_id`) is broken or non-monotonic.
    #[error("broken checkpoint chain: {0}")]
    BrokenCheckpointChain(String),
    /// Local high-water pin detected a rollback or divergent history.
    #[error("rollback detected against local high-water seq {pinned_seq}: {detail}")]
    RollbackDetected {
        /// Locally pinned sequence number.
        pinned_seq: u64,
        /// Conflict explanation.
        detail: String,
    },
    /// Requested `latest_id` was not reached by any authorized entry.
    #[error("requested latest_id {0:?} not found in authorized journal")]
    LatestIdNotFound(EnvelopeId),
    /// Ed25519 public key is a weak (small-order / torsion) curve point (`IDEA-0558`).
    #[error("weak Ed25519 public key in `{field}`")]
    WeakKey {
        /// Field or record position carrying the weak key.
        field: &'static str,
    },
    /// Batch verification failed at a deterministically pinpointed item index (`IDEA-0558`).
    #[error("batch verification failed at index {index}: {source}")]
    BatchItemFailed {
        /// Zero-based index of the first failing item in the input batch.
        index: usize,
        /// Exact per-item failure reason from strict fallback verification.
        #[source]
        source: Box<Self>,
    },
}

impl JournalError {
    /// Stable machine-readable error class.
    #[must_use]
    pub fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_) | Self::InvalidField { .. } | Self::WrongDomain(_) => "malformed",
            Self::Envelope(err) => err.class(),
            Self::UnsupportedSchema(_) => "unsupported",
            Self::PayloadTooLarge { .. } => "payload_too_large",
            Self::InvalidSkipLink { .. } => "invalid_skip_link",
            Self::UnauthorizedSigner => "unauthorized_signer",
            Self::JournalMismatch { .. } => "journal_mismatch",
            Self::ModeMismatch => "mode_mismatch",
            Self::BadWitnessKey | Self::BadWitnessSignature | Self::DuplicateWitness => {
                "bad_witness"
            }
            Self::InsufficientQuorum { .. } => "insufficient_quorum",
            Self::BrokenCheckpointChain(_) => "broken_checkpoint_chain",
            Self::RollbackDetected { .. } => "rollback_detected",
            Self::LatestIdNotFound(_) => "not_found",
            Self::WeakKey { .. } => "weak_key",
            Self::BatchItemFailed { source, .. } => source.class(),
        }
    }
}

// ---------------------------------------------------------------------------
// Pure accumulator, skip-pointer, checkpoint verification, and fold engines
// ---------------------------------------------------------------------------

/// Initial chain accumulator hash anchored at a journal's `starting_id`.
#[must_use]
pub fn genesis_chain_acc(starting_id: &JournalId) -> [u8; DIGEST_BYTES] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(CHAIN_ACC_DOMAIN);
    hasher.update(starting_id.content_id().digest());
    *hasher.finalize().as_bytes()
}

/// Advance the running domain-separated chain accumulator hash by one entry.
#[must_use]
pub fn advance_chain_acc(
    prev_acc: &[u8; DIGEST_BYTES],
    entry_id: &EnvelopeId,
) -> [u8; DIGEST_BYTES] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(CHAIN_ACC_DOMAIN);
    hasher.update(prev_acc);
    hasher.update(entry_id.content_id().digest());
    *hasher.finalize().as_bytes()
}

/// Deterministic power-of-2 skip target for `seq` guaranteeing $O(\log N)$
/// bisection with `stride = seq - skip_seq` always a power of two (`>= 2`).
///
/// Returns `None` for `seq <= 2` (where `prev` already reaches genesis or `seq 1`).
#[must_use]
pub const fn expected_skip_target(seq: u64) -> Option<u64> {
    if seq <= 2 {
        return None;
    }
    let mut stride = if seq.is_multiple_of(2) {
        let lowest = seq & seq.wrapping_neg();
        if lowest == seq { seq / 2 } else { lowest }
    } else {
        let next = seq.saturating_add(1);
        let half = (next & next.wrapping_neg()) / 2;
        if half < 2 { 2 } else { half }
    };
    while stride >= seq && stride > 1 {
        stride /= 2;
    }
    if stride == 0 || stride >= seq {
        None
    } else {
        Some(seq - stride)
    }
}

/// Strictly verify a checkpoint's journal binding and `quorum_m` witness
/// attestations against `genesis`.
pub fn verify_checkpoint_attestations(
    checkpoint: &OpenedJournalCheckpoint,
    genesis: &OpenedJournalGenesis,
) -> Result<(), JournalError> {
    verify_checkpoint_attestations_batch(std::slice::from_ref(checkpoint), genesis)
}

/// Verify an ordered checkpoint chain (oldest to newest) for `genesis`.
///
/// Ensures every checkpoint binds to `genesis.id`, has strictly increasing
/// `checkpoint_seq`, links `prev_checkpoint_id` cleanly, and satisfies witness
/// quorum (batch-verified across the chain via [`verify_checkpoint_attestations_batch`]).
pub fn verify_checkpoint_chain(
    checkpoints: &[OpenedJournalCheckpoint],
    genesis: &OpenedJournalGenesis,
) -> Result<(), JournalError> {
    verify_checkpoint_attestations_batch(checkpoints, genesis)?;
    let mut prev_id: Option<EnvelopeId> = None;
    let mut prev_seq: u64 = 0;
    for cp in checkpoints {
        if cp.checkpoint.prev_checkpoint_id != prev_id {
            return Err(JournalError::BrokenCheckpointChain(format!(
                "checkpoint at seq {} has unexpected prev_checkpoint_id",
                cp.checkpoint.checkpoint_seq
            )));
        }
        if cp.checkpoint.checkpoint_seq <= prev_seq {
            return Err(JournalError::BrokenCheckpointChain(format!(
                "checkpoint seq {} is not strictly greater than previous {}",
                cp.checkpoint.checkpoint_seq, prev_seq
            )));
        }
        prev_id = Some(cp.id);
        prev_seq = cp.checkpoint.checkpoint_seq;
    }
    Ok(())
}

/// Fold a [`JournalMode::StrictChain`] journal from `genesis` and `entries`.
///
/// - Filters out unauthorized entries (counting them in `ignored_unauthorized`).
/// - Under [`CheckpointTrustPolicy::TrustedQuorum`] with a verified
///   `checkpoint_opt`, bootstraps from `checkpoint.entry_id` at
///   `checkpoint.checkpoint_seq` and verifies only the tail ($O(K)$).
/// - Freezes cleanly with [`JournalStatus::Forked`] and a canonical
///   [`JournalForkProof`] if an authorized writer equivocates at any step.
/// - Enforces rollback monotonicity against `local_high_water`.
pub fn fold_strict_chain(
    genesis: &OpenedJournalGenesis,
    entries: &[OpenedJournalEntry],
    latest_id: Option<&EnvelopeId>,
    checkpoint_opt: Option<&OpenedJournalCheckpoint>,
    local_high_water: Option<&JournalHighWater>,
    trust_policy: CheckpointTrustPolicy,
) -> Result<JournalReplayResult, JournalError> {
    if genesis.genesis.mode != JournalMode::StrictChain {
        return Err(JournalError::ModeMismatch);
    }

    let writer_set = &genesis.genesis.initial_writer_set;
    let mut by_prev: BTreeMap<[u8; DIGEST_BYTES], Vec<&OpenedJournalEntry>> = BTreeMap::new();
    let mut seen_ids = BTreeSet::new();
    let mut ignored_unauthorized = 0usize;

    for opened in entries {
        if opened.entry.journal_id != genesis.id {
            continue;
        }
        if !writer_set.contains(opened.signer_key())
            || opened.entry.writer_set_epoch != writer_set.epoch
        {
            ignored_unauthorized += 1;
            continue;
        }
        if opened
            .entry
            .validate_for_mode(JournalMode::StrictChain)
            .is_err()
        {
            continue;
        }
        if !seen_ids.insert(*opened.id.content_id().digest()) {
            continue;
        }
        let prev_key = *opened.entry.prev[0].content_id().digest();
        by_prev.entry(prev_key).or_default().push(opened);
    }

    let (mut cur_id, mut cur_seq, mut chain_acc, verified_mode) =
        match (trust_policy, checkpoint_opt) {
            (CheckpointTrustPolicy::TrustedQuorum, Some(cp)) => {
                verify_checkpoint_attestations(cp, genesis)?;
                (
                    cp.checkpoint.entry_id,
                    cp.checkpoint.checkpoint_seq,
                    cp.checkpoint.chain_acc_hash,
                    VerificationMode::CheckpointTrusted {
                        checkpoint_id: cp.id,
                        checkpoint_seq: cp.checkpoint.checkpoint_seq,
                    },
                )
            }
            _ => (
                genesis.id,
                0u64,
                genesis_chain_acc(&genesis.id),
                VerificationMode::FullChainVerified,
            ),
        };

    let mut applied = Vec::new();
    let mut hw_matched = local_high_water.is_none_or(|hw| {
        cur_seq == hw.seq && cur_id == hw.entry_id && chain_acc == hw.chain_acc_hash
    });
    if let Some(hw) = local_high_water
        && cur_seq == hw.seq
        && (cur_id != hw.entry_id || chain_acc != hw.chain_acc_hash)
    {
        return Err(JournalError::RollbackDetected {
            pinned_seq: hw.seq,
            detail: "anchor at pinned high-water seq disagrees with local pin".to_owned(),
        });
    }
    let mut reached_latest = latest_id.is_some_and(|target| *target == cur_id);

    loop {
        if reached_latest {
            break;
        }
        let expected_seq = cur_seq.saturating_add(1);
        let nexts: Vec<&OpenedJournalEntry> = by_prev
            .get(cur_id.content_id().digest())
            .map(|list| {
                list.iter()
                    .copied()
                    .filter(|e| e.entry.seq == expected_seq)
                    .collect()
            })
            .unwrap_or_default();

        match nexts.as_slice() {
            [] => break,
            [only] => {
                cur_seq = only.entry.seq;
                cur_id = only.id;
                chain_acc = advance_chain_acc(&chain_acc, &only.id);
                if let Some(hw) = local_high_water
                    && cur_seq == hw.seq
                {
                    if cur_id != hw.entry_id || chain_acc != hw.chain_acc_hash {
                        return Err(JournalError::RollbackDetected {
                            pinned_seq: hw.seq,
                            detail: "entry at pinned high-water seq disagrees with local pin"
                                .to_owned(),
                        });
                    }
                    hw_matched = true;
                }
                applied.push((*only).clone());
                if latest_id.is_some_and(|target| *target == cur_id) {
                    reached_latest = true;
                }
            }
            many => {
                // Sort deterministically by envelope digest so proof is canonical.
                let mut sorted = many.to_vec();
                sorted.sort_by_key(|e| *e.id.content_id().digest());
                let proof = JournalForkProof::canonical(
                    genesis.id,
                    *sorted[0].signer_key(),
                    expected_seq,
                    sorted[0].id,
                    sorted[1].id,
                );
                return Ok(JournalReplayResult {
                    journal_id: genesis.id,
                    status: JournalStatus::Forked {
                        fork_seq: expected_seq,
                        fork_point: cur_id,
                        proof,
                    },
                    applied_entries: applied,
                    ignored_unauthorized,
                });
            }
        }
    }

    if let Some(target) = latest_id
        && !reached_latest
    {
        return Err(JournalError::LatestIdNotFound(*target));
    }

    if let Some(hw) = local_high_water {
        if cur_seq < hw.seq {
            return Err(JournalError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: format!(
                    "observed head seq {cur_seq} is behind pinned seq {}",
                    hw.seq
                ),
            });
        }
        // Whenever auditing from genesis or resuming from a checkpoint at or behind
        // `hw.seq`, the pinned entry and accumulator must be observed and matched.
        // Only a quorum-attested checkpoint strictly ahead of `hw.seq` cannot
        // observe `hw.seq` in the tail.
        let must_observe_hw = match verified_mode {
            VerificationMode::FullChainVerified => true,
            VerificationMode::CheckpointTrusted { checkpoint_seq, .. } => checkpoint_seq <= hw.seq,
        };
        if must_observe_hw && !hw_matched {
            return Err(JournalError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: "pinned high-water entry not found on chain".to_owned(),
            });
        }
    }

    let status = if cur_seq == 0 {
        JournalStatus::Empty
    } else {
        JournalStatus::Clean {
            head_seq: cur_seq,
            heads: vec![cur_id],
            chain_acc_hash: chain_acc,
            verified_mode,
        }
    };

    Ok(JournalReplayResult {
        journal_id: genesis.id,
        status,
        applied_entries: applied,
        ignored_unauthorized,
    })
}

/// Fold a [`JournalMode::CausalDag`] journal from `genesis` and `entries`.
///
/// - Filters out unauthorized entries (counting them in `ignored_unauthorized`).
/// - Detects same-author equivocation (two distinct entries by the same signer
///   at the same `seq`) and freezes cleanly with [`JournalStatus::Forked`].
/// - Admits concurrent branches from *distinct* authorized writers sharing
///   predecessors, ordering them deterministically by `(causal_depth, BLAKE3(EnvelopeId))`.
pub fn fold_causal_dag(
    genesis: &OpenedJournalGenesis,
    entries: &[OpenedJournalEntry],
    latest_id: Option<&EnvelopeId>,
    local_high_water: Option<&JournalHighWater>,
) -> Result<JournalReplayResult, JournalError> {
    if genesis.genesis.mode != JournalMode::CausalDag {
        return Err(JournalError::ModeMismatch);
    }

    let writer_set = &genesis.genesis.initial_writer_set;
    let mut authorized: BTreeMap<[u8; DIGEST_BYTES], &OpenedJournalEntry> = BTreeMap::new();
    let mut by_author_seq: BTreeMap<([u8; 32], u64), Vec<&OpenedJournalEntry>> = BTreeMap::new();
    let mut ignored_unauthorized = 0usize;

    for opened in entries {
        if opened.entry.journal_id != genesis.id {
            continue;
        }
        if !writer_set.contains(opened.signer_key())
            || opened.entry.writer_set_epoch != writer_set.epoch
        {
            ignored_unauthorized += 1;
            continue;
        }
        if opened
            .entry
            .validate_for_mode(JournalMode::CausalDag)
            .is_err()
        {
            continue;
        }
        let digest = *opened.id.content_id().digest();
        if authorized.insert(digest, opened).is_none() {
            by_author_seq
                .entry((*opened.signer_key(), opened.entry.seq))
                .or_default()
                .push(opened);
        }
    }

    // Check for same-author equivocation (same signer + same seq, distinct IDs).
    for ((signer, seq), group) in &by_author_seq {
        if group.len() > 1 {
            let mut sorted = group.clone();
            sorted.sort_by_key(|e| *e.id.content_id().digest());
            let proof =
                JournalForkProof::canonical(genesis.id, *signer, *seq, sorted[0].id, sorted[1].id);
            let fork_point = sorted[0].entry.prev[0];
            return Ok(JournalReplayResult {
                journal_id: genesis.id,
                status: JournalStatus::Forked {
                    fork_seq: *seq,
                    fork_point,
                    proof,
                },
                applied_entries: Vec::new(),
                ignored_unauthorized,
            });
        }
    }

    // Topological causal-depth resolution from genesis.
    let genesis_digest = *genesis.id.content_id().digest();
    let mut depth: BTreeMap<[u8; DIGEST_BYTES], u64> = BTreeMap::new();
    depth.insert(genesis_digest, 0);

    let mut remaining: BTreeSet<[u8; DIGEST_BYTES]> = authorized.keys().copied().collect();
    loop {
        let mut progressed = false;
        let ready: Vec<([u8; DIGEST_BYTES], u64)> = remaining
            .iter()
            .filter_map(|digest| {
                let entry = authorized[digest];
                let mut max_parent = 0u64;
                for p in &entry.entry.prev {
                    let pd = p.content_id().digest();
                    let d = depth.get(pd)?;
                    if *d > max_parent {
                        max_parent = *d;
                    }
                }
                Some((*digest, max_parent + 1))
            })
            .collect();

        for (digest, d) in ready {
            depth.insert(digest, d);
            remaining.remove(&digest);
            progressed = true;
        }
        if !progressed {
            break;
        }
    }

    // Order admitted entries deterministically by `(causal_depth, BLAKE3(EnvelopeId))`.
    let mut ordered: Vec<(u64, [u8; DIGEST_BYTES], &OpenedJournalEntry)> = depth
        .iter()
        .filter_map(|(digest, d)| {
            authorized
                .get(digest)
                .map(|entry| (*d, *blake3::hash(digest).as_bytes(), *entry))
        })
        .collect();
    ordered.sort_by_key(|(d, hash_key, _)| (*d, *hash_key));

    // Identify causal heads (admitted entries never referenced as `prev` by another admitted entry).
    let mut referenced_as_prev: BTreeSet<[u8; DIGEST_BYTES]> = BTreeSet::new();
    for (_, _, entry) in &ordered {
        for p in &entry.entry.prev {
            referenced_as_prev.insert(*p.content_id().digest());
        }
    }

    let mut applied = Vec::with_capacity(ordered.len());
    let mut chain_acc = genesis_chain_acc(&genesis.id);
    let mut max_depth = 0u64;
    let mut found_latest = latest_id.is_some_and(|t| *t == genesis.id);

    for (d, _, entry) in &ordered {
        if *d > max_depth {
            max_depth = *d;
        }
        chain_acc = advance_chain_acc(&chain_acc, &entry.id);
        applied.push((*entry).clone());
        if latest_id.is_some_and(|t| *t == entry.id) {
            found_latest = true;
        }
    }

    if let Some(target) = latest_id
        && !found_latest
    {
        return Err(JournalError::LatestIdNotFound(*target));
    }

    let heads: Vec<EnvelopeId> = ordered
        .iter()
        .filter(|(_, _, entry)| !referenced_as_prev.contains(entry.id.content_id().digest()))
        .map(|(_, _, entry)| entry.id)
        .collect();

    if let Some(hw) = local_high_water {
        if max_depth < hw.seq {
            return Err(JournalError::RollbackDetected {
                pinned_seq: hw.seq,
                detail: format!("causal depth {max_depth} is behind pinned seq {}", hw.seq),
            });
        }
        if hw.seq == 0 {
            if hw.entry_id != genesis.id || hw.chain_acc_hash != genesis_chain_acc(&genesis.id) {
                return Err(JournalError::RollbackDetected {
                    pinned_seq: 0,
                    detail: "pinned genesis high-water disagrees with journal genesis".to_owned(),
                });
            }
        } else {
            let hw_digest = hw.entry_id.content_id().digest();
            let Some(&pinned_depth) = depth.get(hw_digest) else {
                return Err(JournalError::RollbackDetected {
                    pinned_seq: hw.seq,
                    detail: "pinned high-water entry not found in admitted causal DAG".to_owned(),
                });
            };
            if authorized
                .get(hw_digest)
                .is_none_or(|e| e.id != hw.entry_id)
            {
                return Err(JournalError::RollbackDetected {
                    pinned_seq: hw.seq,
                    detail: "pinned high-water entry ID disagrees with admitted DAG entry"
                        .to_owned(),
                });
            }
            if pinned_depth != hw.seq {
                return Err(JournalError::RollbackDetected {
                    pinned_seq: hw.seq,
                    detail: format!(
                        "pinned high-water entry has causal depth {pinned_depth}, expected {}",
                        hw.seq
                    ),
                });
            }
            if max_depth == hw.seq
                && heads.as_slice() == [hw.entry_id]
                && chain_acc != hw.chain_acc_hash
            {
                return Err(JournalError::RollbackDetected {
                    pinned_seq: hw.seq,
                    detail: "causal DAG accumulator at pinned high-water disagrees with local pin"
                        .to_owned(),
                });
            }
        }
    }

    let status = if applied.is_empty() {
        JournalStatus::Empty
    } else {
        JournalStatus::Clean {
            head_seq: max_depth,
            heads,
            chain_acc_hash: chain_acc,
            verified_mode: VerificationMode::FullChainVerified,
        }
    };

    Ok(JournalReplayResult {
        journal_id: genesis.id,
        status,
        applied_entries: applied,
        ignored_unauthorized,
    })
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

pub(crate) fn witness_preimage(checkpoint_digest: &[u8; DIGEST_BYTES]) -> Vec<u8> {
    let mut out = Vec::with_capacity(WITNESS_ATTESTATION_DOMAIN.len() + DIGEST_BYTES);
    out.extend_from_slice(WITNESS_ATTESTATION_DOMAIN);
    out.extend_from_slice(checkpoint_digest);
    out
}

fn check_non_empty_scope(value: &str, field: &'static str) -> Result<(), JournalError> {
    if value.trim().is_empty() || value.len() > 256 {
        return Err(JournalError::InvalidField {
            field,
            detail: "scope identifier must be 1..=256 non-blank bytes".to_owned(),
        });
    }
    Ok(())
}

fn expect_map<'a>(
    value: &'a Value,
    ctx: &'static str,
) -> Result<&'a [(Value, Value)], JournalError> {
    match value {
        Value::Map(entries) => Ok(entries.as_slice()),
        _ => Err(JournalError::InvalidField {
            field: ctx,
            detail: "expected CBOR map".to_owned(),
        }),
    }
}

fn check_allowed_keys(
    map: &[(Value, Value)],
    allowed: &[&str],
    ctx: &'static str,
) -> Result<(), JournalError> {
    for (k, _) in map {
        let Value::Text(name) = k else {
            return Err(JournalError::InvalidField {
                field: ctx,
                detail: "map keys must be UTF-8 text".to_owned(),
            });
        };
        if !allowed.contains(&name.as_str()) {
            return Err(JournalError::Cbor(CborError::UnknownCriticalField {
                field: name.clone(),
            }));
        }
    }
    Ok(())
}

fn find_field<'a>(map: &'a [(Value, Value)], key: &str) -> Option<&'a Value> {
    map.iter().find_map(|(k, v)| match k {
        Value::Text(name) if name == key => Some(v),
        _ => None,
    })
}

fn req_field<'a>(map: &'a [(Value, Value)], key: &'static str) -> Result<&'a Value, JournalError> {
    find_field(map, key).ok_or_else(|| JournalError::InvalidField {
        field: key,
        detail: "missing required field".to_owned(),
    })
}

fn get_req_text<'a>(map: &'a [(Value, Value)], key: &'static str) -> Result<&'a str, JournalError> {
    match req_field(map, key)? {
        Value::Text(s) => Ok(s.as_str()),
        _ => Err(JournalError::InvalidField {
            field: key,
            detail: "expected UTF-8 text".to_owned(),
        }),
    }
}

fn get_req_u64(map: &[(Value, Value)], key: &'static str) -> Result<u64, JournalError> {
    expect_u64(req_field(map, key)?, key)
}

fn get_req_array<'a>(
    map: &'a [(Value, Value)],
    key: &'static str,
) -> Result<&'a [Value], JournalError> {
    match req_field(map, key)? {
        Value::Array(items) => Ok(items.as_slice()),
        _ => Err(JournalError::InvalidField {
            field: key,
            detail: "expected CBOR array".to_owned(),
        }),
    }
}

fn get_req_bytes_32(
    map: &[(Value, Value)],
    key: &'static str,
) -> Result<[u8; DIGEST_BYTES], JournalError> {
    expect_bytes_32(req_field(map, key)?, key)
}

fn expect_u64(value: &Value, field: &'static str) -> Result<u64, JournalError> {
    match value {
        Value::UInt(n) => Ok(*n),
        _ => Err(JournalError::InvalidField {
            field,
            detail: "expected unsigned integer".to_owned(),
        }),
    }
}

fn expect_bytes_32(value: &Value, field: &'static str) -> Result<[u8; DIGEST_BYTES], JournalError> {
    match value {
        Value::Bytes(bytes) => <[u8; DIGEST_BYTES]>::try_from(bytes.as_slice()).map_err(|_err| {
            JournalError::InvalidField {
                field,
                detail: format!("expected {DIGEST_BYTES} bytes, got {}", bytes.len()),
            }
        }),
        _ => Err(JournalError::InvalidField {
            field,
            detail: "expected byte string".to_owned(),
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::content_id::raw_content_id;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn inline_cbor_text(s: &str) -> JournalPayload {
        JournalPayload::InlineCbor(encode_canonical(&Value::Text(s.to_owned())).unwrap())
    }

    #[test]
    fn strict_chain_fold_equivocation_freeze_and_unauthorized_filter() {
        let writer = key(1);
        let attacker = key(99);
        let graph = LogicalGraphId::new([7u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "world-1".to_owned(),
                run_id: "run-1".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"app-module-v1"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 5,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("step 1"),
        }
        .sign_checked(
            graph,
            "ctx",
            "writer",
            &writer,
            JournalMode::StrictChain,
            &genesis.genesis.initial_writer_set,
        )
        .unwrap();

        // Unauthorized attacker entry pointing to e1 is ignored cleanly.
        let spam = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("spam"),
        }
        .sign(graph, "ctx", "attacker", &attacker)
        .unwrap();

        let clean = fold_strict_chain(
            &genesis,
            &[e1.clone(), spam],
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        )
        .unwrap();
        assert_eq!(clean.ignored_unauthorized, 1);
        assert_eq!(clean.applied_entries.len(), 1);
        assert!(matches!(
            clean.status,
            JournalStatus::Clean { head_seq: 1, .. }
        ));

        // Authorized equivocation at seq=2 produces deterministic JournalForkProof & freezes at e1!
        let e2a = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("branch A"),
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        let e2b = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("branch B"),
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();

        let forked = fold_strict_chain(
            &genesis,
            &[e1.clone(), e2a, e2b],
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        )
        .unwrap();
        match forked.status {
            JournalStatus::Forked {
                fork_seq,
                fork_point,
                proof,
            } => {
                assert_eq!(fork_seq, 2);
                assert_eq!(fork_point, e1.id);
                assert!(proof.entry_a.content_id().digest() < proof.entry_b.content_id().digest());
                assert_eq!(forked.applied_entries.len(), 1);
            }
            other => panic!("expected Forked, got {other:?}"),
        }
    }

    #[test]
    fn causal_dag_merges_concurrent_writers_and_freezes_same_author_equivocation() {
        let writer_a = key(10);
        let writer_b = key(11);
        let graph = LogicalGraphId::new([8u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::Session {
                session_id: "sess-1".to_owned(),
            },
            mode: JournalMode::CausalDag,
            app_module_hash: raw_content_id(b"app-dag"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([
                    writer_a.verifying_key().to_bytes(),
                    writer_b.verifying_key().to_bytes(),
                ]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 10,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();

        let ea = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("from A"),
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();

        let eb = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("from B"),
        }
        .sign(graph, "ctx", "b", &writer_b)
        .unwrap();

        let merge = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![ea.id, eb.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("merge"),
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();

        let res = fold_causal_dag(
            &genesis,
            &[ea.clone(), eb.clone(), merge.clone()],
            None,
            None,
        )
        .unwrap();
        assert_eq!(res.applied_entries.len(), 3);
        assert!(matches!(
            res.status,
            JournalStatus::Clean { head_seq: 2, ref heads, .. } if heads == &vec![merge.id]
        ));

        // Same author A equivocating at seq=1 still produces Forked!
        let ea_evil = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("from A equivocation"),
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();
        let forked = fold_causal_dag(&genesis, &[ea, ea_evil, eb], None, None).unwrap();
        assert!(matches!(
            forked.status,
            JournalStatus::Forked { fork_seq: 1, .. }
        ));
    }

    #[test]
    fn rejects_oversized_inline_payload_and_bad_skip_links() {
        let writer = key(20);
        let graph = LogicalGraphId::new([3u8; 32]);
        let jid = EnvelopeId::from_content_id(raw_content_id(b"genesis"));

        let oversized = JournalEntry {
            journal_id: jid,
            seq: 1,
            prev: vec![jid],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: JournalPayload::InlineCbor(vec![0u8; MAX_INLINE_PAYLOAD_BYTES + 1]),
        };
        assert!(matches!(
            oversized.sign(graph, "ctx", "w", &writer),
            Err(JournalError::PayloadTooLarge { .. })
        ));

        // Non-power-of-2 skip_prev stride (5 - 2 = 3) must be refused.
        let bad_skip = JournalEntry {
            journal_id: jid,
            seq: 5,
            prev: vec![EnvelopeId::from_content_id(raw_content_id(b"e4"))],
            skip_prev: Some((2, EnvelopeId::from_content_id(raw_content_id(b"e2")))),
            writer_set_epoch: 0,
            payload: inline_cbor_text("ok"),
        };
        assert!(matches!(
            bad_skip.sign(graph, "ctx", "w", &writer),
            Err(JournalError::InvalidSkipLink {
                seq: 5,
                skip_seq: 2
            })
        ));
    }

    #[test]
    fn expected_skip_target_is_always_power_of_two_stride() {
        assert_eq!(expected_skip_target(1), None);
        assert_eq!(expected_skip_target(2), None);
        for seq in 3..=256u64 {
            let target = expected_skip_target(seq).unwrap();
            assert!(target >= 1 && target < seq);
            assert!((seq - target).is_power_of_two());
        }
    }

    #[test]
    fn strict_chain_trusted_quorum_high_water_pin_enforced() {
        let writer = key(31);
        let w1 = key(32);
        let w2 = key(33);
        let graph = LogicalGraphId::new([11u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w-hw".to_owned(),
                run_id: "r-hw".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"mod-hw"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 1,
                quorum_m: 2,
                witness_keys: BTreeSet::from([
                    w1.verifying_key().to_bytes(),
                    w2.verifying_key().to_bytes(),
                ]),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let e1_honest = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("honest-1"),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e2_honest = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1_honest.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("honest-2"),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e1_evil = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("evil-1"),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();
        let e2_evil = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1_honest.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("evil-2"),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let acc0 = genesis_chain_acc(&genesis.id);
        let acc1_honest = advance_chain_acc(&acc0, &e1_honest.id);
        let acc2_honest = advance_chain_acc(&acc1_honest, &e2_honest.id);
        let acc1_evil = advance_chain_acc(&acc0, &e1_evil.id);

        let sign_cp = |seq: u64,
                       entry_id: EnvelopeId,
                       acc: [u8; 32],
                       prev_cp: Option<EnvelopeId>|
         -> OpenedJournalCheckpoint {
            let mut cp = JournalCheckpoint {
                journal_id: genesis.id,
                checkpoint_seq: seq,
                entry_id,
                chain_acc_hash: acc,
                prev_checkpoint_id: prev_cp,
                state_snapshot: None,
                witness_sigs: vec![],
            };
            let digest = cp.attestation_digest();
            cp.witness_sigs.push(WitnessAttestation::sign(&w1, &digest));
            cp.witness_sigs.push(WitnessAttestation::sign(&w2, &digest));
            cp.sign(graph, "ctx", "w", &writer).unwrap()
        };

        let hw1 = JournalHighWater {
            seq: 1,
            entry_id: e1_honest.id,
            chain_acc_hash: acc1_honest,
        };
        let cp_evil_1 = sign_cp(1, e1_evil.id, acc1_evil, None);
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[],
                None,
                Some(&cp_evil_1),
                Some(&hw1),
                CheckpointTrustPolicy::TrustedQuorum
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));

        let mut bad_acc = acc1_honest;
        bad_acc[0] ^= 0xff;
        let cp_bad_acc_1 = sign_cp(1, e1_honest.id, bad_acc, None);
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[],
                None,
                Some(&cp_bad_acc_1),
                Some(&hw1),
                CheckpointTrustPolicy::TrustedQuorum
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));

        // checkpoint_seq < hw.seq: must observe and match hw2 in tail
        let hw2 = JournalHighWater {
            seq: 2,
            entry_id: e2_honest.id,
            chain_acc_hash: acc2_honest,
        };
        let cp_honest_1 = sign_cp(1, e1_honest.id, acc1_honest, None);
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[e2_evil],
                None,
                Some(&cp_honest_1),
                Some(&hw2),
                CheckpointTrustPolicy::TrustedQuorum
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 2, .. })
        ));
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[],
                None,
                Some(&cp_honest_1),
                Some(&hw2),
                CheckpointTrustPolicy::TrustedQuorum
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 2, .. })
        ));
        let ok_resume = fold_strict_chain(
            &genesis,
            std::slice::from_ref(&e2_honest),
            None,
            Some(&cp_honest_1),
            Some(&hw2),
            CheckpointTrustPolicy::TrustedQuorum,
        )
        .unwrap();
        assert!(matches!(
            ok_resume.status,
            JournalStatus::Clean {
                head_seq: 2,
                verified_mode: VerificationMode::CheckpointTrusted {
                    checkpoint_seq: 1,
                    ..
                },
                ..
            }
        ));

        // checkpoint_seq > hw.seq still fast-resumes cleanly
        let cp_honest_2 = sign_cp(2, e2_honest.id, acc2_honest, Some(cp_honest_1.id));
        let ok_ahead = fold_strict_chain(
            &genesis,
            &[],
            None,
            Some(&cp_honest_2),
            Some(&hw1),
            CheckpointTrustPolicy::TrustedQuorum,
        )
        .unwrap();
        assert!(matches!(
            ok_ahead.status,
            JournalStatus::Clean { head_seq: 2, .. }
        ));

        // FullChainOnly with mismatched genesis pin (seq=0) fails closed
        let hw0_bad = JournalHighWater {
            seq: 0,
            entry_id: e1_evil.id,
            chain_acc_hash: acc0,
        };
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[e1_honest],
                None,
                None,
                Some(&hw0_bad),
                CheckpointTrustPolicy::FullChainOnly
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 0, .. })
        ));
    }

    #[test]
    fn causal_dag_high_water_enforces_presence_depth_and_allows_concurrent_growth() {
        let writer_a = key(41);
        let writer_b = key(42);
        let graph = LogicalGraphId::new([12u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "w-dag-hw".to_owned(),
                run_id: "r-dag-hw".to_owned(),
            },
            mode: JournalMode::CausalDag,
            app_module_hash: raw_content_id(b"mod-dag-hw"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([
                    writer_a.verifying_key().to_bytes(),
                    writer_b.verifying_key().to_bytes(),
                ]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 10,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();

        let ea = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("a1"),
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();
        let eb = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("b1"),
        }
        .sign(graph, "ctx", "b", &writer_b)
        .unwrap();
        let merge = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![ea.id, eb.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("merge"),
        }
        .sign(graph, "ctx", "a", &writer_a)
        .unwrap();

        let res_a = fold_causal_dag(&genesis, std::slice::from_ref(&ea), None, None).unwrap();
        let JournalStatus::Clean {
            chain_acc_hash: acc_a,
            ..
        } = res_a.status
        else {
            panic!("expected Clean status");
        };
        let hw_a = JournalHighWater {
            seq: 1,
            entry_id: ea.id,
            chain_acc_hash: acc_a,
        };

        // Conflicting history [eb] at same depth omits pinned ea -> RollbackDetected
        assert!(matches!(
            fold_causal_dag(&genesis, std::slice::from_ref(&eb), None, Some(&hw_a)),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));

        // Mismatched seq or wrong chain_acc on exact pinned state -> RollbackDetected
        let hw_bad_seq0 = JournalHighWater {
            seq: 0,
            entry_id: ea.id,
            chain_acc_hash: acc_a,
        };
        assert!(matches!(
            fold_causal_dag(
                &genesis,
                std::slice::from_ref(&ea),
                None,
                Some(&hw_bad_seq0)
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 0, .. })
        ));
        let hw_bad_seq2 = JournalHighWater {
            seq: 2,
            entry_id: ea.id,
            chain_acc_hash: acc_a,
        };
        assert!(matches!(
            fold_causal_dag(
                &genesis,
                std::slice::from_ref(&ea),
                None,
                Some(&hw_bad_seq2)
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 2, .. })
        ));
        let mut wrong_acc = acc_a;
        wrong_acc[0] ^= 0x55;
        let hw_bad_acc = JournalHighWater {
            seq: 1,
            entry_id: ea.id,
            chain_acc_hash: wrong_acc,
        };
        assert!(matches!(
            fold_causal_dag(&genesis, std::slice::from_ref(&ea), None, Some(&hw_bad_acc)),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));

        // Valid concurrent growth [ea, eb] succeeds with 2 heads
        let res_both =
            fold_causal_dag(&genesis, &[ea.clone(), eb.clone()], None, Some(&hw_a)).unwrap();
        let JournalStatus::Clean {
            head_seq: both_seq,
            heads: both_heads,
            chain_acc_hash: acc_both,
            ..
        } = res_both.status
        else {
            panic!("expected Clean status for concurrent growth");
        };
        assert_eq!(both_seq, 1);
        assert_eq!(both_heads.len(), 2);

        // Valid merge growth [ea, eb, merge] succeeds with head_seq = 2
        let res_merge =
            fold_causal_dag(&genesis, &[ea.clone(), eb, merge], None, Some(&hw_a)).unwrap();
        assert!(matches!(
            res_merge.status,
            JournalStatus::Clean { head_seq: 2, .. }
        ));

        // Hub omitting concurrent branch eb after pin on [ea, eb] -> RollbackDetected
        let hw_both = JournalHighWater {
            seq: 1,
            entry_id: ea.id,
            chain_acc_hash: acc_both,
        };
        assert!(matches!(
            fold_causal_dag(&genesis, &[ea], None, Some(&hw_both)),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));
    }

    #[test]
    fn checkpoint_validate_rejects_non_raw_blake3_prev_and_snapshot() {
        let writer = key(51);
        let graph = LogicalGraphId::new([13u8; 32]);
        let jid = EnvelopeId::from_content_id(raw_content_id(b"j-prof"));
        let eid = EnvelopeId::from_content_id(raw_content_id(b"e-prof"));
        let bad_env = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::AtlasChunkSha256Utf8,
            [0x42; 32],
        ));

        let bad_prev = JournalCheckpoint {
            journal_id: jid,
            checkpoint_seq: 1,
            entry_id: eid,
            chain_acc_hash: [1u8; 32],
            prev_checkpoint_id: Some(bad_env),
            state_snapshot: None,
            witness_sigs: vec![],
        };
        assert!(matches!(
            bad_prev.validate(),
            Err(JournalError::InvalidField {
                field: "prev_checkpoint_id",
                ..
            })
        ));
        assert!(matches!(
            bad_prev.sign(graph, "ctx", "w", &writer),
            Err(JournalError::InvalidField {
                field: "prev_checkpoint_id",
                ..
            })
        ));

        let bad_snap = JournalCheckpoint {
            journal_id: jid,
            checkpoint_seq: 1,
            entry_id: eid,
            chain_acc_hash: [1u8; 32],
            prev_checkpoint_id: None,
            state_snapshot: Some(bad_env),
            witness_sigs: vec![],
        };
        assert!(matches!(
            bad_snap.validate(),
            Err(JournalError::InvalidField {
                field: "state_snapshot",
                ..
            })
        ));
        assert!(matches!(
            bad_snap.sign(graph, "ctx", "w", &writer),
            Err(JournalError::InvalidField {
                field: "state_snapshot",
                ..
            })
        ));
    }

    #[test]
    fn quorum_zero_rejects_unauthenticated_checkpoint_and_preserves_hw() {
        let writer = key(61);
        let stranger = key(62);
        let graph = LogicalGraphId::new([14u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::Session {
                session_id: "quorum-zero".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: raw_content_id(b"mod-q0"),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 100,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor_text("honest-input"),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let honest_fold = fold_strict_chain(
            &genesis,
            std::slice::from_ref(&e1),
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        )
        .unwrap();
        let JournalStatus::Clean {
            head_seq: 1,
            chain_acc_hash: acc1,
            ..
        } = honest_fold.status
        else {
            panic!("expected Clean status at seq 1");
        };
        let hw1 = JournalHighWater {
            seq: 1,
            entry_id: e1.id,
            chain_acc_hash: acc1,
        };

        let forged_cp = JournalCheckpoint {
            journal_id: genesis.id,
            checkpoint_seq: 999,
            entry_id: EnvelopeId::from_content_id(raw_content_id(b"stranger-forged-head")),
            prev_checkpoint_id: None,
            chain_acc_hash: [0xDE; 32],
            state_snapshot: None,
            witness_sigs: vec![],
        }
        .sign(graph, "ctx", "attacker", &stranger)
        .unwrap();

        assert!(matches!(
            verify_checkpoint_attestations(&forged_cp, &genesis),
            Err(JournalError::InsufficientQuorum {
                required: 1,
                verified: 0,
            })
        ));
        assert!(matches!(
            verify_checkpoint_chain(std::slice::from_ref(&forged_cp), &genesis),
            Err(JournalError::InsufficientQuorum {
                required: 1,
                verified: 0,
            })
        ));
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                std::slice::from_ref(&e1),
                None,
                Some(&forged_cp),
                Some(&hw1),
                CheckpointTrustPolicy::TrustedQuorum,
            ),
            Err(JournalError::InsufficientQuorum {
                required: 1,
                verified: 0,
            })
        ));

        // High-water pin remains enforced when folding without the forged checkpoint.
        let clean_with_hw = fold_strict_chain(
            &genesis,
            std::slice::from_ref(&e1),
            None,
            None,
            Some(&hw1),
            CheckpointTrustPolicy::TrustedQuorum,
        )
        .unwrap();
        assert!(matches!(
            clean_with_hw.status,
            JournalStatus::Clean {
                head_seq: 1,
                verified_mode: VerificationMode::FullChainVerified,
                ..
            }
        ));
        assert!(matches!(
            fold_strict_chain(
                &genesis,
                &[],
                None,
                None,
                Some(&hw1),
                CheckpointTrustPolicy::TrustedQuorum,
            ),
            Err(JournalError::RollbackDetected { pinned_seq: 1, .. })
        ));
    }
}
