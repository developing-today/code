//! Property-based tests for `id_sync::federation::slices::b22_loop_inform` (#10230, #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    max_hops: u8,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn direct_arrival_run_duplicate_in_flight_completed_and_rollback_switch(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 10u64..100_000u64,
        ttl in 20u64..10_000u64,
        scope in "[a-z0-9._-]{1,16}".prop_map(|s: String| s.into_bytes()),
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let expires_at = issued_at.saturating_add(ttl);
        let query = make_query(&origin_key, nonce, query_digest, scope, issued_at, expires_at, 4);

        let mut informer = LoopInformer::new(peer_key, 8, 60);
        prop_assert!(informer.inform_duplicates());

        // Unaddressed direct arrival is refused with no notice.
        let unaddressed = informer.arrive(&query, &[], false, issued_at);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        // First addressed direct arrival runs.
        let first = informer.arrive(&query, &[], true, issued_at);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());

        // Second arrival while in-flight emits a verified DuplicateInFlight notice.
        let second = informer.arrive(&query, &[], true, issued_at.saturating_add(1));
        prop_assert!(!second.should_run());
        let Arrival::Duplicate { completed, notice } = second else {
            return Err(TestCaseError::fail("expected Duplicate for in-flight repeat"));
        };
        prop_assert_eq!(completed, None);
        let Some(notice) = notice else {
            return Err(TestCaseError::fail("expected notice when inform_duplicates is true"));
        };
        prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert_eq!(notice.recipients(), vec![query.origin]);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Completing then arriving again emits a verified DuplicateCompleted notice.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let third = informer.arrive(&query, &[], true, issued_at.saturating_add(2));
        let Arrival::Duplicate {
            completed: third_completed,
            notice: third_notice,
        } = third
        else {
            return Err(TestCaseError::fail("expected Duplicate after completion"));
        };
        prop_assert_eq!(third_completed, Some(outcome));
        let Some(third_notice) = third_notice else {
            return Err(TestCaseError::fail("expected completed duplicate notice"));
        };
        prop_assert_eq!(third_notice.kind, NoticeKind::DuplicateCompleted { outcome });
        prop_assert_eq!(verify_notice(&query, &third_notice), Ok(()));

        // Rollback switch suppresses duplicate notices while still suppressing rerun.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let suppressed = informer.arrive(&query, &[], true, issued_at.saturating_add(3));
        prop_assert_eq!(
            suppressed,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn signed_loop_detection_and_notice_verification_error_paths(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        other_nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        sig_flip_idx in 0usize..64usize,
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);
        prop_assume!(nonce != other_nonce);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, query_digest, String::from("scope.loop"), 100, 500, 4);
        let other_query = make_query(&origin_key, other_nonce, query_digest, String::from("scope.loop"), 100, 500, 4);

        // Build chain: peer_a grants peer_b, then peer_b grants peer_a back (loop at peer_a).
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, 400);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_id, 400);
        let grants = [g1, g2];

        let mut informer_a = LoopInformer::new(peer_a_key, 8, 60);
        // Even with duplicate notices disabled, loops are still detected and reported.
        informer_a.set_inform_duplicates(false);
        let arrival = informer_a.arrive(&query, &grants, false, 150);
        let Arrival::Loop { notice } = arrival else {
            return Err(TestCaseError::fail("expected Loop arrival when peer_a appears earlier in grant path"));
        };
        prop_assert_eq!(notice.kind, NoticeKind::Loop);
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.sender, Some(peer_b_id));
        prop_assert_eq!(notice.recipients(), vec![query.origin, peer_b_id]);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Checking against another query fails with WrongRequest.
        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        // Flipping any signature byte fails with BadSignature.
        let mut bad_sig = notice.clone();
        if let Some(byte) = bad_sig.signature.get_mut(sig_flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Stripping evidence from a loop notice and re-signing fails with EvidenceShape.
        let mut empty_evidence = notice;
        empty_evidence.evidence.clear();
        empty_evidence.sign(&SigningKey::from_bytes(&peer_a_seed));
        prop_assert_eq!(verify_notice(&query, &empty_evidence), Err(NoticeError::EvidenceShape));
    }

    #[test]
    fn self_grant_and_wrong_holder_are_refused_without_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, query_digest, String::from("scope.refuse"), 100, 500, 4);

        let self_grant = RelayGrant::issue(&peer_a_key, &query, None, peer_a_id, 400);
        let mut informer_a = LoopInformer::new(peer_a_key, 4, 30);
        prop_assert_eq!(
            informer_a.arrive(&query, &[self_grant], false, 150),
            Arrival::Refused(Refusal::SelfGrant)
        );

        let grant_to_b = RelayGrant::issue(&origin_key, &query, None, peer_b_id, 400);
        prop_assert_eq!(
            informer_a.arrive(&query, &[grant_to_b], false, 150),
            Arrival::Refused(Refusal::NotAddressed)
        );
    }
}
