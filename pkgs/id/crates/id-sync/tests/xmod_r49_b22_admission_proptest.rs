//! Run 49 cross-module property-based tests for `federation::slices::b22_loop_inform`
//! and `admission` (`Refs #4406`).
//!
//! Note: `VerifiedBridgeBatchReceipt::after_authenticated_transport` is `pub(crate)`
//! by design (unforgeable outside `id-sync`), so the direct `BridgeBatchAdmission`
//! proptests live in-crate under `id_sync::admission::tests::proptests`, while this
//! integration test exercises the public `SyncAdmission` and `BridgeBatchAdmission`
//! surfaces alongside `b22_loop_inform`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::hex::hex_encode;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign as sign_chain_event};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, verify_notice,
};
use proptest::prelude::*;

struct TestAllowReauthorizer;

impl Reauthorizer for TestAllowReauthorizer {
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

fn make_binding(query_digest: [u8; 32], issued_at: u64, ttl: u64, max_hops: u32) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope: b"scope-r49".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    }
}

fn make_chain_event(seed: u8) -> Event {
    let key = p2panda_core::SigningKey::from_bytes(&[seed; 32]);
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
    sign_chain_event(&key, 0, None, None, ext).unwrap()
}

fn make_sync_admission(
    peer_id: &str,
    peer_key: [u8; 32],
    revocations: Arc<Mutex<RevocationRegistry>>,
) -> SyncAdmission {
    let mut directory = StaticSignerDirectory::new();
    directory.register(peer_id.to_owned(), peer_key);
    let gate = AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    );
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(TestAllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

fn make_sync_envelope(peer_id: &str, peer_key: &SigningKey, event: &Event) -> Envelope {
    let body = Body {
        domain: SYNC_DOMAIN.to_owned(),
        context: "tenant-r49".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: peer_id.to_owned(),
        key: peer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &event.bytes).unwrap(),
        payload_length: u64::try_from(event.bytes.len()).unwrap(),
    };
    Envelope::sign(body, event.bytes.clone(), peer_key).unwrap()
}

proptest! {
    #[test]
    fn b22_direct_arrival_runs_then_emits_verifiable_duplicate_notices(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in 10u64..10_000u64,
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let binding = make_binding(query_digest, now, 600, 4);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut informer = LoopInformer::new(peer_key, 16, 60);
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        // Repeat while in flight emits a verifiable DuplicateInFlight notice.
        match informer.arrive(&query, &[], true, now + 1) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                let n = notice.expect("duplicate notice enabled by default");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate in flight, got {other:?}"),
        }

        // Complete the request and verify DuplicateCompleted notice carries cached outcome.
        informer.complete(&query, outcome).unwrap();
        match informer.arrive(&query, &[], true, now + 2) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                let n = notice.expect("duplicate completed notice");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate completed, got {other:?}"),
        }
    }

    #[test]
    fn b22_rollback_switch_suppresses_duplicate_notice_without_rerunning(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let query = OriginQuery::sign(&origin_key, nonce, make_binding(query_digest, 100, 300, 3));

        let mut informer = LoopInformer::new(peer_key, 8, 30);
        informer.set_inform_duplicates(false);
        prop_assert_eq!(informer.arrive(&query, &[], true, 100), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&query, &[], true, 101),
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );
    }

    #[test]
    fn b22_two_hop_cycle_emits_verifiable_loop_notice_and_rejects_tampering(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
    ) {
        prop_assume!(origin_seed != peer_a_seed);
        prop_assume!(origin_seed != peer_b_seed);
        prop_assume!(peer_a_seed != peer_b_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peer_a_pub = peer_a_key.verifying_key().to_bytes();
        let peer_b_pub = peer_b_key.verifying_key().to_bytes();

        let query = OriginQuery::sign(&origin_key, nonce, make_binding(query_digest, 100, 500, 4));
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_pub, 550);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_pub, 540);
        let chain = vec![g1, g2];

        let mut informer_a = LoopInformer::new(peer_a_key, 8, 30);
        match informer_a.arrive(&query, &chain, false, 110) {
            Arrival::Loop { mut notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                let recipients = notice.recipients();
                prop_assert!(recipients.contains(&query.origin));
                prop_assert!(recipients.contains(&peer_b_pub));

                notice.signature[sig_byte_idx] ^= 0x01;
                prop_assert_eq!(verify_notice(&query, &notice), Err(NoticeError::BadSignature));
            }
            other => prop_assert!(false, "expected Arrival::Loop, got {other:?}"),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn admission_sync_commits_and_replays_idempotently(
        author_seed in 1u8..=240u8,
        peer_seed in 1u8..=250u8,
        now_ms in 1u64..100_000u64,
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let bridge = BridgeBatchAdmission::memory("tenant-r49", Arc::clone(&revocations));
        prop_assert_eq!(bridge.binding_id(), "tenant-r49");
        prop_assert!(bridge.allows_topic("http/pull"));

        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let admission = make_sync_admission(&peer_id, peer_pub, revocations);
        let event = make_chain_event(author_seed);
        let envelope = make_sync_envelope(&peer_id, &peer_key, &event);
        let context = AdmissionContext::new(&peer_id, "tenant-r49", "admission:write").unwrap();
        let op_id = OperationId::new(format!("op-r49-{author_seed}-{peer_seed}")).unwrap();

        let first = admission
            .admit(&mut store, op_id.clone(), &envelope, &context, now_ms)
            .unwrap();
        match first {
            SyncAdmissionOutcome::Committed { ingest, .. } => {
                prop_assert!(
                    matches!(ingest, Ingest::Accepted { .. }),
                    "expected Accepted, got {ingest:?}"
                );
            }
            other => prop_assert!(false, "expected Committed, got {other:?}"),
        }

        let replay = admission
            .admit(&mut store, op_id, &envelope, &context, now_ms + 1)
            .unwrap();
        prop_assert!(
            matches!(replay, SyncAdmissionOutcome::AlreadyCommitted { .. }),
            "expected AlreadyCommitted, got {replay:?}"
        );
    }

    #[test]
    fn admission_sync_refuses_revoked_author_key(
        author_seed in 1u8..=250u8,
        effective_from in 0u64..1000u64,
        delta in 0u64..1000u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let author_key = p2panda_core::SigningKey::from_bytes(&[author_seed; 32]);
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

        let peer_key = SigningKey::from_bytes(&[author_seed.wrapping_add(1); 32]);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let peer_id = hex_encode(&peer_pub);
        let admission = make_sync_admission(&peer_id, peer_pub, Arc::new(Mutex::new(rev)));
        let event = make_chain_event(author_seed);
        let envelope = make_sync_envelope(&peer_id, &peer_key, &event);
        let context = AdmissionContext::new(&peer_id, "tenant-r49", "admission:write").unwrap();
        let op_id = OperationId::new(format!("op-r49-rev-{author_seed}")).unwrap();

        let err = admission
            .admit(
                &mut store,
                op_id,
                &envelope,
                &context,
                effective_from + delta,
            )
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");
        prop_assert_eq!(err.class(), "policy");
    }
}
