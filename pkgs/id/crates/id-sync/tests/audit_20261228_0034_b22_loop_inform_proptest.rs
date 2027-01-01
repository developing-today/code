//! Property-based tests for [`id_sync::federation::slices::b22_loop_inform`].
//!
//! Covers [`LoopInformer`] direct-arrival refusal, first-run acceptance,
//! in-flight and completed duplicate notices, rollback switch suppression,
//! [`Notice`] preimage/recipient invariants, and [`verify_notice`] checks.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::OriginQuery;
use id_sync::federation::slices::b20_request_identity::{OriginNonce, OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn direct_arrival_duplicates_completion_and_rollback_switch(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(b'a'..=b'z', 1..=16),
        outcome in any::<OutcomeId>(),
        issued_at in 0u64..=100_000u64,
        ttl in 2u64..=10_000u64,
        flip_index in 0usize..64usize,
    ) {
        prop_assume!(origin_seed != peer_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let expires_at = issued_at.saturating_add(ttl);
        let now = issued_at.saturating_add(1);

        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: 2,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut informer = LoopInformer::new(peer_key, 8, 60);
        prop_assert!(informer.inform_duplicates());

        // Unaddressed direct arrival is refused with no notice.
        let unaddressed = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!unaddressed.should_run());
        prop_assert!(unaddressed.notice().is_none());

        // First addressed direct arrival runs.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in flight emits a verifiable DuplicateInFlight notice.
        let dup_in_flight = informer.arrive(&query, &[], true, now);
        prop_assert!(!dup_in_flight.should_run());
        let Arrival::Duplicate {
            completed: None,
            notice: Some(mut in_flight_notice),
        } = dup_in_flight
        else {
            return Err(TestCaseError::fail(
                "in-flight duplicate must emit DuplicateInFlight notice",
            ));
        };
        prop_assert_eq!(in_flight_notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert!(!in_flight_notice.kind.is_loop());
        prop_assert_eq!(in_flight_notice.recipients(), vec![query.origin]);
        prop_assert!(in_flight_notice.preimage().starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(verify_notice(&query, &in_flight_notice), Ok(()));

        // Flipping a bit in the notice signature fails verify_notice.
        if let Some(byte) = in_flight_notice.signature.get_mut(flip_index) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(
            verify_notice(&query, &in_flight_notice),
            Err(NoticeError::BadSignature)
        );

        // Complete the request, then observe DuplicateCompleted notice.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let dup_done = informer.arrive(&query, &[], true, now);
        let Arrival::Duplicate {
            completed: Some(cached_outcome),
            notice: Some(done_notice),
        } = dup_done
        else {
            return Err(TestCaseError::fail(
                "completed duplicate must emit DuplicateCompleted notice",
            ));
        };
        prop_assert_eq!(cached_outcome, outcome);
        prop_assert_eq!(done_notice.kind, NoticeKind::DuplicateCompleted { outcome });
        prop_assert_eq!(verify_notice(&query, &done_notice), Ok(()));

        // Rollback switch suppresses duplicate notices while still deduplicating.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let silent_dup = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(
            silent_dup,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn notice_recipients_and_verification_shape_errors(
        origin_seed in any::<[u8; 32]>(),
        reporter_seed in any::<[u8; 32]>(),
        sender_key in any::<[u8; 32]>(),
        nonce_a in any::<OriginNonce>(),
        nonce_b in any::<OriginNonce>(),
        observed_at in any::<u64>(),
    ) {
        prop_assume!(nonce_a != nonce_b);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let reporter_key = SigningKey::from_bytes(&reporter_seed);

        let binding = QueryBinding {
            query_digest: [1u8; 32],
            scope: b"world".to_vec(),
            issued_at: 10,
            expires_at: 1_000,
            initial_max_hops: 2,
        };
        let query_a = OriginQuery::sign(&origin_key, nonce_a, binding.clone());
        let query_b = OriginQuery::sign(&origin_key, nonce_b, binding);

        let mut loop_without_evidence = Notice {
            request_id: query_a.request_id,
            origin: query_a.origin,
            reporter: reporter_key.verifying_key().to_bytes(),
            sender: Some(sender_key),
            kind: NoticeKind::Loop,
            observed_at,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        loop_without_evidence.sign(&reporter_key);

        if sender_key == query_a.origin {
            prop_assert_eq!(loop_without_evidence.recipients(), vec![query_a.origin]);
        } else {
            prop_assert_eq!(
                loop_without_evidence.recipients(),
                vec![query_a.origin, sender_key]
            );
        }

        // Loop notice with empty evidence fails with EvidenceShape.
        prop_assert_eq!(
            verify_notice(&query_a, &loop_without_evidence),
            Err(NoticeError::EvidenceShape)
        );
        // Notice checked against a different query fails with WrongRequest.
        prop_assert_eq!(
            verify_notice(&query_b, &loop_without_evidence),
            Err(NoticeError::WrongRequest)
        );
    }
}
