#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::admission`
//! (run `142246`, `SyncAdmission::admit_shared` over `SharedEventStore`
//! and temporal `effective_from` revocation boundaries).

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_store::store_traits::SharedEventStore;
use id_sync::admission::{SYNC_DOMAIN, SyncAdmission};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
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

fn make_admission(revocations: Arc<Mutex<RevocationRegistry>>) -> SyncAdmission {
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn build_chain_event(seed: u8) -> Result<Event, TestCaseError> {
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
    sign(&key, 0, None, None, ext).map_err(|_| TestCaseError::fail("chain event signing failed"))
}

fn build_envelope(
    domain: &str,
    key: [u8; 32],
    payload: Vec<u8>,
) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)
        .map_err(|_| TestCaseError::fail("payload id computation failed"))?;
    let payload_length = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    let body = Body {
        domain: domain.to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "peer-a".to_owned(),
        key,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Ok(Envelope {
        body,
        payload,
        signature: [0_u8; 64],
    })
}

fn build_context(principal: &str) -> Result<AdmissionContext, TestCaseError> {
    AdmissionContext::new(principal, "tenant-a", "admission:write")
        .map_err(|_| TestCaseError::fail("admission context construction failed"))
}

fn build_op_id(tag: u64) -> Result<OperationId, TestCaseError> {
    OperationId::new(format!("shared-op-{tag}"))
        .map_err(|_| TestCaseError::fail("operation id construction failed"))
}

fn open_shared_store() -> Result<(tempfile::TempDir, SharedEventStore<EventStore>), TestCaseError> {
    let dir = tempfile::tempdir().map_err(|_| TestCaseError::fail("tempdir creation failed"))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|_| TestCaseError::fail("event store open failed"))?;
    Ok((dir, SharedEventStore::new(store)))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn admit_shared_rejects_foreign_domain_matching_admit(
        domain in "[a-z]{1,8}/[a-z]{1,8}",
        payload in prop::collection::vec(any::<u8>(), 0..=24),
        now_ms in any::<u64>(),
        op_tag in any::<u64>(),
    ) {
        prop_assume!(domain.as_str() != SYNC_DOMAIN);
        let (_dir, shared) = open_shared_store()?;
        let admission = make_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let envelope = build_envelope(&domain, [5_u8; 32], payload)?;
        let ctx = build_context("peer-a")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit_shared(&shared, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("foreign domain must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn admit_shared_rejects_non_chain_payload_matching_admit(
        payload in prop::collection::vec(any::<u8>(), 0..=16),
        now_ms in any::<u64>(),
        op_tag in any::<u64>(),
    ) {
        let (_dir, shared) = open_shared_store()?;
        let admission = make_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let envelope = build_envelope(SYNC_DOMAIN, [6_u8; 32], payload)?;
        let ctx = build_context("peer-a")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit_shared(&shared, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("non-chain payload must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn admit_shared_enforces_revocation_effective_from_boundary(
        seed in 1_u8..=250_u8,
        effective_from in 1_u64..=500_000_u64,
        op_before in any::<u64>(),
        op_at in any::<u64>(),
    ) {
        let event = build_chain_event(seed)?;
        let peer = SigningKey::from_bytes(&[seed; 32]);
        let key_bytes = *peer.verifying_key().as_bytes();
        let envelope = build_envelope(SYNC_DOMAIN, key_bytes, event.bytes)?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-boundary-{seed}"),
                subject: RevocationSubject::Key(key_bytes),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("revocation insert failed"))?;

        let (_dir, shared) = open_shared_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context("peer-a")?;

        // Strictly before `effective_from`, carrier revocation must not trigger.
        if let Err(before_err) = admission.admit_shared(
            &shared,
            build_op_id(op_before)?,
            &envelope,
            &ctx,
            effective_from - 1,
        ) {
            let rendered = format!("{before_err:?}");
            prop_assert!(!rendered.contains("the envelope key is revoked at admission time"));
        }

        // At `effective_from`, carrier revocation must refuse at the policy gate.
        let at_err = match admission.admit_shared(
            &shared,
            build_op_id(op_at)?,
            &envelope,
            &ctx,
            effective_from,
        ) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("revocation at effective_from must reject")),
        };
        prop_assert_eq!(at_err.stage(), "gate");
        prop_assert_eq!(at_err.class(), "policy");
    }

    #[test]
    fn admit_shared_enforces_relayed_author_revocation_at_effective_from(
        author_seed in 1_u8..=120_u8,
        peer_seed in 121_u8..=240_u8,
        effective_from in 0_u64..=100_000_u64,
        delta in 0_u64..=100_000_u64,
        op_tag in any::<u64>(),
    ) {
        let now_ms = effective_from.saturating_add(delta);
        let event = build_chain_event(author_seed)?;
        let author = SigningKey::from_bytes(&[author_seed; 32]);
        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let envelope = build_envelope(SYNC_DOMAIN, *peer.verifying_key().as_bytes(), event.bytes)?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-shared-author-{author_seed}"),
                subject: RevocationSubject::Key(*author.verifying_key().as_bytes()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("author revocation insert failed"))?;

        let (_dir, shared) = open_shared_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context("relay-peer")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit_shared(&shared, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("relayed revoked author must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }

    #[test]
    fn admit_shared_rejects_disabled_peer_at_effective_from_boundary(
        seed in 1_u8..=250_u8,
        principal in "[a-z][a-z0-9_-]{2,15}",
        effective_from in 0_u64..=100_000_u64,
        delta in 0_u64..=100_000_u64,
        op_tag in any::<u64>(),
    ) {
        let now_ms = effective_from.saturating_add(delta);
        let event = build_chain_event(seed)?;
        let peer = SigningKey::from_bytes(&[seed; 32]);
        let envelope = build_envelope(SYNC_DOMAIN, *peer.verifying_key().as_bytes(), event.bytes)?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-shared-peer-{principal}"),
                subject: RevocationSubject::Peer(principal.clone()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("peer revocation insert failed"))?;

        let (_dir, shared) = open_shared_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context(&principal)?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit_shared(&shared, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("disabled peer must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }
}
