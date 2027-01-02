#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::admission`
//! (run `100350`, `SyncAdmission::admit` carrier-gate refusal invariants).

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
    OperationId::new(format!("op-{tag}"))
        .map_err(|_| TestCaseError::fail("operation id construction failed"))
}

fn open_temp_store() -> Result<(tempfile::TempDir, EventStore), TestCaseError> {
    let dir = tempfile::tempdir().map_err(|_| TestCaseError::fail("tempdir creation failed"))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|_| TestCaseError::fail("event store open failed"))?;
    Ok((dir, store))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn sync_admit_rejects_any_foreign_domain_at_carrier_gate(
        domain in "[a-z]{1,8}/[a-z]{1,8}",
        payload in prop::collection::vec(any::<u8>(), 0..=24),
        now_ms in any::<u64>(),
        op_tag in any::<u64>(),
    ) {
        prop_assume!(domain.as_str() != SYNC_DOMAIN);
        let (_dir, mut store) = open_temp_store()?;
        let admission = make_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let envelope = build_envelope(&domain, [7_u8; 32], payload)?;
        let ctx = build_context("peer-a")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("foreign domain must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn sync_admit_rejects_non_chain_payload_bytes_at_carrier_gate(
        payload in prop::collection::vec(any::<u8>(), 0..=16),
        now_ms in any::<u64>(),
        op_tag in any::<u64>(),
    ) {
        let (_dir, mut store) = open_temp_store()?;
        let admission = make_admission(Arc::new(Mutex::new(RevocationRegistry::new())));
        let envelope = build_envelope(SYNC_DOMAIN, [9_u8; 32], payload)?;
        let ctx = build_context("peer-a")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("non-chain payload must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "malformed");
    }

    #[test]
    fn sync_admit_rejects_revoked_envelope_key_before_pipeline(
        seed in 1_u8..=250_u8,
        effective_from in 0_u64..=100_000_u64,
        delta in 0_u64..=100_000_u64,
        op_tag in any::<u64>(),
    ) {
        let now_ms = effective_from.saturating_add(delta);
        let event = build_chain_event(seed)?;
        let peer = SigningKey::from_bytes(&[seed; 32]);
        let key_bytes = *peer.verifying_key().as_bytes();
        let envelope = build_envelope(SYNC_DOMAIN, key_bytes, event.bytes)?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: format!("rev-key-{seed}"),
                subject: RevocationSubject::Key(key_bytes),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("revocation insert failed"))?;

        let (_dir, mut store) = open_temp_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context("peer-a")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("revoked envelope key must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }

    #[test]
    fn sync_admit_rejects_disabled_presenting_peer_before_pipeline(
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
                record_id: format!("rev-peer-{principal}"),
                subject: RevocationSubject::Peer(principal.clone()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("peer revocation insert failed"))?;

        let (_dir, mut store) = open_temp_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context(&principal)?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("disabled peer must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }

    #[test]
    fn sync_admit_rejects_relayed_event_from_revoked_author_key(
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
                record_id: format!("rev-author-{author_seed}"),
                subject: RevocationSubject::Key(*author.verifying_key().as_bytes()),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|_| TestCaseError::fail("author revocation insert failed"))?;

        let (_dir, mut store) = open_temp_store()?;
        let admission = make_admission(Arc::new(Mutex::new(registry)));
        let ctx = build_context("relay-peer")?;
        let op_id = build_op_id(op_tag)?;

        let err = match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Err(rejection) => rejection,
            Ok(_) => return Err(TestCaseError::fail("relayed revoked author must be rejected")),
        };
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }
}
