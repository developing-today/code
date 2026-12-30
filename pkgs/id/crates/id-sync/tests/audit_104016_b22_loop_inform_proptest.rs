#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b22_loop_inform`.
//!
//! Covers `Notice::preimage` domain separation and bit-flip sensitivity,
//! `Notice::recipients` deduplication, direct arrival + duplicate + completion +
//! rollback switch lifecycles, relayed loop detection with signed proof chains,
//! refusal paths (`NotAddressed`, `SelfGrant`, `Chain`, `LedgerFull`), and
//! adversarial `verify_notice` checks.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #[test]
    fn notice_preimage_domain_separation_and_recipients_dedup(
        req_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        reporter in any::<[u8; 32]>(),
        other_sender in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
    ) {
        prop_assume!(origin != other_sender);

        let n_direct = Notice {
            request_id: RequestId(req_id),
            origin,
            reporter,
            sender: None,
            kind: NoticeKind::DuplicateInFlight,
            observed_at,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        let pre_direct = n_direct.preimage();
        prop_assert!(pre_direct.starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(n_direct.recipients(), vec![origin]);

        let n_same_sender = Notice {
            sender: Some(origin),
            ..n_direct.clone()
        };
        prop_assert_eq!(n_same_sender.recipients(), vec![origin]);
        prop_assert_ne!(n_same_sender.preimage(), pre_direct);

        let n_relay_sender = Notice {
            sender: Some(other_sender),
            kind: NoticeKind::DuplicateCompleted { outcome },
            ..n_direct.clone()
        };
        prop_assert_eq!(n_relay_sender.recipients(), vec![origin, other_sender]);
        prop_assert_ne!(n_relay_sender.preimage(), n_same_sender.preimage());

        let n_loop = Notice {
            kind: NoticeKind::Loop,
            ..n_direct
        };
        prop_assert_ne!(n_loop.preimage(), &pre_direct);
    }

    #[test]
    fn direct_arrival_duplicate_complete_and_rollback_switch(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..32),
        t0 in 0u64..1_000_000,
        ttl in 10u64..10_000,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let peer_key = key_from_seed(peer_seed);
        let query = make_query(&origin_key, nonce, digest, scope, t0, ttl, 4);

        let mut informer = LoopInformer::new(peer_key, 8, 30);

        // Direct arrival not addressed to this peer is refused with no notice.
        let unaddressed = informer.arrive(&query, &[], false, t0);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        // First addressed arrival runs locally.
        let first = informer.arrive(&query, &[], true, t0);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());

        // Second arrival while in flight produces a verified DuplicateInFlight notice.
        let dup_in_flight = informer.arrive(&query, &[], true, t0 + 1);
        prop_assert!(!dup_in_flight.should_run());
        match &dup_in_flight {
            Arrival::Duplicate { completed, notice } => {
                prop_assert!(completed.is_none());
                let n = notice.as_ref().unwrap();
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert_eq!(n.sender, None);
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate in flight, got {:?}", other),
        }

        // Complete the request and verify DuplicateCompleted carries the cached outcome.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let dup_done = informer.arrive(&query, &[], true, t0 + 2);
        match &dup_done {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(*completed, Some(outcome));
                let n = notice.as_ref().unwrap();
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate completed, got {:?}", other),
        }

        // Rollback switch suppresses duplicate notices while preserving duplicate classification.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let dup_silent = informer.arrive(&query, &[], true, t0 + 3);
        prop_assert_eq!(
            dup_silent,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn relayed_loop_produces_verifiable_signed_proof_even_when_duplicate_notices_disabled(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let peer_a_key = key_from_seed(peer_a_seed);
        let peer_b_key = key_from_seed(peer_b_seed);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a_id != peer_b_id);

        let query = make_query(&origin_key, nonce, digest, b"scope-loop".to_vec(), t0, 100, 4);
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, t0 + 90);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_id, t0 + 80);
        let chain = vec![g1, g2];

        let mut informer_a = LoopInformer::new(peer_a_key, 8, 30);
        // Loop detection and reporting remain active even when duplicate notices are off.
        informer_a.set_inform_duplicates(false);

        let arrival = informer_a.arrive(&query, &chain, false, t0 + 5);
        prop_assert!(!arrival.should_run());
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(notice.reporter, peer_a_id);
                prop_assert_eq!(notice.sender, Some(peer_b_id));
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => prop_assert!(false, "expected Loop, got {:?}", other),
        }
    }

    #[test]
    fn self_grant_wrong_holder_ledger_full_and_verify_notice_rejections(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        t0 in 0u64..1_000_000,
    ) {
        prop_assume!(nonce1 != nonce2);
        let origin_key = key_from_seed(origin_seed);
        let peer_a_key = key_from_seed(peer_a_seed);
        let peer_b_key = key_from_seed(peer_b_seed);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a_id != peer_b_id);

        let q1 = make_query(&origin_key, nonce1, digest, b"s".to_vec(), t0, 100, 4);
        let q2 = make_query(&origin_key, nonce2, digest, b"s".to_vec(), t0, 100, 4);

        let mut informer_a = LoopInformer::new(peer_a_key.clone(), 1, 30);

        // Self-grant (A -> A) is refused.
        let self_grant = RelayGrant::issue(&peer_a_key, &q1, None, peer_a_id, t0 + 90);
        prop_assert_eq!(
            informer_a.arrive(&q1, &[self_grant], false, t0 + 1),
            Arrival::Refused(Refusal::SelfGrant)
        );

        // Chain granted to B arriving at A is NotAddressed.
        let grant_to_b = RelayGrant::issue(&peer_a_key, &q1, None, peer_b_id, t0 + 90);
        prop_assert_eq!(
            informer_a.arrive(&q1, std::slice::from_ref(&grant_to_b), false, t0 + 1),
            Arrival::Refused(Refusal::NotAddressed)
        );

        // Fill capacity = 1 with q1, then q2 must fail with LedgerFull.
        prop_assert_eq!(informer_a.arrive(&q1, &[], true, t0 + 1), Arrival::Run);
        prop_assert_eq!(
            informer_a.arrive(&q2, &[], true, t0 + 2),
            Arrival::Refused(Refusal::LedgerFull)
        );

        // Capture a valid duplicate notice and verify adversarial mutations fail.
        let dup = informer_a.arrive(&q1, &[], true, t0 + 2);
        let valid_notice = dup.notice().unwrap().clone();
        prop_assert_eq!(verify_notice(&q1, &valid_notice), Ok(()));
        prop_assert_eq!(verify_notice(&q2, &valid_notice), Err(NoticeError::WrongRequest));

        let mut bad_sig = valid_notice.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(verify_notice(&q1, &bad_sig), Err(NoticeError::BadSignature));

        let mut bad_shape_dup = valid_notice.clone();
        bad_shape_dup.evidence = vec![grant_to_b.clone()];
        bad_shape_dup.sign(&peer_a_key);
        prop_assert_eq!(verify_notice(&q1, &bad_shape_dup), Err(NoticeError::EvidenceShape));

        let mut bad_shape_loop = valid_notice;
        bad_shape_loop.kind = NoticeKind::Loop;
        bad_shape_loop.sign(&peer_a_key);
        prop_assert_eq!(verify_notice(&q1, &bad_shape_loop), Err(NoticeError::EvidenceShape));

        // A valid grant A -> B does not visit B, so a loop notice forged by B fails NoSelfVisit.
        let mut forged_no_visit = Notice {
            request_id: q1.request_id,
            origin: q1.origin,
            reporter: peer_b_id,
            sender: Some(peer_a_id),
            kind: NoticeKind::Loop,
            observed_at: t0 + 2,
            evidence: vec![grant_to_b],
            signature: [0u8; 64],
        };
        forged_no_visit.sign(&peer_b_key);
        prop_assert_eq!(verify_notice(&q1, &forged_no_visit), Err(NoticeError::NoSelfVisit));
    }
}
