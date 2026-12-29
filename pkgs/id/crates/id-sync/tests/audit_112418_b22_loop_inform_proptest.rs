//! Property-based tests for `b22_loop_inform` duplicate/loop detection,
//! rollback switch, notice verification, and refusal invariants (`Refs #10230`).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{HOP_CEILING, OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    }
}

proptest! {
    #[test]
    fn prop_direct_arrival_runs_once_then_duplicates_and_respects_rollback_switch(
        origin_seed in arb_seed(),
        local_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        outcome in arb_seed(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 0u64..=10_000u64,
        ttl in 10u64..=10_000u64,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let local_key = SigningKey::from_bytes(&local_seed);
        let binding = make_binding(query_digest, scope, issued_at, ttl, max_hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let now = issued_at;

        let mut informer = LoopInformer::new(local_key, 16, 60);
        prop_assert!(informer.inform_duplicates());

        // First addressed arrival runs.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in-flight yields DuplicateInFlight notice.
        let second = informer.arrive(&query, &[], true, now);
        prop_assert!(!second.should_run());
        prop_assert_eq!(second.as_str(), "duplicate");
        let Some(notice) = second.notice() else {
            prop_assert!(false, "expected duplicate notice when inform_duplicates is true");
            unreachable!();
        };
        prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert!(!notice.kind.is_loop());
        prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(verify_notice(&query, notice), Ok(()));

        // Rollback switch suppresses duplicate notices.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let suppressed = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(suppressed, Arrival::Duplicate { completed: None, notice: None });

        // Re-enable and complete: subsequent duplicate carries DuplicateCompleted outcome.
        informer.set_inform_duplicates(true);
        let outcome_id: OutcomeId = outcome;
        prop_assert_eq!(informer.complete(&query, outcome_id), Ok(()));
        let completed_dup = informer.arrive(&query, &[], true, now);
        let Some(done_notice) = completed_dup.notice() else {
            prop_assert!(false, "expected completed duplicate notice");
            unreachable!();
        };
        prop_assert_eq!(
            done_notice.kind,
            NoticeKind::DuplicateCompleted { outcome: outcome_id }
        );
        prop_assert_eq!(verify_notice(&query, done_notice), Ok(()));
    }

    #[test]
    fn prop_direct_unaddressed_is_refused(
        origin_seed in arb_seed(),
        local_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 0u64..=10_000u64,
        ttl in 10u64..=10_000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let local_key = SigningKey::from_bytes(&local_seed);
        let binding = make_binding(query_digest, scope, issued_at, ttl, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut informer = LoopInformer::new(local_key, 8, 60);
        let arrival = informer.arrive(&query, &[], false, issued_at);
        prop_assert_eq!(&arrival, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!arrival.should_run());
        prop_assert_eq!(arrival.as_str(), "refused");
        prop_assert_eq!(Refusal::NotAddressed.as_str(), "not_addressed");
    }

    #[test]
    fn prop_relayed_loop_is_detected_and_verifies(
        origin_seed in arb_seed(),
        relay_a_seed in arb_seed(),
        relay_b_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 0u64..=10_000u64,
        ttl in 10u64..=10_000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a_key = SigningKey::from_bytes(&relay_a_seed);
        let relay_b_key = SigningKey::from_bytes(&relay_b_seed);
        let peer_a = relay_a_key.verifying_key().to_bytes();
        let peer_b = relay_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a != peer_b);

        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, scope, issued_at, ttl, 3);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        // Relay A forwards to Relay B, then Relay B forwards back to Relay A.
        let g1 = RelayGrant::issue(&relay_a_key, &query, None, peer_b, expires_at);
        let g2 = RelayGrant::issue(&relay_b_key, &query, Some(&g1), peer_a, expires_at);

        let mut informer_a = LoopInformer::new(relay_a_key, 16, 60);
        // Disable duplicate notices to confirm loops are ALWAYS reported.
        informer_a.set_inform_duplicates(false);

        let arrival = informer_a.arrive(&query, &[g1, g2], false, issued_at);
        prop_assert!(!arrival.should_run());
        prop_assert_eq!(arrival.as_str(), "loop");
        let Some(notice) = arrival.notice() else {
            prop_assert!(false, "expected loop notice");
            unreachable!();
        };
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.kind.as_str(), "loop");
        prop_assert_eq!(verify_notice(&query, notice), Ok(()));

        // Recipients always include sender and origin without duplicates.
        let recips = notice.recipients();
        prop_assert!(recips.contains(&peer_b));
        prop_assert!(recips.contains(&query.origin));
        let unique_count = recips
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        prop_assert_eq!(recips.len(), unique_count);
    }

    #[test]
    fn prop_notice_tampering_is_rejected_by_verify_notice(
        origin_seed in arb_seed(),
        local_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        other_req in arb_seed(),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
        issued_at in 0u64..=10_000u64,
        ttl in 10u64..=10_000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let local_key = SigningKey::from_bytes(&local_seed);
        let binding = make_binding(query_digest, b"scope".to_vec(), issued_at, ttl, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        prop_assume!(other_req != query.request_id.0);

        let mut informer = LoopInformer::new(local_key, 8, 60);
        let _ = informer.arrive(&query, &[], true, issued_at);
        let dup = informer.arrive(&query, &[], true, issued_at);
        let Some(base_notice) = dup.notice().cloned() else {
            prop_assert!(false, "expected duplicate notice");
            unreachable!();
        };

        // Signature tamper -> BadSignature.
        let mut bad_sig = base_notice.clone();
        bad_sig.signature[flip_idx] ^= flip_mask;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Wrong request id -> WrongRequest.
        let mut wrong_req = base_notice;
        wrong_req.request_id.0 = other_req;
        prop_assert_eq!(verify_notice(&query, &wrong_req), Err(NoticeError::WrongRequest));
    }

    #[test]
    fn prop_self_grant_is_refused(
        origin_seed in arb_seed(),
        relay_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        issued_at in 0u64..=10_000u64,
        ttl in 10u64..=10_000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let relay_peer = relay_key.verifying_key().to_bytes();

        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, b"self".to_vec(), issued_at, ttl, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let self_grant = RelayGrant::issue(&relay_key, &query, None, relay_peer, expires_at);

        let mut informer = LoopInformer::new(relay_key, 8, 60);
        let arrival = informer.arrive(&query, &[self_grant], false, issued_at);
        prop_assert_eq!(&arrival, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(!arrival.should_run());
        prop_assert_eq!(Refusal::SelfGrant.as_str(), "self_grant");
    }
}
