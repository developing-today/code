//! Retained-event ingress through the fixed admission pipeline
//! (issue #10192, slice 9110-06; design:
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/crosscut/versioned-design.md`,
//! "Operation pipeline (mandatory ordering)").
//!
//! # Carrier contract
//!
//! A retained event travels as a [`SignedEnvelope`] whose payload is
//! the event's canonical bytes — exactly the bytes
//! [`chain::decode`] accepts — with domain [`EVENTS_DOMAIN`] and
//! context equal to the authenticated tenant scope. The envelope
//! signer must be the event's author: the decoded event's
//! verifying key must equal the envelope body's key. That binding
//! is what lets the fixed gate judge an event it cannot see
//! inside: the gate verifies the envelope's signature, signer
//! binding, tenant authorization and policy, and this adapter adds
//! the carried object's semantics (chain decode + author binding)
//! as part of the same fixed gate, before any hook runs.
//!
//! # Ordering
//!
//! [`EventsAdmission::admit`] runs, in the design's mandatory
//! order:
//!
//! 1. **Carrier gate** — the envelope's domain, the payload's
//!    chain decode, and the author binding. A failure here is a
//!    gate refusal: no hook runs, no ledger entry is made, and
//!    nothing reaches the store.
//! 2. **Pipeline** — [`AdmissionPipeline::run`]: the fixed
//!    envelope gate, the replay ledger, deterministically ordered
//!    prepare hooks, commit-time reauthorization, the commit step,
//!    and at-least-once outbox delivery.
//! 3. **Commit** — the commit step ingests the admitted payload
//!    into the [`EventStore`]. The store re-verifies the chain
//!    event itself (its fork, dependency and waiting logic are the
//!    store's own checks, unchanged by this slice) and returns its
//!    decision.
//!
//! # Decided outcomes, not unknown commits
//!
//! The store's decision — accepted, voided, duplicate, waiting,
//! fork, or refused — is a *decided* outcome of the admission, so
//! the commit step succeeds and the pipeline records the operation
//! committed, with the store's decision carried in the outcome. A
//! re-presentation of the same operation then resolves as
//! already-committed and the caller resolves by readback (a refused
//! event reads back as absent). Only a store *error* (a redb or
//! corruption failure, whose outcome is genuinely unknown) fails
//! the commit step, leaving the operation resumable in the ledger.
//!
//! # Durable construction
//!
//! [`EventsAdmission::durable`] builds the adapter's pipeline over
//! the durable id-store adapters of issue #17179 —
//! [`FileOperationLedger`] and [`FileOutboxJournal`] under one
//! directory — so replay/idempotency state and pending outbox
//! deliveries survive a process restart on the local write path
//! exactly as they do on the sync path. Commit-time
//! reauthorization durability composes the same way: wrap the
//! caller's reauthorizer in id-store's `DurableEpochReauthorizer`
//! over a [`FilePolicyEpochSource`] before handing it to the
//! builder.
//!
//! # Bodies beside an event
//!
//! [`EventsAdmission::admit_with_body`] admits an event together
//! with the body its header commits to: the commit step presents
//! both to the store's production path
//! ([`EventStore::ingest_with_body`]), which verifies the body
//! against the header commitment before applying either. A body
//! that is not the committed one is a decided store refusal,
//! carried in the outcome like any other store decision. This is
//! the commit half the local producers that write an event and its
//! body in one call (the talk-page and thread writers) need.
//!
//! # Batch and shared-store admission
//!
//! [`EventsAdmission::admit_batch`] admits a slice of
//! [`BatchAdmissionItem`] entries in order through the same fixed
//! pipeline and carrier gate, returning one `Result` per input item
//! in order. A carrier, gate, replay, prepare, or reauthorization
//! refusal fails only its own entry in place: no hook runs and
//! nothing reaches the store for that entry, while valid sibling
//! entries before and after it still commit in causal order.
//!
//! [`EventsAdmission::admit_shared`] and
//! [`EventsAdmission::admit_batch_shared`] provide the same
//! pipeline-backed admission over a [`SharedEventStore`]: the
//! carrier check, gate, prepare hooks, and commit-time
//! reauthorization run without holding the store write lock, and
//! only the commit step acquires the lock via
//! [`SharedEventStore::ingest`].
//!
//! # What remains
//!
//! The local `LocalEvents` producers now mint a signed carrier and
//! use this adapter before their store commit, live LogSync ingress
//! uses `SyncAdmission` (P-SY-01), and batch/shared callers can now
//! route through [`EventsAdmission::admit_batch`] and
//! [`EventsAdmission::admit_batch_shared`]. The raw
//! [`EventStore::ingest_batch`] compatibility worker/API remains for
//! legacy V1 and fixture callers, so the operation-path inventory
//! (`tests/operation-path-inventory.md`, P-WR-02) remains `partial`
//! until every raw batch caller retires.
//!
//! [`FileOperationLedger`]: id_store::admission::FileOperationLedger
//! [`FileOutboxJournal`]: id_store::admission::FileOutboxJournal
//! [`FilePolicyEpochSource`]: id_store::admission::FilePolicyEpochSource
//!
//! [`SignedEnvelope`]: id_core::signed_envelope::Envelope
//! [`chain::decode`]: id_store::chain::decode

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
};
use id_core::id_shape::ContentId;
use id_core::signed_envelope::{Envelope, EnvelopeError};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, PipelineOutcome, QueuedOperation, Reauthorizer,
};
use id_store::chain::{self, Event};
use id_store::store_traits::{EventStoreBackend, SharedEventStore};

use crate::event_store::{EventStore, Ingest};

/// Signing domain of the event carrier envelope: the payload of
/// an envelope in this domain is one event's canonical bytes.
pub const EVENTS_DOMAIN: &str = "id/events";

/// The id-events retained-data ingress path, routed through the
/// fixed admission pipeline. The pipeline (gate, reauthorizer,
/// ledger, journal, hooks) is supplied by the caller, already
/// built; this adapter owns only the carrier contract — envelope
/// domain, payload decode, author binding — and the commit step
/// that ingests the admitted event into the store.
pub struct EventsAdmission {
    pipeline: AdmissionPipeline,
}

impl fmt::Debug for EventsAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventsAdmission").finish_non_exhaustive()
    }
}

impl EventsAdmission {
    /// An admission adapter over a ready pipeline. The pipeline's
    /// gate policy must admit [`EVENTS_DOMAIN`]; the adapter
    /// refuses any other domain as part of its carrier check.
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline) -> Self {
        Self { pipeline }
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
    /// `gate`'s policy must admit [`EVENTS_DOMAIN`], as with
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
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline)
    }

    /// The pipeline this adapter runs operations through, for
    /// hook registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits one retained event through the fixed pipeline and
    /// ingests it into `store`.
    ///
    /// `operation_id` binds the caller, tenant, peer and envelope
    /// together for replay/idempotency; `envelope` carries the
    /// event bytes under the carrier contract; `context` is the
    /// authenticated tenant/scope context; `now_ms` is the store's
    /// clock. The store's decision is returned in the outcome; a
    /// refused event is a decided outcome, not a commit failure.
    ///
    /// # Errors
    ///
    /// [`LifecycleRejection`] naming the stage that refused: the
    /// carrier gate (an envelope that is not an events carrier, a
    /// payload that is not a chain event, or an envelope signer
    /// who is not the event's author), the pipeline gate, replay,
    /// prepare (veto or contract), reauthorization, or a commit
    /// step the store failed with an unknown outcome.
    pub fn admit(
        &self,
        store: &mut EventStore,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<EventsAdmissionOutcome, LifecycleRejection> {
        self.admit_with_body(store, operation_id, envelope, None, context, now_ms)
    }

    /// Admits one retained event together with the body its
    /// header commits to, through the same fixed pipeline as
    /// [`Self::admit`]. The commit step presents the event and
    /// `body` to the store's production path
    /// ([`EventStore::ingest_with_body`]), which verifies the
    /// body against the header commitment: a body that is not
    /// the committed one is a decided store refusal carried in
    /// the outcome, not a commit failure. `body` is `None` for
    /// an event that carries no body, exactly as with
    /// [`Self::admit`].
    ///
    /// # Errors
    ///
    /// As [`Self::admit`].
    pub fn admit_with_body(
        &self,
        store: &mut EventStore,
        operation_id: OperationId,
        envelope: &Envelope,
        body: Option<&[u8]>,
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<EventsAdmissionOutcome, LifecycleRejection> {
        self.admit_with_commit(operation_id, envelope, context, |payload| {
            let result = match body {
                Some(body) => store.ingest_with_body(payload, Some(body), now_ms),
                None => store.ingest(payload, now_ms),
            };
            result.map_err(|err| format!("event store ingest failed: {err}"))
        })
    }

    /// Admits a talk-post event with its commitment-keyed body material. The
    /// event and sidecar are committed by one EventStore transaction after
    /// the same carrier, pipeline and reauthorization gates as
    /// [`Self::admit_with_body`].
    pub fn admit_with_talk_body_material(
        &self,
        store: &mut EventStore,
        operation_id: OperationId,
        envelope: &Envelope,
        body: &[u8],
        commitment: &ContentId,
        material: &[u8],
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<EventsAdmissionOutcome, LifecycleRejection> {
        self.admit_with_commit(operation_id, envelope, context, |payload| {
            store
                .ingest_with_talk_body_material(payload, body, commitment, material, now_ms)
                .map_err(|err| format!("event store ingest failed: {err}"))
        })
    }

    /// Admits one retained event (with an optional committed body)
    /// into a shared generic store. The carrier gate, envelope gate,
    /// replay check, prepare hooks, and commit-time reauthorization
    /// run without holding the store write lock; only the commit step
    /// calls [`SharedEventStore::ingest`].
    ///
    /// # Errors
    ///
    /// As [`Self::admit`].
    pub fn admit_shared<S: EventStoreBackend>(
        &self,
        store: &SharedEventStore<S>,
        operation_id: OperationId,
        envelope: &Envelope,
        body: Option<&[u8]>,
        context: &AdmissionContext,
        now_ms: u64,
    ) -> Result<EventsAdmissionOutcome, LifecycleRejection> {
        self.admit_with_commit(operation_id, envelope, context, |payload| {
            store
                .ingest(payload, body, now_ms)
                .map_err(|err| format!("event store ingest failed: {err}"))
        })
    }

    /// Admits a batch of retained events in order through the fixed
    /// pipeline, returning one outcome per input item in order.
    ///
    /// Every item runs through the full carrier gate, envelope gate,
    /// replay ledger, prepare hooks, commit-time reauthorization,
    /// store ingest, and outbox delivery. A refusal on one item fails
    /// only that item in place — no hook runs and nothing reaches the
    /// store for it — while valid sibling items before and after it
    /// still commit in causal order.
    pub fn admit_batch(
        &self,
        store: &mut EventStore,
        items: &[BatchAdmissionItem<'_>],
        now_ms: u64,
    ) -> Vec<Result<EventsAdmissionOutcome, LifecycleRejection>> {
        let mut outcomes = Vec::with_capacity(items.len());
        for item in items {
            outcomes.push(self.admit_with_body(
                store,
                item.operation_id.clone(),
                item.envelope,
                item.body,
                item.context,
                now_ms,
            ));
        }
        outcomes
    }

    /// Admits a batch of retained events in order into a shared
    /// generic store, acquiring the store write lock only for each
    /// admitted item's commit step. Refusal isolation and ordering
    /// match [`Self::admit_batch`].
    pub fn admit_batch_shared<S: EventStoreBackend>(
        &self,
        store: &SharedEventStore<S>,
        items: &[BatchAdmissionItem<'_>],
        now_ms: u64,
    ) -> Vec<Result<EventsAdmissionOutcome, LifecycleRejection>> {
        let mut outcomes = Vec::with_capacity(items.len());
        for item in items {
            outcomes.push(self.admit_shared(
                store,
                item.operation_id.clone(),
                item.envelope,
                item.body,
                item.context,
                now_ms,
            ));
        }
        outcomes
    }

    fn admit_with_commit(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        commit: impl FnOnce(&[u8]) -> Result<Ingest, String>,
    ) -> Result<EventsAdmissionOutcome, LifecycleRejection> {
        // Carrier gate, part of the fixed gate: the carried
        // object's semantics, checked before any hook runs.
        check_carrier(envelope)?;

        let mut ingest_slot: Option<Ingest> = None;
        let outcome = self
            .pipeline
            .run(operation_id, envelope, context, |_commit| {
                let ingest = commit(&envelope.payload)?;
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
                Some(ingest) => Ok(EventsAdmissionOutcome::Committed {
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
                Ok(EventsAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// One carrier item presented to [`EventsAdmission::admit_batch`] or
/// [`EventsAdmission::admit_batch_shared`].
#[derive(Debug, Clone)]
pub struct BatchAdmissionItem<'a> {
    /// Stable operation identity for replay/idempotency tracking.
    pub operation_id: OperationId,
    /// Signed [`EVENTS_DOMAIN`] carrier envelope for one chain event.
    pub envelope: &'a Envelope,
    /// Optional body bytes committed by the carried event's header.
    pub body: Option<&'a [u8]>,
    /// Authenticated tenant and authorization context for the item.
    pub context: &'a AdmissionContext,
}

impl<'a> BatchAdmissionItem<'a> {
    /// Builds a bodyless batch admission item.
    #[must_use]
    pub fn new(
        operation_id: OperationId,
        envelope: &'a Envelope,
        context: &'a AdmissionContext,
    ) -> Self {
        Self {
            operation_id,
            envelope,
            body: None,
            context,
        }
    }

    /// Builds a batch admission item carrying the body its header commits to.
    #[must_use]
    pub fn with_body(
        operation_id: OperationId,
        envelope: &'a Envelope,
        body: &'a [u8],
        context: &'a AdmissionContext,
    ) -> Self {
        Self {
            operation_id,
            envelope,
            body: Some(body),
            context,
        }
    }

    /// Whether this batch item carries an explicit body payload.
    #[must_use]
    pub const fn has_body(&self) -> bool {
        self.body.is_some()
    }

    /// Length in bytes of the optional body payload (`0` when absent).
    #[must_use]
    pub const fn body_len(&self) -> usize {
        match self.body {
            Some(body) => body.len(),
            None => 0,
        }
    }
}

/// The outcome of one pipeline-backed event admission.
#[derive(Debug)]
pub enum EventsAdmissionOutcome {
    /// The operation committed in this run; `ingest` is the
    /// store's decided outcome for the event (accepted, voided,
    /// duplicate, waiting, fork, or refused).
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
        /// What the store decided for the admitted event.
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

impl EventsAdmissionOutcome {
    /// Stable outcome label for structured logs and telemetry.
    #[must_use]
    pub const fn kind_label(&self) -> &'static str {
        match self {
            Self::Committed { .. } => "committed",
            Self::AlreadyCommitted { .. } => "already_committed",
        }
    }

    /// Whether this admission committed in the current run.
    #[must_use]
    pub const fn is_committed(&self) -> bool {
        matches!(self, Self::Committed { .. })
    }

    /// Whether this admission resolved as an idempotent replay of an earlier commit.
    #[must_use]
    pub const fn is_already_committed(&self) -> bool {
        matches!(self, Self::AlreadyCommitted { .. })
    }

    /// The admission gate receipt associated with this outcome.
    #[must_use]
    pub const fn receipt(&self) -> &AdmissionReceipt {
        match self {
            Self::Committed { receipt, .. } | Self::AlreadyCommitted { receipt } => receipt,
        }
    }

    /// The store's ingest decision when this run committed the event.
    #[must_use]
    pub const fn ingest(&self) -> Option<&Ingest> {
        match self {
            Self::Committed { ingest, .. } => Some(ingest),
            Self::AlreadyCommitted { .. } => None,
        }
    }

    /// The policy epoch evaluated at commit time, when this run committed.
    #[must_use]
    pub const fn policy_epoch(&self) -> Option<u64> {
        match self {
            Self::Committed { policy_epoch, .. } => Some(*policy_epoch),
            Self::AlreadyCommitted { .. } => None,
        }
    }

    /// Number of outbox hooks left pending for retry (`0` for replays).
    #[must_use]
    pub fn pending_outbox_count(&self) -> usize {
        match self {
            Self::Committed { pending_outbox, .. } => pending_outbox.len(),
            Self::AlreadyCommitted { .. } => 0,
        }
    }

    /// Whether any outbox hooks remain pending for retry.
    #[must_use]
    pub fn has_pending_outbox(&self) -> bool {
        self.pending_outbox_count() > 0
    }
}

/// The carrier check, part of the fixed gate: the envelope must be
/// an events carrier, its payload must decode as a chain event,
/// and the envelope signer must be that event's author. Failures
/// are gate refusals, so no hook ever sees a carried object that
/// fails them.
fn check_carrier(envelope: &Envelope) -> Result<Event, LifecycleRejection> {
    if envelope.body.domain != EVENTS_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the events carrier domain",
            },
        )));
    }
    let event = chain::decode(&envelope.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable chain event",
        }))
    })?;
    if *event.header.verifying_key.as_bytes() != envelope.body.key {
        return Err(LifecycleRejection::Gate(
            AdmissionRejection::SignerBinding {
                signer_id: envelope.body.signer_id.clone(),
                problem: "the envelope signer is not the event author",
            },
        ));
    }
    Ok(event)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::{Body, PayloadId, SUITE_ED25519};
    use id_store::chain::{ChainExt, sign};
    use p2panda_core::SigningKey;

    const RAW: HashProfile = HashProfile::RawBlake3_256;
    const TENANT: &str = "tenant-a";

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
            payload_id: PayloadId::of(RAW, &event.bytes).unwrap(),
            payload_length: event.bytes.len() as u64,
        };
        Envelope {
            body,
            payload: event.bytes.clone(),
            signature: [0_u8; 64],
        }
    }

    #[test]
    fn carrier_check_accepts_a_matching_event_and_envelope() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, EVENTS_DOMAIN, *key.verifying_key().as_bytes());
        let decoded = check_carrier(&envelope).unwrap();
        assert_eq!(decoded.id, event.id);
    }

    #[test]
    fn carrier_check_refuses_a_foreign_domain() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, "id/other", *key.verifying_key().as_bytes());
        let err = check_carrier(&envelope).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn carrier_check_refuses_bytes_that_are_not_a_chain_event() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let mut envelope = carrier_envelope(&event, EVENTS_DOMAIN, *key.verifying_key().as_bytes());
        envelope.payload = vec![9; 8];
        let err = check_carrier(&envelope).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn carrier_check_refuses_an_envelope_signer_who_is_not_the_author() {
        let event = chain_event(11);
        let other = SigningKey::from_bytes(&[22; 32]);
        let envelope = carrier_envelope(&event, EVENTS_DOMAIN, *other.verifying_key().as_bytes());
        let err = check_carrier(&envelope).unwrap_err();
        assert_eq!(err.stage(), "gate");
        assert_eq!(err.class(), "signer_binding");
    }

    #[test]
    fn batch_admission_item_builders_preserve_optional_body() {
        let event = chain_event(11);
        let key = SigningKey::from_bytes(&[11; 32]);
        let envelope = carrier_envelope(&event, EVENTS_DOMAIN, *key.verifying_key().as_bytes());
        let ctx = AdmissionContext::new("alice", TENANT, "admission:write").unwrap();
        let op_plain = OperationId::new("op-plain").unwrap();
        let plain = BatchAdmissionItem::new(op_plain.clone(), &envelope, &ctx);
        assert_eq!(plain.operation_id, op_plain);
        assert!(plain.body.is_none());
        assert!(!plain.has_body());
        assert_eq!(plain.body_len(), 0);

        let op_body = OperationId::new("op-body").unwrap();
        let body = b"payload-body";
        let with_body = BatchAdmissionItem::with_body(op_body.clone(), &envelope, body, &ctx);
        assert_eq!(with_body.operation_id, op_body);
        assert_eq!(with_body.body, Some(body.as_slice()));
        assert!(with_body.has_body());
        assert_eq!(with_body.body_len(), body.len());
    }
}
