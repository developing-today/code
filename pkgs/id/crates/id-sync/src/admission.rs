//! Sync-side retained-data ingress through the fixed admission pipeline
//! (issue #10192, slice 9110-06; design:
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/crosscut/versioned-design.md`,
//! "Operation pipeline (mandatory ordering)").
//!
//! # Carrier contract
//!
//! An inbound sync payload travels as a [`SignedEnvelope`] whose
//! payload is one chain event's canonical bytes — exactly the bytes
//! [`chain::decode`] accepts — with domain [`SYNC_DOMAIN`] and
//! context equal to the authenticated tenant scope. The envelope is
//! signed by the authenticated sending peer, which need not be the
//! event's author: a peer may relay events other authors wrote
//! (issue #17198, recorded decision). The two signatures are
//! verified independently. The fixed gate verifies the envelope's
//! signature and binds its signer to a registered key and to the
//! authenticated principal; [`chain::decode`] verifies the chain
//! author's signature over the event bytes. This adapter adds the
//! carried object's semantics as part of the same fixed gate, before
//! any hook runs.
//!
//! # Federation composition
//!
//! The carrier check consults the B02 emergency revocation registry
//! ([`RevocationRegistry::admission_decision`]) for both keys: the
//! sending peer's envelope key and the event author's key. A key or
//! peer the registry blocks at admission time is a gate refusal — no
//! hook runs, no ledger entry is made. Relay authority dies with the
//! author's key: a peer in good standing cannot carry events by a
//! revoked author. This adapter mints no second
//! replay ledger of its own: operation-idempotency is the injected
//! pipeline ledger's binding, and content-idempotency is the
//! receiving store's ingest decision (a duplicate presentation
//! commits as a duplicate, resolved by readback). The B03
//! windowed-freshness evaluation stays at the log-sync session
//! layer that owns presentation timing (P-SY-01); this adapter
//! defers to it rather than duplicating a freshness ledger.
//!
//! # Ordering
//!
//! [`SyncAdmission::admit`] runs, in the design's mandatory order:
//!
//! 1. **Carrier gate** — the envelope's domain, the payload's chain
//!    decode (which verifies the author's signature), and the B02
//!    revocation consult for the sending peer and the author. A
//!    failure here is a gate refusal: no hook runs, no ledger entry
//!    is made, and nothing reaches the store.
//! 2. **Pipeline** — [`AdmissionPipeline::run`]: the fixed envelope
//!    gate, the replay ledger, deterministically ordered prepare
//!    hooks, commit-time reauthorization, the commit step, and
//!    at-least-once outbox delivery.
//! 3. **Commit** — the commit step presents the admitted payload to
//!    the receiving store's ingest path (the P-SY-01 contract: sync
//!    retains through the store's ingest, never beside it). The
//!    store's decision — accepted, voided, duplicate, waiting,
//!    fork, or refused — is a *decided* outcome of the admission,
//!    so the commit step succeeds and the pipeline records the
//!    operation committed. Only a store *error* (a redb or
//!    corruption failure, whose outcome is genuinely unknown)
//!    fails the commit step, leaving the operation resumable in
//!    the ledger.
//!
//! # Durable construction
//!
//! [`SyncAdmission::durable`] builds the adapter's pipeline over
//! the durable id-store adapters of issue #17179 —
//! [`FileOperationLedger`] and [`FileOutboxJournal`] under one
//! directory — so replay/idempotency state and pending outbox
//! deliveries survive a process restart on the sync path exactly
//! as they do on the local paths. Commit-time reauthorization
//! durability composes the same way: wrap the caller's
//! reauthorizer in id-store's `DurableEpochReauthorizer` over a
//! [`FilePolicyEpochSource`] before handing it to the builder.
//!
//! # What this slice does not do
//!
//! The live log-sync receiver still takes raw sync bytes: routing
//! it through this adapter needs the envelope-carrying producer
//! path (the p2panda log-sync transport carries raw chain-event
//! headers, not [`SYNC_DOMAIN`] carriers), which is the remaining
//! follow-on of issue #17198. The inventory
//! (`pkgs/id/tests/operation-path-inventory.md`, P-SY-01) records
//! the pipeline-backed entry point and keeps the row `partial`
//! until the receiver migrates.
//!
//! [`SignedEnvelope`]: id_core::signed_envelope::Envelope
//! [`chain::decode`]: id_store::chain::decode
//! [`OperationLedger`]: id_store::admission::OperationLedger
//! [`OutboxJournal`]: id_store::admission::OutboxJournal
//! [`Reauthorizer`]: id_store::admission::Reauthorizer
//! [`FileOperationLedger`]: id_store::admission::FileOperationLedger
//! [`FileOutboxJournal`]: id_store::admission::FileOutboxJournal
//! [`FilePolicyEpochSource`]: id_store::admission::FilePolicyEpochSource

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{
    AdmissionClaims, AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, OutboxHook, PipelineOutcome, PrepareHook, QueuedOperation,
    Reauthorizer,
};
use id_store::chain::{self, Event};
use id_store::store_traits::{EventStoreBackend, SharedEventStore};

use crate::bridge::{
    BridgeLimits, BridgeStore, VerifiedBridgeBatchReceipt, body_hash_hex, decode_batch,
};
use crate::federation::slices::b02_key_revocation::{Decision, DenyReason, RevocationRegistry};
use crate::hex::{hex_encode, hex_to_array};

/// Signing domain of the sync carrier envelope: the payload of an
/// envelope in this domain is one sync event's canonical bytes.
pub const SYNC_DOMAIN: &str = "id/sync";

/// The id-sync retained-data ingress path, routed through the fixed
/// admission pipeline. The pipeline (gate, reauthorizer, ledger,
/// journal, hooks) is supplied by the caller, already built, and the
/// B02 revocation registry is shared with the federation emergency
/// path; this adapter owns only the carrier contract — envelope
/// domain, payload decode, revocation consult for peer and author — and
/// the commit step that presents the admitted event to the
/// receiving store.
pub struct SyncAdmission {
    pipeline: AdmissionPipeline,
    revocations: Arc<Mutex<RevocationRegistry>>,
}

impl std::fmt::Debug for SyncAdmission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncAdmission").finish_non_exhaustive()
    }
}

impl SyncAdmission {
    /// An admission adapter over a ready pipeline and the shared B02
    /// revocation registry. The pipeline's gate policy must admit
    /// [`SYNC_DOMAIN`]; the adapter refuses any other domain as part
    /// of its carrier check.
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline, revocations: Arc<Mutex<RevocationRegistry>>) -> Self {
        Self {
            pipeline,
            revocations,
        }
    }

    /// Builds an adapter whose pipeline persists under `dir`
    /// (issue #17198, on the durable adapters of issue #17179):
    /// the operation ledger at `dir/admission-ledger` and the
    /// outbox journal at `dir/admission-outbox`, both append-only
    /// logs that fold on read, so an operation committed before
    /// a restart resolves as already committed after it — the
    /// commit step never re-runs, and a pending outbox delivery
    /// is still pending for retry. The files are created lazily
    /// on first use; a missing file is the empty state, and a
    /// corrupt one halts fail-closed (see the adapters' docs).
    ///
    /// `gate`'s policy must admit [`SYNC_DOMAIN`], as with
    /// [`Self::new`]. For commit-time reauthorization that also
    /// survives restarts, wrap `reauthorizer` in id-store's
    /// `DurableEpochReauthorizer` over a `FilePolicyEpochSource`
    /// (conventionally at `dir/policy-epoch`) before calling
    /// this builder.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline, revocations)
    }

    /// The pipeline this adapter runs operations through, for hook
    /// registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits one inbound sync event through the fixed pipeline and
    /// presents it to `store`.
    ///
    /// `operation_id` binds the caller, tenant, peer and envelope
    /// together for replay/idempotency; `envelope` carries the sync
    /// bytes under the carrier contract; `context` is the
    /// authenticated tenant/scope context whose principal is the
    /// presenting peer for the B02 consult; `now_ms` is the store's
    /// clock and the revocation instant. The store's decision is
    /// returned in the outcome; a duplicate or waiting event is a
    /// decided outcome, not a commit failure.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection`] naming the stage that refused: the
    /// carrier gate (an envelope that is not a sync carrier, a
    /// payload that is not a chain event, or a peer key, peer or
    /// author key the B02 registry blocks),
    /// the pipeline gate, replay, prepare (veto or contract),
    /// reauthorization, or a commit step the store failed with an
    /// unknown outcome.
    pub fn admit(
        &self,
        store: &mut EventStore,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<SyncAdmissionOutcome, LifecycleRejection> {
        self.admit_with_commit(
            operation_id,
            envelope,
            context,
            now_ms,
            |payload, now_ms| {
                store
                    .ingest_with_body(payload, None, now_ms)
                    .map_err(|error| error.to_string())
            },
        )
    }

    /// Admits one inbound sync event into a shared generic store. The
    /// admission pipeline runs without holding the store lock; only its
    /// commit step calls [`SharedEventStore::ingest`], which takes the
    /// write lock for the actual event-store decision. This is the
    /// receiver-side seam for `log_sync`'s `SharedEventStore<S>`.
    pub fn admit_shared<S: EventStoreBackend>(
        &self,
        store: &SharedEventStore<S>,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<SyncAdmissionOutcome, LifecycleRejection> {
        self.admit_with_commit(
            operation_id,
            envelope,
            context,
            now_ms,
            |payload, now_ms| {
                store
                    .ingest(payload, None, now_ms)
                    .map_err(|error| error.to_string())
            },
        )
    }

    fn admit_with_commit(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        now_ms: u64,
        commit: impl FnOnce(&[u8], u64) -> Result<Ingest, String>,
    ) -> Result<SyncAdmissionOutcome, LifecycleRejection> {
        // Carrier gate, part of the fixed gate: decode and verify the
        // carried chain event outside the revocation mutex so CPU-bound
        // signature verification does not serialize concurrent admissions.
        let event = decode_carrier(envelope)?;
        {
            let revocations = self
                .revocations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            check_carrier_revocations(envelope, &event, context, now_ms, &revocations)?;
        }

        let mut ingest_slot: Option<Ingest> = None;
        let outcome = self
            .pipeline
            .run(operation_id, envelope, context, |_commit| {
                let ingest = commit(&envelope.payload, now_ms)
                    .map_err(|error| format!("receiving store ingest failed: {error}"))?;
                ingest_slot = Some(ingest);
                Ok(())
            })?;
        match outcome {
            PipelineOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
            } => match ingest_slot {
                Some(ingest) => Ok(SyncAdmissionOutcome::Committed {
                    receipt,
                    annotations,
                    pending_outbox,
                    follow_ups,
                    policy_epoch,
                    ingest,
                }),
                None => Err(LifecycleRejection::CommitFailed {
                    problem: "the commit step did not record its ingest outcome".to_owned(),
                }),
            },
            PipelineOutcome::AlreadyCommitted { receipt } => {
                Ok(SyncAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// The outcome of one pipeline-backed sync admission.
#[derive(Debug)]
pub enum SyncAdmissionOutcome {
    /// The operation committed in this run; `ingest` is the
    /// receiving store's decided outcome for the event (accepted,
    /// voided, duplicate, waiting, fork, or refused).
    Committed {
        /// The gate receipt.
        receipt: AdmissionReceipt,
        /// The prepare phase's annotations, in hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending (recorded in
        /// the journal for retry; the commit stands).
        pending_outbox: Vec<HookId>,
        /// Follow-up operations hooks requested during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
        /// What the receiving store decided for the admitted event.
        ingest: Ingest,
    },
    /// The operation was already committed by an earlier run;
    /// the caller resolves by readback. No hook ran and the store
    /// was not re-ingested.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

impl SyncAdmissionOutcome {
    /// Whether this run committed a new sync event.
    #[must_use]
    pub const fn is_committed(&self) -> bool {
        matches!(self, Self::Committed { .. })
    }

    /// Whether the operation was already committed by an earlier run.
    #[must_use]
    pub const fn is_already_committed(&self) -> bool {
        matches!(self, Self::AlreadyCommitted { .. })
    }

    /// Borrow the admission gate receipt for either outcome.
    #[must_use]
    pub const fn receipt(&self) -> &AdmissionReceipt {
        match self {
            Self::Committed { receipt, .. } | Self::AlreadyCommitted { receipt } => receipt,
        }
    }

    /// Number of outbox hooks left pending after this run (`0` for replays).
    #[must_use]
    pub fn pending_outbox_count(&self) -> usize {
        match self {
            Self::Committed { pending_outbox, .. } => pending_outbox.len(),
            Self::AlreadyCommitted { .. } => 0,
        }
    }
}

/// The carrier check, part of the fixed gate.
///
/// Lock-free carrier validation, part of the fixed gate.
///
/// The envelope must be a sync carrier and its payload must decode as
/// a chain event, which verifies the author's signature.
fn decode_carrier(envelope: &Envelope) -> Result<Event, LifecycleRejection> {
    if envelope.body.domain != SYNC_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the sync carrier domain",
            },
        )));
    }
    chain::decode(&envelope.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable chain event",
        }))
    })
}

/// B02 revocation check for a decoded sync carrier.
///
/// Consults the revocation registry for the envelope key, the
/// presenting peer, and the event author's key at admission time.
fn check_carrier_revocations(
    envelope: &Envelope,
    event: &Event,
    context: &AdmissionContext,
    now_ms: u64,
    revocations: &RevocationRegistry,
) -> Result<(), LifecycleRejection> {
    match revocations.admission_decision(&envelope.body.key, context.principal(), now_ms) {
        Decision::Allow => {}
        Decision::Deny(DenyReason::RevokedKey) => {
            return Err(LifecycleRejection::Gate(AdmissionRejection::Policy {
                problem: "the envelope key is revoked at admission time".to_owned(),
            }));
        }
        Decision::Deny(DenyReason::DisabledPeer) => {
            return Err(LifecycleRejection::Gate(AdmissionRejection::Policy {
                problem: "the presenting peer is disabled at admission time".to_owned(),
            }));
        }
    }
    let author = event.header.verifying_key.as_bytes();
    if *author != envelope.body.key && revocations.is_key_blocked_at(author, now_ms) {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Policy {
            problem: "the event author's key is revoked at admission time".to_owned(),
        }));
    }
    Ok(())
}

/// Admission domain for the canonical descriptor envelope the Rust
/// Bridge adapter derives from a verifier-minted transport receipt.
pub const BRIDGE_ADMISSION_DOMAIN: &str = "id/bridge-batch";

/// Result of one Bridge batch operation after it has passed the shared
/// admission lifecycle.
#[derive(Debug)]
pub struct BridgeAdmissionOutcome {
    /// The shared replay/hooks/reauthorization/outbox outcome.
    pub pipeline: PipelineOutcome,
    /// The ordered EventStore decisions; exact replays read back as
    /// duplicate decisions without re-running the commit closure.
    pub ingest: Vec<Ingest>,
}

impl BridgeAdmissionOutcome {
    /// Whether the Bridge batch resolved as an already-committed replay.
    #[must_use]
    pub const fn is_already_committed(&self) -> bool {
        matches!(self.pipeline, PipelineOutcome::AlreadyCommitted { .. })
    }

    /// Number of per-event ingest decisions recorded for this batch.
    #[must_use]
    pub fn ingest_count(&self) -> usize {
        self.ingest.len()
    }
}

/// Rust Bridge receive adapter that composes a sealed transport receipt
/// with P-WR-02's shared lifecycle and B02 peer/author revocation gate.
pub struct BridgeBatchAdmission {
    pipeline: AdmissionPipeline,
    revocations: Arc<Mutex<RevocationRegistry>>,
    binding_id: String,
    allowed_topics: BTreeSet<String>,
}

impl std::fmt::Debug for BridgeBatchAdmission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeBatchAdmission")
            .field("binding_id", &self.binding_id)
            .field("allowed_topics", &self.allowed_topics)
            .finish_non_exhaustive()
    }
}

impl BridgeBatchAdmission {
    /// Builds an in-memory Bridge pipeline for conformance tests and
    /// short-lived tools. Production callers should use [`Self::durable`].
    #[must_use]
    pub fn memory(
        binding_id: impl Into<String>,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> Self {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([BRIDGE_ADMISSION_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(BridgeAllowReauthorizer),
            Arc::new(id_store::admission::MemoryOperationLedger::new()),
            Arc::new(id_store::admission::MemoryOutboxJournal::new()),
        );
        Self::new(pipeline, binding_id, revocations)
    }

    /// Builds a Bridge pipeline over durable operation and outbox files
    /// beneath `dir`. The caller supplies the shared B02 revocation
    /// registry; the fixed gate admits only the Bridge descriptor domain
    /// and exact binding scope.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        binding_id: impl Into<String>,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> Self {
        let dir = dir.as_ref().join("bridge-admission");
        let gate = AdmissionGate::new(
            GatePolicy::admitting([BRIDGE_ADMISSION_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(BridgeAllowReauthorizer),
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline, binding_id, revocations)
    }

    /// An adapter over a configured admission pipeline, expected
    /// binding, and shared B02 registry. Use this constructor when the
    /// caller needs to register prepare or outbox hooks before moving
    /// the pipeline into this adapter.
    #[must_use]
    pub fn new(
        pipeline: AdmissionPipeline,
        binding_id: impl Into<String>,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> Self {
        Self {
            pipeline,
            revocations,
            binding_id: binding_id.into(),
            allowed_topics: ["ws", "http/pull", "http/log"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }

    /// Registers a deterministic prepare hook on the shared pipeline.
    pub fn register_prepare(&mut self, hook: Arc<dyn PrepareHook>) {
        self.pipeline.register_prepare(hook);
    }

    /// Registers a deterministic post-commit outbox hook.
    pub fn register_outbox(&mut self, hook: Arc<dyn OutboxHook>) {
        self.pipeline.register_outbox(hook);
    }

    /// The binding ID this Bridge admission adapter accepts.
    #[must_use]
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    /// Whether `topic` is an allowed Bridge receive leg for this adapter.
    #[must_use]
    pub fn allows_topic(&self, topic: &str) -> bool {
        self.allowed_topics.contains(topic)
    }

    /// Admits a receipt-bound raw batch through the shared pipeline and
    /// commits its original event bytes in order.
    pub fn admit<S: BridgeStore>(
        &self,
        store: &mut S,
        receipt: &VerifiedBridgeBatchReceipt,
        binding_id: &str,
        topic: &str,
        wire_batch: &[u8],
        now_ms: u64,
    ) -> Result<BridgeAdmissionOutcome, LifecycleRejection> {
        if binding_id != self.binding_id
            || !self.allowed_topics.contains(topic)
            || !receipt.verify_for(binding_id, topic, wire_batch)
        {
            return Err(LifecycleRejection::Gate(AdmissionRejection::Policy {
                problem: "Bridge peer receipt, binding, or topic is not authorized".to_owned(),
            }));
        }
        let raw_events = decode_batch(wire_batch, &BridgeLimits::default()).map_err(|_| {
            LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
                field: "payload",
                problem: "is not a canonical Bridge batch",
            }))
        })?;
        let mut author_keys = Vec::with_capacity(raw_events.len());
        let mut event_ids = Vec::with_capacity(raw_events.len());
        for raw in &raw_events {
            let event = chain::decode(raw).map_err(|_| {
                LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
                    field: "payload",
                    problem: "contains an invalid or unsigned chain event",
                }))
            })?;
            author_keys.push(*event.header.verifying_key.as_bytes());
            event_ids.push(event.id);
        }
        let claims = AdmissionClaims::bridge(
            receipt.peer_id(),
            binding_id,
            topic,
            hex_to_array::<32>(receipt.peer_id()),
            author_keys.clone(),
        )?;
        self.check_revocations(&claims, now_ms)?;

        let body = Body {
            domain: BRIDGE_ADMISSION_DOMAIN.to_owned(),
            context: binding_id.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: receipt.peer_id().to_owned(),
            // Transport identity is established by the opaque receipt;
            // a TLS endpoint may not have an Ed25519 key.
            key: claims
                .peer_key()
                .copied()
                .unwrap_or_else(|| *blake3::hash(receipt.peer_id().as_bytes()).as_bytes()),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, wire_batch).map_err(|error| {
                LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Id(error)))
            })?,
            payload_length: u64::try_from(wire_batch.len()).unwrap_or(u64::MAX),
        };
        let envelope = Envelope {
            body,
            payload: wire_batch.to_vec(),
            signature: [0; 64],
        };
        let context = AdmissionContext::new(receipt.peer_id(), binding_id, "admission:write")
            .map_err(LifecycleRejection::Gate)?;
        let operation_id = bridge_operation_id(&claims, &body_hash_hex(wire_batch))?;
        let mut ingest = None;
        let revocations = self.revocations.clone();
        let peer_id = receipt.peer_id().to_owned();
        let reauth_binding = binding_id.to_owned();
        let reauth_topic = topic.to_owned();
        let reauth_wire_batch = wire_batch.to_vec();
        let reauthorize = move |_receipt: &AdmissionReceipt,
                                _context: &AdmissionContext,
                                claims: &AdmissionClaims| {
            if claims.peer_id() != peer_id
                || claims.binding_id() != reauth_binding
                || claims.topic() != reauth_topic
                || !receipt.verify_for(&reauth_binding, &reauth_topic, &reauth_wire_batch)
            {
                return Err(AdmissionRejection::Policy {
                    problem: "the Bridge transport receipt changed before commit".to_owned(),
                });
            }
            check_bridge_revocations(&revocations, claims, now_ms)
        };
        let pipeline = self.pipeline.run_transport_verified(
            operation_id,
            &envelope,
            &context,
            claims,
            reauthorize,
            |_commit| {
                let outcomes = store
                    .bridge_ingest_verified(
                        &raw_events,
                        receipt,
                        binding_id,
                        topic,
                        wire_batch,
                        now_ms,
                    )
                    .map_err(|error| error.to_string())?;
                ingest = Some(outcomes);
                Ok(())
            },
        )?;
        let ingest = match &pipeline {
            PipelineOutcome::Committed { .. } => {
                ingest
                    .take()
                    .ok_or_else(|| LifecycleRejection::CommitFailed {
                        problem: "Bridge store commit did not return ordered ingest outcomes"
                            .to_owned(),
                    })?
            }
            PipelineOutcome::AlreadyCommitted { .. } => {
                // The ledger proves this exact descriptor already
                // committed. Return duplicate readback outcomes without
                // entering the store's raw ingest path again.
                event_ids
                    .into_iter()
                    .map(|id| id_store::event_types::Ingest::Duplicate { id })
                    .collect()
            }
        };
        Ok(BridgeAdmissionOutcome { pipeline, ingest })
    }

    fn check_revocations(
        &self,
        claims: &AdmissionClaims,
        now_ms: u64,
    ) -> Result<(), LifecycleRejection> {
        check_bridge_revocations(&self.revocations, claims, now_ms)
            .map_err(LifecycleRejection::Gate)
    }
}

struct BridgeAllowReauthorizer;

impl Reauthorizer for BridgeAllowReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn check_bridge_revocations(
    revocations: &Arc<Mutex<RevocationRegistry>>,
    claims: &AdmissionClaims,
    now_ms: u64,
) -> Result<(), AdmissionRejection> {
    let registry = revocations
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(peer_key) = claims.peer_key() {
        match registry.admission_decision(peer_key, claims.peer_id(), now_ms) {
            Decision::Allow => {}
            Decision::Deny(DenyReason::RevokedKey) => {
                return Err(AdmissionRejection::Policy {
                    problem: "the Bridge transport peer key is revoked".to_owned(),
                });
            }
            Decision::Deny(DenyReason::DisabledPeer) => {
                return Err(AdmissionRejection::Policy {
                    problem: "the Bridge transport peer is disabled".to_owned(),
                });
            }
        }
    } else if registry.is_peer_blocked_at(claims.peer_id(), now_ms) {
        return Err(AdmissionRejection::Policy {
            problem: "the Bridge TLS peer is disabled".to_owned(),
        });
    }
    if claims
        .author_keys()
        .iter()
        .any(|key| registry.is_key_blocked_at(key, now_ms))
    {
        return Err(AdmissionRejection::Policy {
            problem: "a Bridge batch event author is revoked".to_owned(),
        });
    }
    Ok(())
}

fn bridge_operation_id(
    claims: &AdmissionClaims,
    digest: &str,
) -> Result<OperationId, LifecycleRejection> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id.bridge.operation.v1\0");
    for part in [
        claims.peer_id(),
        claims.binding_id(),
        claims.topic(),
        digest,
    ] {
        hasher.update(&u32::try_from(part.len()).unwrap_or(u32::MAX).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    OperationId::new(format!(
        "bridge:{}",
        hex_encode(hasher.finalize().as_bytes())
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::{Body, PayloadId, SUITE_ED25519};
    use id_core::waiting::WaitingLimits;
    use id_store::admission::{HookId, PrepareDecision, PrepareHook, PrepareInput};
    use id_store::chain::{ChainExt, sign};
    use p2panda_core::SigningKey;

    use crate::federation::slices::b02_key_revocation::{
        RevocationReason, RevocationRecord, RevocationSubject,
    };

    const TENANT: &str = "tenant-a";

    struct RevokeAuthorDuringPrepare {
        id: HookId,
        revocations: Arc<Mutex<RevocationRegistry>>,
        key: [u8; 32],
    }

    impl PrepareHook for RevokeAuthorDuringPrepare {
        fn id(&self) -> &HookId {
            &self.id
        }

        fn namespace(&self) -> &str {
            "test/bridge"
        }

        fn prepare(&self, _input: &PrepareInput<'_>) -> PrepareDecision {
            self.revocations
                .lock()
                .unwrap()
                .apply_revocation(RevocationRecord {
                    record_id: "revoked-during-prepare".to_owned(),
                    subject: RevocationSubject::Key(self.key),
                    effective_from: 0,
                    effective_until: None,
                    reason: RevocationReason::KeyCompromise,
                    recorded_at: 0,
                })
                .unwrap();
            PrepareDecision::Proceed
        }
    }

    fn chain_event(seed: u8) -> Event {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let ext = ChainExt {
            kind: "message".to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        sign(&key, 0, None, None, ext).unwrap()
    }

    fn carrier_envelope(event: &Event, domain: &str, key: [u8; 32]) -> Envelope {
        let body = Body {
            domain: domain.to_string(),
            context: TENANT.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key,
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, &event.bytes).unwrap(),
            payload_length: event.bytes.len() as u64,
        };
        Envelope {
            body,
            payload: event.bytes.clone(),
            signature: [0_u8; 64],
        }
    }

    fn context() -> AdmissionContext {
        AdmissionContext::new("alice", TENANT, "admission:write").unwrap()
    }

    /// The pre-split carrier check, composed from the current two-step
    /// production API: lock-free `decode_carrier`, then
    /// `check_carrier_revocations` on the decoded event. The admission
    /// series split `check_carrier` into those two functions; the
    /// older carrier tests exercise the composed contract.
    fn check_carrier(
        envelope: &Envelope,
        context: &AdmissionContext,
        now_ms: u64,
        revocations: &RevocationRegistry,
    ) -> Result<Event, LifecycleRejection> {
        let event = decode_carrier(envelope)?;
        check_carrier_revocations(envelope, &event, context, now_ms, revocations)?;
        Ok(event)
    }

    /// A sync admission adapter over an in-memory pipeline, sharing
    /// `revocations` with the caller (the lock-free-decode test holds
    /// that mutex across the admission call).
    fn sync_admission_with_revocations(
        _peer: &SigningKey,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> SyncAdmission {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(BridgeAllowReauthorizer),
            Arc::new(id_store::admission::MemoryOperationLedger::new()),
            Arc::new(id_store::admission::MemoryOutboxJournal::new()),
        );
        SyncAdmission::new(pipeline, revocations)
    }

    /// An admission context whose principal is `peer`'s hex key id.
    fn context_for(peer: &SigningKey) -> AdmissionContext {
        AdmissionContext::new(
            hex_encode(peer.verifying_key().as_bytes()),
            TENANT,
            "admission:write",
        )
        .unwrap()
    }

    /// A sync-carrier envelope from `peer` carrying raw `payload`
    /// bytes (not necessarily a decodable chain event).
    fn sync_envelope(peer: &SigningKey, payload: &[u8]) -> Envelope {
        let body = Body {
            domain: SYNC_DOMAIN.to_string(),
            context: TENANT.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_string(),
            key: *peer.verifying_key().as_bytes(),
            suite: SUITE_ED25519.to_string(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
            payload_length: payload.len() as u64,
        };
        Envelope {
            body,
            payload: payload.to_vec(),
            signature: [0_u8; 64],
        }
    }

    fn empty_revocations() -> RevocationRegistry {
        RevocationRegistry::new()
    }

    fn revoked_key_registry(key: [u8; 32]) -> RevocationRegistry {
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .unwrap();
        registry
    }

    fn disabled_peer_registry(peer: &str) -> RevocationRegistry {
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Peer(peer.to_owned()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .unwrap();
        registry
    }

    fn bridge_batch_admission(
        binding: &str,
        revocations: Arc<Mutex<RevocationRegistry>>,
    ) -> BridgeBatchAdmission {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([BRIDGE_ADMISSION_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(BridgeAllowReauthorizer),
            Arc::new(id_store::admission::MemoryOperationLedger::new()),
            Arc::new(id_store::admission::MemoryOutboxJournal::new()),
        );
        BridgeBatchAdmission::new(pipeline, binding.to_owned(), revocations)
    }

    fn bridge_wire_batch(events: &[Event]) -> Vec<u8> {
        crate::bridge::encode_batch(
            &events
                .iter()
                .map(|event| event.bytes.clone())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn carrier_check_accepts_a_matching_event_and_envelope() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, *key.verifying_key().as_bytes());
        let decoded = check_carrier(&envelope, &context(), 0, &empty_revocations()).unwrap();
        assert_eq!(decoded.id, event.id);
    }

    #[test]
    fn carrier_check_refuses_a_foreign_domain() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, "id/other", *key.verifying_key().as_bytes());
        let err = check_carrier(&envelope, &context(), 0, &empty_revocations()).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn carrier_check_refuses_bytes_that_are_not_a_chain_event() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let mut envelope = carrier_envelope(&event, SYNC_DOMAIN, *key.verifying_key().as_bytes());
        envelope.payload = vec![9; 8];
        let err = check_carrier(&envelope, &context(), 0, &empty_revocations()).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn carrier_check_accepts_a_peer_relaying_another_authors_event() {
        let event = chain_event(11);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, *peer.verifying_key().as_bytes());
        let decoded = check_carrier(&envelope, &context(), 0, &empty_revocations()).unwrap();
        assert_eq!(decoded.id, event.id);
    }

    #[test]
    fn carrier_check_refuses_a_relayed_event_by_a_revoked_author() {
        let event = chain_event(11);
        let author = SigningKey::from_bytes(&[11; 32]);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, *peer.verifying_key().as_bytes());
        let registry = revoked_key_registry(*author.verifying_key().as_bytes());
        let err = check_carrier(&envelope, &context(), 0, &registry).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "policy");
    }

    #[test]
    fn carrier_check_refuses_a_revoked_relaying_peer_key() {
        let event = chain_event(11);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_key = *peer.verifying_key().as_bytes();
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, peer_key);
        let registry = revoked_key_registry(peer_key);
        let err = check_carrier(&envelope, &context(), 0, &registry).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "policy");
    }

    #[test]
    fn a_revocation_effective_later_does_not_refuse_an_earlier_relay() {
        let event = chain_event(11);
        let author = SigningKey::from_bytes(&[11; 32]);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, *peer.verifying_key().as_bytes());
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-later".to_owned(),
                subject: RevocationSubject::Key(*author.verifying_key().as_bytes()),
                effective_from: 100,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .unwrap();
        assert!(check_carrier(&envelope, &context(), 50, &registry).is_ok());
        let err = check_carrier(&envelope, &context(), 100, &registry).unwrap_err();
        assert_eq!(err.class(), "policy");
    }

    #[test]
    fn carrier_check_refuses_a_revoked_key_before_any_hook() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let key_bytes = *key.verifying_key().as_bytes();
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, key_bytes);
        let registry = revoked_key_registry(key_bytes);
        let err = check_carrier(&envelope, &context(), 0, &registry).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "policy");
    }

    #[test]
    fn carrier_check_refuses_a_disabled_presenting_peer() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, SYNC_DOMAIN, *key.verifying_key().as_bytes());
        let registry = disabled_peer_registry("alice");
        let err = check_carrier(&envelope, &context(), 0, &registry).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "policy");
    }

    #[test]
    fn bridge_pipeline_commits_multi_author_batch_and_exact_replay_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let admission =
            bridge_batch_admission(TENANT, Arc::new(Mutex::new(RevocationRegistry::new())));
        let events = vec![chain_event(31), chain_event(32)];
        let wire = bridge_wire_batch(&events);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );

        let first = admission
            .admit(&mut store, &receipt, TENANT, "http/pull", &wire, 10)
            .unwrap();
        assert!(matches!(first.pipeline, PipelineOutcome::Committed { .. }));
        assert_eq!(first.ingest.len(), 2);
        assert!(
            first
                .ingest
                .iter()
                .all(|outcome| matches!(outcome, Ingest::Accepted { .. }))
        );

        let replay = admission
            .admit(&mut store, &receipt, TENANT, "http/pull", &wire, 11)
            .unwrap();
        assert!(matches!(
            replay.pipeline,
            PipelineOutcome::AlreadyCommitted { .. }
        ));
        assert!(
            replay
                .ingest
                .iter()
                .all(|outcome| matches!(outcome, Ingest::Duplicate { .. }))
        );
        for event in events {
            let id = *chain::decode(&event.bytes).unwrap().id.as_bytes();
            assert_eq!(store.bridge_event_bytes(&id).unwrap(), Some(event.bytes));
        }
    }

    #[test]
    fn bridge_pipeline_refuses_revoked_author_before_store_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let author = SigningKey::from_bytes(&[31; 32]);
        let event = chain_event(31);
        let event_id = *event.id.as_bytes();
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "revoked-author".to_owned(),
                subject: RevocationSubject::Key(*author.verifying_key().as_bytes()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .unwrap();
        let admission = bridge_batch_admission(TENANT, Arc::new(Mutex::new(registry)));
        let wire = bridge_wire_batch(std::slice::from_ref(&event));
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );

        let rejected = admission.admit(&mut store, &receipt, TENANT, "http/pull", &wire, 10);
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));
        assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }

    #[test]
    fn bridge_pipeline_refuses_disabled_peer_before_store_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let event = chain_event(31);
        let event_id = *event.id.as_bytes();
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "disabled-bridge-peer".to_owned(),
                subject: RevocationSubject::Peer(peer_id.clone()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .unwrap();
        let admission = bridge_batch_admission(TENANT, Arc::new(Mutex::new(registry)));
        let wire = bridge_wire_batch(std::slice::from_ref(&event));
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );

        let rejected = admission.admit(&mut store, &receipt, TENANT, "http/pull", &wire, 10);
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));
        assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }

    #[test]
    fn bridge_pipeline_refuses_bytes_that_do_not_match_the_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let event = chain_event(31);
        let event_id = *event.id.as_bytes();
        let wire = bridge_wire_batch(std::slice::from_ref(&event));
        let altered = bridge_wire_batch(&[chain_event(32)]);
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );
        let admission =
            bridge_batch_admission(TENANT, Arc::new(Mutex::new(RevocationRegistry::new())));

        let rejected = admission.admit(&mut store, &receipt, TENANT, "http/pull", &altered, 10);
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
        ));
        assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }

    #[test]
    fn bridge_pipeline_refuses_invalid_event_bytes_before_store_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let mut invalid = chain_event(31);
        invalid.bytes = vec![0, 1, 2];
        let wire = bridge_wire_batch(&[invalid]);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );
        let admission =
            bridge_batch_admission(TENANT, Arc::new(Mutex::new(RevocationRegistry::new())));

        let rejected = admission.admit(&mut store, &receipt, TENANT, "http/pull", &wire, 10);
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
        assert!(store.bridge_heads().unwrap().is_empty());
    }

    #[test]
    fn bridge_pipeline_rechecks_author_revocation_after_prepare() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let author = SigningKey::from_bytes(&[31; 32]);
        let event = chain_event(31);
        let event_id = *event.id.as_bytes();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let gate = AdmissionGate::new(
            GatePolicy::admitting([BRIDGE_ADMISSION_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(BridgeAllowReauthorizer),
            Arc::new(id_store::admission::MemoryOperationLedger::new()),
            Arc::new(id_store::admission::MemoryOutboxJournal::new()),
        );
        let mut admission = BridgeBatchAdmission::new(pipeline, TENANT, revocations.clone());
        admission.register_prepare(Arc::new(RevokeAuthorDuringPrepare {
            id: HookId::new("revoke-during-prepare").unwrap(),
            revocations,
            key: *author.verifying_key().as_bytes(),
        }));
        let wire = bridge_wire_batch(std::slice::from_ref(&event));
        let peer = SigningKey::from_bytes(&[22; 32]);
        let peer_id = crate::hex::hex_encode(peer.verifying_key().as_bytes());
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            TENANT,
            &peer_id,
            "http/pull",
            &wire,
        );

        let rejected = admission.admit(&mut store, &receipt, TENANT, "http/pull", &wire, 10);
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Reauthorization(
                AdmissionRejection::Policy { .. }
            ))
        ));
        assert_eq!(store.bridge_event_bytes(&event_id).unwrap(), None);
    }

    #[test]
    fn bridge_admission_exposes_binding_and_topic_allowlist() {
        let admission =
            bridge_batch_admission(TENANT, Arc::new(Mutex::new(RevocationRegistry::new())));
        assert_eq!(admission.binding_id(), TENANT);
        assert!(admission.allows_topic("ws"));
        assert!(admission.allows_topic("http/pull"));
        assert!(!admission.allows_topic("unknown"));
    }

    #[test]
    fn malformed_carrier_fails_before_acquiring_revocation_mutex() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let peer = SigningKey::from_bytes(&[41; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = sync_admission_with_revocations(&peer, revocations.clone());
        let mut bad_envelope = sync_envelope(&peer, b"not-a-valid-chain-event");
        bad_envelope.body.domain = "id/not-sync".to_owned();

        // Hold the revocation mutex across the admission call: lock-free
        // carrier decode must reject before ever attempting to lock.
        let _held_guard = revocations.lock().unwrap();
        let rejected = admission.admit(
            &mut store,
            OperationId::new("op-lock-free-bad-domain").unwrap(),
            &bad_envelope,
            &context_for(&peer),
            10,
        );
        assert!(matches!(
            rejected,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }

    #[test]
    fn admission_adapters_implement_debug() {
        let peer = SigningKey::from_bytes(&[42; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let sync_adm = sync_admission_with_revocations(&peer, revocations.clone());
        let bridge_adm = bridge_batch_admission(TENANT, revocations);
        assert!(format!("{sync_adm:?}").contains("SyncAdmission"));
        assert!(format!("{bridge_adm:?}").contains("BridgeBatchAdmission"));
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

            #[test]
            fn bridge_operation_id_is_deterministic_and_sensitive_to_all_parts(
                peer_id in "[a-z0-9_-]{1,16}",
                binding_id in "[a-z0-9/_-]{1,16}",
                topic in prop_oneof![Just("ws".to_owned()), Just("http/pull".to_owned())],
                digest in "[0-9a-f]{16,64}",
            ) {
                let claims = AdmissionClaims::bridge(
                    &peer_id,
                    &binding_id,
                    &topic,
                    None,
                    Vec::new(),
                )
                .unwrap();
                let op_a = bridge_operation_id(&claims, &digest).unwrap();
                let op_b = bridge_operation_id(&claims, &digest).unwrap();
                prop_assert_eq!(&op_a, &op_b);

                let other_digest = format!("{digest}0");
                let op_diff_digest = bridge_operation_id(&claims, &other_digest).unwrap();
                prop_assert_ne!(&op_a, &op_diff_digest);

                let other_claims = AdmissionClaims::bridge(
                    format!("{peer_id}x"),
                    &binding_id,
                    &topic,
                    None,
                    Vec::new(),
                )
                .unwrap();
                let op_diff_peer = bridge_operation_id(&other_claims, &digest).unwrap();
                prop_assert_ne!(&op_a, &op_diff_peer);
            }

            #[test]
            fn bridge_operation_id_length_prefixing_prevents_boundary_collisions(
                prefix in "[a-z0-9]{1,8}",
                mid in "[a-z0-9]{1,8}",
                suffix in "[a-z0-9]{1,8}",
                digest in "[0-9a-f]{16,32}",
            ) {
                let claims_a = AdmissionClaims::bridge(
                    format!("{prefix}{mid}"),
                    &suffix,
                    "ws",
                    None,
                    Vec::new(),
                )
                .unwrap();
                let claims_b = AdmissionClaims::bridge(
                    &prefix,
                    format!("{mid}{suffix}"),
                    "ws",
                    None,
                    Vec::new(),
                )
                .unwrap();
                let op_a = bridge_operation_id(&claims_a, &digest).unwrap();
                let op_b = bridge_operation_id(&claims_b, &digest).unwrap();
                prop_assert_ne!(op_a, op_b);
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

            #[test]
            fn admission_bridge_batch_commits_and_replays_idempotently(
                author_a in 1u8..=120u8,
                author_b in 121u8..=240u8,
                peer_seed in 1u8..=250u8,
                now_ms in 1u64..100_000u64,
            ) {
                prop_assert_eq!(SYNC_DOMAIN, "id/sync");
                prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

                let dir = tempfile::tempdir().unwrap();
                let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
                let admission = BridgeBatchAdmission::memory(
                    "tenant-r49",
                    Arc::new(Mutex::new(RevocationRegistry::new())),
                );
                let events = vec![chain_event(author_a), chain_event(author_b)];
                let wire = bridge_wire_batch(&events);
                let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
                let peer_id = hex_encode(peer_key.verifying_key().as_bytes());
                let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                    "tenant-r49",
                    &peer_id,
                    "http/pull",
                    &wire,
                );

                let first = admission
                    .admit(&mut store, &receipt, "tenant-r49", "http/pull", &wire, now_ms)
                    .unwrap();
                prop_assert!(
                    matches!(first.pipeline, PipelineOutcome::Committed { .. }),
                    "expected Committed, got {:?}",
                    first.pipeline
                );
                prop_assert_eq!(first.ingest.len(), 2);
                prop_assert!(
                    first
                        .ingest
                        .iter()
                        .all(|o| matches!(o, Ingest::Accepted { .. })),
                    "expected all Accepted, got {:?}",
                    first.ingest
                );

                let replay = admission
                    .admit(
                        &mut store,
                        &receipt,
                        "tenant-r49",
                        "http/pull",
                        &wire,
                        now_ms + 1,
                    )
                    .unwrap();
                prop_assert!(
                    matches!(replay.pipeline, PipelineOutcome::AlreadyCommitted { .. }),
                    "expected AlreadyCommitted, got {:?}",
                    replay.pipeline
                );
            }

            #[test]
            fn admission_bridge_batch_refuses_revoked_author_key(
                author_seed in 1u8..=250u8,
                effective_from in 0u64..1000u64,
                delta in 0u64..1000u64,
            ) {
                let dir = tempfile::tempdir().unwrap();
                let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
                let author_key = SigningKey::from_bytes(&[author_seed; 32]);
                let mut rev = RevocationRegistry::new();
                rev.apply_revocation(RevocationRecord {
                    record_id: "rev-r49".to_owned(),
                    subject: RevocationSubject::Key(*author_key.verifying_key().as_bytes()),
                    effective_from,
                    effective_until: None,
                    reason: RevocationReason::KeyCompromise,
                    recorded_at: 0,
                })
                .unwrap();

                let admission =
                    BridgeBatchAdmission::memory("tenant-r49", Arc::new(Mutex::new(rev)));
                let event = chain_event(author_seed);
                let wire = bridge_wire_batch(&[event]);
                let peer_id = hex_encode(
                    SigningKey::from_bytes(&[author_seed.wrapping_add(1); 32])
                        .verifying_key()
                        .as_bytes(),
                );
                let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                    "tenant-r49",
                    &peer_id,
                    "http/pull",
                    &wire,
                );

                let err = admission
                    .admit(
                        &mut store,
                        &receipt,
                        "tenant-r49",
                        "http/pull",
                        &wire,
                        effective_from + delta,
                    )
                    .unwrap_err();
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
        }
    }
}
