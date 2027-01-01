//! Property-based tests for `b22_loop_inform` arrival classification,
//! signed duplicate/loop notice verification, rollback switch behavior,
//! refusal paths, and recipient deduplication.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, OriginQuery, QueryError, RelayGrant,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope: b"fleet-1".to_vec(),
        issued_at,
        expires_at,
        initial_max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Direct arrivals transition cleanly from `Run` -> `DuplicateInFlight` ->
    /// `complete` -> `DuplicateCompleted { outcome }`, and every emitted notice
    /// passes `verify_notice`.
    #[test]
    fn loop_informer_run_duplicate_in_flight_and_completed_verified_notices(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in 100u64..10_000,
        ttl in 20u64..1_000,
        max_hops in 1u32..=8,
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let query = make_query(&origin_key, nonce, query_digest, now, now + ttl, max_hops);
        let mut informer = LoopInformer::new(peer_key, 16, 30);

        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        let second = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!second.should_run());
        match &second {
            Arrival::Duplicate { completed, notice: Some(n) } => {
                prop_assert_eq!(*completed, None);
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate with notice, got {other:?}"),
        }

        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));

        let third = informer.arrive(&query, &[], true, now + 2);
        match &third {
            Arrival::Duplicate { completed, notice: Some(n) } => {
                prop_assert_eq!(*completed, Some(outcome));
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, n), Ok(()));
            }
            other => prop_assert!(false, "expected DuplicateCompleted with notice, got {other:?}"),
        }
    }

    /// Disabling duplicate notices (`set_inform_duplicates(false)`) suppresses
    /// duplicate notice emission while keeping deduplication and loop notices active.
    #[test]
    fn loop_informer_rollback_switch_suppresses_duplicate_notices_only(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let expires_at = now + 200;
        let query = make_query(&origin_key, nonce, [3u8; 32], now, expires_at, 4);
        let mut informer = LoopInformer::new(key_a.clone(), 16, 30);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&query, &[], true, now + 1),
            Arrival::Duplicate { completed: None, notice: None }
        );
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        prop_assert_eq!(
            informer.arrive(&query, &[], true, now + 2),
            Arrival::Duplicate { completed: Some(outcome), notice: None }
        );

        // Loop notices remain active even with duplicate notices suppressed.
        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, expires_at);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, expires_at);
        let loop_arrival = informer.arrive(&query, &[g1, g2], false, now + 3);
        match loop_arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => prop_assert!(false, "expected Loop even when inform_duplicates=false, got {other:?}"),
        }
    }

    /// A signed relay-grant cycle (`A -> B -> A`) produces a verifiable `Loop`
    /// notice, and `verify_notice` rejects signature tampering, missing evidence,
    /// and mismatched queries.
    #[test]
    fn loop_informer_detects_signed_grant_cycle_and_verify_notice_rejects_tampering(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);
        prop_assume!(nonce_a != nonce_b);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let expires_at = now + 200;
        let query = make_query(&origin_key, nonce_a, [5u8; 32], now, expires_at, 4);
        let other_query = make_query(&origin_key, nonce_b, [5u8; 32], now, expires_at, 4);
        let mut informer_a = LoopInformer::new(key_a.clone(), 16, 30);

        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, expires_at);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, expires_at);
        let arrival = informer_a.arrive(&query, &[g1, g2], false, now);

        let notice = match arrival {
            Arrival::Loop { notice } => notice,
            other => {
                prop_assert!(false, "expected Arrival::Loop, got {other:?}");
                unreachable!()
            }
        };

        prop_assert_eq!(notice.kind, NoticeKind::Loop);
        prop_assert_eq!(notice.reporter, peer_a);
        prop_assert_eq!(notice.sender, Some(peer_b));
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Mismatched query is rejected.
        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        // Tampered signature is rejected.
        let mut bad_sig = notice.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Loop notice stripped of evidence (even when re-signed) fails EvidenceShape.
        let mut no_evidence = notice;
        no_evidence.evidence.clear();
        no_evidence.sign(&key_a);
        prop_assert_eq!(verify_notice(&query, &no_evidence), Err(NoticeError::EvidenceShape));
    }

    /// `LoopInformer::arrive` refuses unaddressed arrivals, self-grants, expired
    /// queries, and arrivals exceeding the finite ledger capacity.
    #[test]
    fn loop_informer_refusal_matrix_not_addressed_self_grant_expired_and_ledger_full(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        nonce_1 in any::<[u8; 32]>(),
        nonce_2 in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(origin_seed != peer_a_seed);
        prop_assume!(nonce_1 != nonce_2);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let peer_a = key_a.verifying_key().to_bytes();

        let expires_at = now + 100;
        let q1 = make_query(&origin_key, nonce_1, [7u8; 32], now, expires_at, 4);
        let q2 = make_query(&origin_key, nonce_2, [8u8; 32], now, expires_at, 4);
        let mut informer = LoopInformer::new(key_a.clone(), 1, 30);

        // 1. Direct arrival with addressed=false -> NotAddressed.
        prop_assert_eq!(
            informer.arrive(&q1, &[], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        );

        // 2. Self-grant -> SelfGrant.
        let self_grant = RelayGrant::issue(&key_a, &q1, None, peer_a, expires_at);
        prop_assert_eq!(
            informer.arrive(&q1, &[self_grant], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        );

        // 3. Expired query -> Chain(Query(Expired)).
        prop_assert_eq!(
            informer.arrive(&q1, &[], true, expires_at),
            Arrival::Refused(Refusal::Chain(ChainError::Query(QueryError::Expired)))
        );

        // 4. Capacity 1: first live query runs, second distinct live query hits LedgerFull.
        prop_assert_eq!(informer.arrive(&q1, &[], true, now), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&q2, &[], true, now + 1),
            Arrival::Refused(Refusal::LedgerFull)
        );
    }

    /// `Notice::recipients` always starts with `origin` and appends `sender`
    /// only when present and distinct from `origin`.
    #[test]
    fn notice_recipients_deduplicates_origin_and_sender(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let origin = origin_key.verifying_key().to_bytes();
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let expires_at = now + 200;
        let query = make_query(&origin_key, nonce, [9u8; 32], now, expires_at, 4);
        let mut informer = LoopInformer::new(key_a.clone(), 16, 30);

        // Direct duplicate: sender is None -> recipients == [origin].
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        if let Arrival::Duplicate { notice: Some(n), .. } = informer.arrive(&query, &[], true, now + 1) {
            prop_assert_eq!(n.recipients(), vec![origin]);
        } else {
            prop_assert!(false, "expected duplicate notice");
        }

        // Loop via peer_b: sender is Some(peer_b) != origin -> recipients == [origin, peer_b].
        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, expires_at);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, expires_at);
        if let Arrival::Loop { notice } = informer.arrive(&query, &[g1, g2], false, now + 2) {
            prop_assert_eq!(notice.recipients(), vec![origin, peer_b]);
        } else {
            prop_assert!(false, "expected loop notice");
        }
    }
}
