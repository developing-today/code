//! Run 49 cross-module property-based tests for `federation::slices::b22_loop_inform`
//! and `admission` (`Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::PipelineOutcome;
use id_store::chain::{ChainExt, Event, sign as sign_chain_event};
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::bridge::{VerifiedBridgeBatchReceipt, encode_batch};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, verify_notice,
};
/// Local copy of the crate's `pub(crate)` hex encoder (identical
/// algorithm): lower-case hex, two characters per byte. The module is
/// crate-private, so the test carries its own copy.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}
use proptest::prelude::*;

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
        let events = vec![make_chain_event(author_a), make_chain_event(author_b)];
        let wire = encode_batch(&events.iter().map(|e| e.bytes.clone()).collect::<Vec<_>>());
        let peer_key = p2panda_core::SigningKey::from_bytes(&[peer_seed; 32]);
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
        prop_assert!(matches!(first.pipeline, PipelineOutcome::Committed { .. }), "expected Committed");
        prop_assert_eq!(first.ingest.len(), 2);
        prop_assert!(first.ingest.iter().all(|o| matches!(o, Ingest::Accepted { .. })), "expected Accepted");

        let replay = admission
            .admit(&mut store, &receipt, "tenant-r49", "http/pull", &wire, now_ms + 1)
            .unwrap();
        prop_assert!(matches!(replay.pipeline, PipelineOutcome::AlreadyCommitted { .. }), "expected AlreadyCommitted");
    }

    #[test]
    fn admission_bridge_batch_refuses_revoked_author_key(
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

        let admission = BridgeBatchAdmission::memory("tenant-r49", Arc::new(Mutex::new(rev)));
        let event = make_chain_event(author_seed);
        let wire = encode_batch(&[event.bytes]);
        let peer_id = hex_encode(
            p2panda_core::SigningKey::from_bytes(&[author_seed.wrapping_add(1); 32])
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
