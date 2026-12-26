//! Property-based tests for `id_sync::federation::slices::b22_loop_inform` (Refs #10230).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn signing_key(seed_byte: u8, salt: u8) -> SigningKey {
    let mut seed = [0u8; 32];
    seed[0] = seed_byte;
    seed[1] = salt;
    seed[31] = seed_byte ^ salt ^ 0x55;
    SigningKey::from_bytes(&seed)
}

fn make_query(origin: &SigningKey, nonce_byte: u8, issued_at: u64, expires_at: u64) -> OriginQuery {
    OriginQuery::sign(
        origin,
        [nonce_byte; 32],
        QueryBinding {
            query_digest: [0x33; 32],
            scope: b"scope-loop".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 5,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn duplicate_in_flight_completed_and_rollback_switch_invariants(
        base_seed in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..10_000,
        ttl in 10u64..5_000,
        outcome_byte in any::<u8>(),
    ) {
        let origin_key = signing_key(base_seed, 1);
        let local_key = signing_key(base_seed, 2);
        let relay_key = signing_key(base_seed, 3);
        let expires_at = issued_at.saturating_add(ttl);
        let query = make_query(&origin_key, nonce_byte, issued_at, expires_at);

        let mut informer = LoopInformer::new(local_key, 8, 60);
        let local_pk = informer.peer();
        prop_assert!(informer.inform_duplicates());

        // Direct arrival not addressed to this peer is refused.
        prop_assert_eq!(
            informer.arrive(&query, &[], false, issued_at),
            Arrival::Refused(Refusal::NotAddressed)
        );
        prop_assert!(!Refusal::NotAddressed.as_str().is_empty());

        // First valid direct arrival runs.
        let first = informer.arrive(&query, &[], true, issued_at);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in-flight emits signed DuplicateInFlight notice.
        let grant_to_local = RelayGrant::issue(&relay_key, &query, None, local_pk, expires_at);
        let dup_if = informer.arrive(&query, std::slice::from_ref(&grant_to_local), false, issued_at);
        prop_assert!(!dup_if.should_run());
        prop_assert_eq!(dup_if.as_str(), "duplicate");
        let notice_if = dup_if.notice().unwrap().clone();
        prop_assert_eq!(notice_if.kind, NoticeKind::DuplicateInFlight);
        prop_assert!(!notice_if.kind.is_loop());
        prop_assert_eq!(verify_notice(&query, &notice_if), Ok(()));
        prop_assert_eq!(
            notice_if.recipients(),
            vec![query.origin, relay_key.verifying_key().to_bytes()]
        );

        // Complete the request; subsequent duplicate reports DuplicateCompleted with cached outcome.
        let outcome = [outcome_byte; 32];
        informer.complete(&query, outcome).unwrap();
        let dup_done = informer.arrive(&query, std::slice::from_ref(&grant_to_local), false, issued_at);
        if let Arrival::Duplicate { completed, notice } = dup_done {
            prop_assert_eq!(completed, Some(outcome));
            let n = notice.unwrap();
            prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
            prop_assert_eq!(verify_notice(&query, &n), Ok(()));
        } else {
            prop_assert!(false, "expected Arrival::Duplicate");
        }

        // Rollback switch suppresses duplicate notices while keeping short-circuit.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let dup_quiet = informer.arrive(&query, &[grant_to_local], false, issued_at);
        prop_assert_eq!(
            dup_quiet,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn signed_loop_detection_verifies_and_rejects_tampered_evidence(
        base_seed in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..10_000,
        ttl in 10u64..5_000,
    ) {
        let origin_key = signing_key(base_seed, 11);
        let peer_a = signing_key(base_seed, 12);
        let peer_b = signing_key(base_seed, 13);
        let expires_at = issued_at.saturating_add(ttl);
        let query = make_query(&origin_key, nonce_byte, issued_at, expires_at);

        let a_pk = peer_a.verifying_key().to_bytes();
        let b_pk = peer_b.verifying_key().to_bytes();

        // Chain A -> B -> A forms a provable loop back to A.
        let g1 = RelayGrant::issue(&peer_a, &query, None, b_pk, expires_at);
        let g2 = RelayGrant::issue(&peer_b, &query, Some(&g1), a_pk, expires_at);

        let mut informer_a = LoopInformer::new(peer_a.clone(), 8, 60);
        let arrival = informer_a.arrive(&query, &[g1.clone(), g2], false, issued_at);
        prop_assert_eq!(arrival.as_str(), "loop");
        prop_assert!(!arrival.should_run());

        let notice = arrival.notice().unwrap().clone();
        prop_assert_eq!(notice.kind, NoticeKind::Loop);
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Tampering with notice signature fails BadSignature.
        let mut bad_sig = notice.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Stripping evidence from a Loop notice fails EvidenceShape.
        let mut no_ev = notice;
        no_ev.evidence.clear();
        no_ev.sign(&peer_a);
        prop_assert_eq!(verify_notice(&query, &no_ev), Err(NoticeError::EvidenceShape));

        // Direct self-grant (A -> A) is refused as SelfGrant, not Loop.
        let self_grant = RelayGrant::issue(&peer_a, &query, None, a_pk, expires_at);
        prop_assert_eq!(
            informer_a.arrive(&query, &[self_grant], false, issued_at),
            Arrival::Refused(Refusal::SelfGrant)
        );
    }
}
