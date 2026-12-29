//! Property-based tests for `federation::slices::b22_loop_inform` (#10230).
//!
//! Covers direct and relayed arrivals, duplicate in-flight/completed notices,
//! rollback switch (`set_inform_duplicates`), loop detection with signed chain
//! evidence, refusal paths (`NotAddressed`, `SelfGrant`, `Replay`, `LedgerFull`),
//! and recipient-side `verify_notice` tamper rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{HOP_CEILING, OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{DedupError, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    expires_at: u64,
    max_hops: u32,
) -> OriginQuery {
    OriginQuery::sign(
        origin_key,
        nonce,
        QueryBinding {
            query_digest,
            scope: b"world:sync".to_vec(),
            issued_at: 100,
            expires_at,
            initial_max_hops: max_hops,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn direct_arrival_duplicates_rollback_switch_and_notice_verification(
        origin_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        outcome in arb_bytes32(),
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let query = make_query(&origin_key, nonce, query_digest, 1_000, 4);

        let mut informer = LoopInformer::new(peer_key, 8, 60);
        prop_assert!(informer.inform_duplicates());

        // Unaddressed direct arrival is refused with no notice.
        let unaddr = informer.arrive(&query, &[], false, 200);
        prop_assert_eq!(&unaddr, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!unaddr.should_run());
        prop_assert!(unaddr.notice().is_none());

        // First addressed arrival runs.
        let first = informer.arrive(&query, &[], true, 200);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());

        // In-flight duplicate produces a verifiable DuplicateInFlight notice.
        let dup_if = informer.arrive(&query, &[], true, 210);
        prop_assert_eq!(dup_if.as_str(), "duplicate");
        let n_if = dup_if.notice().expect("duplicate notice expected").clone();
        prop_assert_eq!(n_if.kind, NoticeKind::DuplicateInFlight);
        prop_assert_eq!(n_if.recipients(), vec![query.origin]);
        prop_assert_eq!(verify_notice(&query, &n_if), Ok(()));

        // Completing records outcome; completed duplicate carries cached outcome.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let dup_done = informer.arrive(&query, &[], true, 220);
        match &dup_done {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(*completed, Some(outcome));
                let n = notice.as_ref().expect("completed notice expected");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate, got {:?}", other),
        }

        // Rollback switch suppresses duplicate notices while still deduplicating.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let silent = informer.arrive(&query, &[], true, 230);
        prop_assert_eq!(
            silent,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn relayed_loop_produces_verifiable_evidence_notice_and_tamper_fails(
        origin_seed in arb_bytes32(),
        peer_a_seed in arb_bytes32(),
        peer_b_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        sig_byte in 0usize..64,
    ) {
        prop_assume!(origin_seed != peer_a_seed);
        prop_assume!(origin_seed != peer_b_seed);
        prop_assume!(peer_a_seed != peer_b_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a = SigningKey::from_bytes(&peer_a_seed);
        let peer_b = SigningKey::from_bytes(&peer_b_seed);
        let pk_a = peer_a.verifying_key().to_bytes();
        let pk_b = peer_b.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, query_digest, 1_000, HOP_CEILING);
        let g0 = RelayGrant::issue(&peer_a, &query, None, pk_b, 900);
        let g1 = RelayGrant::issue(&peer_b, &query, Some(&g0), pk_a, 850);

        let mut informer_a = LoopInformer::new(peer_a, 8, 60);
        let arrival = informer_a.arrive(&query, &[g0, g1], true, 300);
        prop_assert_eq!(arrival.as_str(), "loop");
        let notice = arrival.notice().expect("loop notice expected").clone();
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(notice.recipients(), vec![query.origin, pk_b]);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Tampered signature -> BadSignature
        let mut bad_sig = notice.clone();
        bad_sig.signature[sig_byte] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Empty evidence on loop notice (re-signed) -> EvidenceShape
        let mut empty_ev = notice.clone();
        empty_ev.evidence.clear();
        let peer_a_again = SigningKey::from_bytes(&peer_a_seed);
        empty_ev.sign(&peer_a_again);
        prop_assert_eq!(verify_notice(&query, &empty_ev), Err(NoticeError::EvidenceShape));

        // Wrong query -> WrongRequest
        let other_query = make_query(&origin_key, [0xEEu8; 32], query_digest, 1_000, HOP_CEILING);
        if other_query.request_id != query.request_id {
            prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));
        }
    }

    #[test]
    fn self_grant_replay_and_ledger_full_are_refused_without_notice(
        origin_seed in arb_bytes32(),
        peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        digest_a in arb_bytes32(),
        digest_b in arb_bytes32(),
    ) {
        prop_assume!(origin_seed != peer_seed);
        prop_assume!(digest_a != digest_b);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let pk_peer = peer_key.verifying_key().to_bytes();

        let query_a = make_query(&origin_key, nonce, digest_a, 1_000, 4);
        let self_grant = RelayGrant::issue(&peer_key, &query_a, None, pk_peer, 900);

        let mut informer = LoopInformer::new(peer_key, 1, 60);
        prop_assert_eq!(
            informer.arrive(&query_a, &[self_grant], true, 200),
            Arrival::Refused(Refusal::SelfGrant)
        );
        prop_assert_eq!(
            informer.complete(&query_a, [1u8; 32]),
            Err(DedupError::UnknownRequest)
        );

        // Admit query_a; same nonce with different digest_b is Replay.
        prop_assert_eq!(informer.arrive(&query_a, &[], true, 200), Arrival::Run);
        let query_replay = make_query(&origin_key, nonce, digest_b, 1_000, 4);
        prop_assert_eq!(
            informer.arrive(&query_replay, &[], true, 200),
            Arrival::Refused(Refusal::Replay)
        );

        // Capacity is 1, so a brand-new nonce is refused as LedgerFull.
        let mut other_nonce = nonce;
        other_nonce[0] ^= 0xFF;
        let query_full = make_query(&origin_key, other_nonce, digest_b, 1_000, 4);
        prop_assert_eq!(
            informer.arrive(&query_full, &[], true, 200),
            Arrival::Refused(Refusal::LedgerFull)
        );
    }
}
