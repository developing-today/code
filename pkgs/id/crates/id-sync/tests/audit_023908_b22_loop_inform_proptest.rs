//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`.
//!
//! Run 214 (`id-sync-audit-023908-b22-loop-inform-v1`)
//! Refs #10230 #9110

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_seed: [u8; 32],
    nonce: [u8; 32],
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> OriginQuery {
    let origin_key = SigningKey::from_bytes(&origin_seed);
    let binding = QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops,
    };
    OriginQuery::sign(&origin_key, nonce, binding)
}

proptest! {
    #[test]
    fn direct_arrival_lifecycle_and_duplicate_notice_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<OutcomeId>(),
        scope in prop::collection::vec(any::<u8>(), 0..=24),
        now in 10u64..=10_000u64,
    ) {
        let query = make_query(origin_seed, nonce, query_digest, scope, now, now + 100, 3);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut informer = LoopInformer::new(peer_key, 16, 30);

        // Unaddressed direct arrival is refused with no notice.
        let unaddressed = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!unaddressed.should_run());
        prop_assert!(unaddressed.notice().is_none());

        // First addressed direct arrival runs locally.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in-flight emits a valid DuplicateInFlight notice.
        let second = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!second.should_run());
        let Arrival::Duplicate { completed, notice: Some(notice) } = second else {
            return Err(TestCaseError::fail("expected Duplicate with Some(notice)"));
        };
        prop_assert_eq!(completed, None);
        prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert!(!notice.kind.is_loop());
        prop_assert!(notice.evidence.is_empty());
        prop_assert_eq!(notice.sender, None);
        prop_assert_eq!(notice.recipients(), vec![query.origin]);
        prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Completing the request switches duplicate notices to DuplicateCompleted.
        prop_assert!(informer.complete(&query, outcome).is_ok());
        let third = informer.arrive(&query, &[], true, now + 2);
        let Arrival::Duplicate { completed, notice: Some(done_notice) } = third else {
            return Err(TestCaseError::fail("expected completed Duplicate with Some(notice)"));
        };
        prop_assert_eq!(completed, Some(outcome));
        prop_assert_eq!(done_notice.kind, NoticeKind::DuplicateCompleted { outcome });
        prop_assert_eq!(verify_notice(&query, &done_notice), Ok(()));

        // Rollback switch suppresses duplicate notices without rerunning.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let fourth = informer.arrive(&query, &[], true, now + 3);
        prop_assert_eq!(
            fourth,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn signed_loop_path_emits_verifiable_loop_notice_and_detects_tampering(
        origin_seed in any::<[u8; 32]>(),
        a_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        other_nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 10u64..=10_000u64,
        sig_flip_idx in 0usize..64usize,
        sig_flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(nonce != other_nonce);
        let a_key = SigningKey::from_bytes(&a_seed);
        let b_key = SigningKey::from_bytes(&b_seed);
        let a_pub = a_key.verifying_key().to_bytes();
        let b_pub = b_key.verifying_key().to_bytes();
        prop_assume!(a_pub != b_pub);

        let exp = now + 100;
        let query = make_query(origin_seed, nonce, query_digest, b"scope".to_vec(), now, exp, 4);
        let other_query = make_query(origin_seed, other_nonce, query_digest, b"scope".to_vec(), now, exp, 4);

        let g1 = RelayGrant::issue(&a_key, &query, None, b_pub, exp);
        let g2 = RelayGrant::issue(&b_key, &query, Some(&g1), a_pub, exp);

        let mut informer_a = LoopInformer::new(a_key.clone(), 16, 30);
        // Loop reporting must remain active even when duplicate notices are disabled.
        informer_a.set_inform_duplicates(false);

        let arrival = informer_a.arrive(&query, &[g1, g2], false, now + 5);
        prop_assert_eq!(arrival.as_str(), "loop");
        prop_assert!(!arrival.should_run());
        let Arrival::Loop { notice } = arrival else {
            return Err(TestCaseError::fail("expected Arrival::Loop"));
        };
        prop_assert_eq!(notice.kind, NoticeKind::Loop);
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(notice.sender, Some(b_pub));
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Verifying against another query fails with WrongRequest.
        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        // Flipping any signature byte fails with BadSignature.
        let mut bad_sig = notice.clone();
        bad_sig.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Re-signing a loop notice with empty evidence fails with EvidenceShape.
        let mut no_evidence = notice;
        no_evidence.evidence.clear();
        no_evidence.sign(&a_key);
        prop_assert_eq!(verify_notice(&query, &no_evidence), Err(NoticeError::EvidenceShape));
    }

    #[test]
    fn self_grant_is_always_refused_without_notice(
        origin_seed in any::<[u8; 32]>(),
        a_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 10u64..=10_000u64,
    ) {
        let a_key = SigningKey::from_bytes(&a_seed);
        let a_pub = a_key.verifying_key().to_bytes();
        let exp = now + 100;
        let query = make_query(origin_seed, nonce, query_digest, Vec::new(), now, exp, 3);
        let self_grant = RelayGrant::issue(&a_key, &query, None, a_pub, exp);

        let mut informer_a = LoopInformer::new(a_key, 16, 30);
        let arrival = informer_a.arrive(&query, &[self_grant], false, now + 1);
        prop_assert_eq!(&arrival, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(arrival.notice().is_none());
    }
}
