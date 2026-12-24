//! Property-based tests for federation B22 loop-inform notices and duplicate handling.
//!
//! Covers duplicate in-flight and completed notice emission, toggle behavior,
//! verifiable signed loop reports with retained relay chains, notice tampering
//! rejection paths, and expired-query refusal boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17_query_grants;

#[path = "../src/federation/slices/b22_loop_inform.rs"]
#[allow(dead_code)]
mod b22_loop_inform;

use b17_query_grants::{OriginQuery, RelayGrant};
use b20_request_identity::{OutcomeId, PeerKey, QueryBinding};
use b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const NOW: u64 = 500;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_id(seed: u8) -> PeerKey {
    key(seed).verifying_key().to_bytes()
}

fn make_query(origin_seed: u8, nonce: [u8; 32], max_hops: u32, expires_at: u64) -> OriginQuery {
    OriginQuery::sign(
        &key(origin_seed),
        nonce,
        QueryBinding {
            query_digest: [0x5a; 32],
            scope: b"public".to_vec(),
            issued_at: 100,
            expires_at,
            initial_max_hops: max_hops,
        },
    )
}

fn make_chain(query: &OriginQuery, route: &[u8], child: u8) -> Vec<RelayGrant> {
    let mut grants = Vec::with_capacity(route.len());
    for (idx, relay) in route.iter().enumerate() {
        let next = route.get(idx + 1).copied().unwrap_or(child);
        let grant = RelayGrant::issue(&key(*relay), query, grants.last(), peer_id(next), 900);
        grants.push(grant);
    }
    grants
}

proptest! {
    #[test]
    fn prop_duplicate_in_flight_and_completed_notices_verify(
        nonce in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        relay_seed in 2u8..=10,
        target_seed in 11u8..=20,
        inform_enabled in any::<bool>(),
    ) {
        let q = make_query(1, nonce, 4, 1000);
        let grants = make_chain(&q, &[relay_seed], target_seed);
        let mut informer = LoopInformer::new(key(target_seed), 32, 60);
        prop_assert_eq!(informer.peer(), peer_id(target_seed));
        informer.set_inform_duplicates(inform_enabled);

        let first = informer.arrive(&q, &grants, true, NOW);
        prop_assert_eq!(first, Arrival::Run);

        let dup_inflight = informer.arrive(&q, &grants, true, NOW + 1);
        match dup_inflight {
            Arrival::Duplicate { completed, notice } => {
                prop_assert!(completed.is_none());
                if inform_enabled {
                    let n = notice.expect("duplicate notice expected when enabled");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert!(n.preimage().starts_with(NOTICE_DOMAIN));
                    prop_assert_eq!(verify_notice(&q, &n), Ok(()));
                    let recips = n.recipients();
                    prop_assert!(recips.contains(&q.origin));
                    prop_assert!(recips.contains(&peer_id(relay_seed)));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate, got {other:?}"),
        }

        let outcome_id: OutcomeId = outcome;
        prop_assert!(informer.complete(&q, outcome_id).is_ok());

        let dup_done = informer.arrive(&q, &grants, true, NOW + 2);
        match dup_done {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome_id));
                if inform_enabled {
                    let n = notice.expect("completed duplicate notice expected when enabled");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome: outcome_id });
                    prop_assert_eq!(verify_notice(&q, &n), Ok(()));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate after completion, got {other:?}"),
        }
    }

    #[test]
    fn prop_loop_arrival_emits_verifiable_signed_loop_notice(
        nonce in any::<[u8; 32]>(),
        peer_a in 2u8..=10,
        peer_b in 11u8..=20,
    ) {
        let q = make_query(1, nonce, 6, 1000);
        // Route revisits peer_a: origin(1) -> peer_a -> peer_b -> peer_a.
        let grants = make_chain(&q, &[peer_a, peer_b], peer_a);
        let mut informer_a = LoopInformer::new(key(peer_a), 32, 60);

        let arrival = informer_a.arrive(&q, &grants, true, NOW);
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.reporter, peer_id(peer_a));
                prop_assert_eq!(notice.evidence.len(), grants.len());
                prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));
                prop_assert_eq!(verify_notice(&q, &notice), Ok(()));
                let recips = notice.recipients();
                prop_assert!(recips.contains(&q.origin));
                prop_assert!(recips.contains(&peer_id(peer_b)));
            }
            other => prop_assert!(false, "expected Loop, got {other:?}"),
        }
    }

    #[test]
    fn prop_notice_tampering_and_shape_errors_are_rejected(
        nonce in any::<[u8; 32]>(),
        peer_a in 2u8..=10,
        peer_b in 11u8..=20,
        bit_flip in 1u8..=255,
    ) {
        let q = make_query(1, nonce, 6, 1000);
        let grants = make_chain(&q, &[peer_a, peer_b], peer_a);
        let mut informer_a = LoopInformer::new(key(peer_a), 32, 60);

        let valid_notice = match informer_a.arrive(&q, &grants, true, NOW) {
            Arrival::Loop { notice } => notice,
            other => {
                prop_assert!(false, "expected Loop, got {other:?}");
                return Ok(());
            }
        };

        // 1. Tampering with signature bytes fails BadSignature.
        let mut bad_sig = valid_notice.clone();
        bad_sig.signature[0] ^= bit_flip;
        prop_assert_eq!(verify_notice(&q, &bad_sig), Err(NoticeError::BadSignature));

        // 2. Tampering with request_id fails WrongRequest.
        let mut wrong_req = valid_notice.clone();
        wrong_req.request_id.0[0] ^= bit_flip;
        prop_assert_eq!(verify_notice(&q, &wrong_req), Err(NoticeError::WrongRequest));

        // 3. Loop notice with empty evidence fails EvidenceShape even if validly signed.
        let mut empty_loop = Notice {
            request_id: valid_notice.request_id,
            origin: q.origin,
            reporter: peer_id(peer_a),
            sender: Some(peer_id(peer_b)),
            kind: NoticeKind::Loop,
            observed_at: NOW,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        empty_loop.sign(&key(peer_a));
        prop_assert_eq!(verify_notice(&q, &empty_loop), Err(NoticeError::EvidenceShape));

        // 4. DuplicateInFlight notice carrying non-empty evidence fails EvidenceShape.
        let mut dup_with_evidence = Notice {
            request_id: valid_notice.request_id,
            origin: q.origin,
            reporter: peer_id(peer_a),
            sender: Some(peer_id(peer_b)),
            kind: NoticeKind::DuplicateInFlight,
            observed_at: NOW,
            evidence: grants,
            signature: [0u8; 64],
        };
        dup_with_evidence.sign(&key(peer_a));
        prop_assert_eq!(
            verify_notice(&q, &dup_with_evidence),
            Err(NoticeError::EvidenceShape)
        );
    }

    #[test]
    fn prop_expired_query_is_refused(
        nonce in any::<[u8; 32]>(),
        expires_at in 100u64..=NOW,
        peer_a in 2u8..=10,
    ) {
        let q = make_query(1, nonce, 3, expires_at);
        let mut informer = LoopInformer::new(key(peer_a), 16, 30);
        let arrival = informer.arrive(&q, &[], true, NOW);
        prop_assert!(matches!(arrival, Arrival::Refused(Refusal::Chain(_))));
    }
}
