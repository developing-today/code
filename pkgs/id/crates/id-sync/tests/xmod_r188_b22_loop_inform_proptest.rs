//! Property-based tests for `id_sync::federation::slices::b22_loop_inform` (Refs #10230, #9110).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_binding(query_digest: [u8; 32], now: u64, max_hops: u32) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope: b"scope-default".to_vec(),
        issued_at: now.saturating_sub(10),
        expires_at: now.saturating_add(600),
        initial_max_hops: max_hops,
    }
}

proptest! {
    #[test]
    fn direct_arrival_runs_once_then_emits_verifiable_duplicate_notices_and_respects_rollback(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome_id in any::<[u8; 32]>(),
        now in 100u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let query = OriginQuery::sign(&origin_key, nonce, make_binding(query_digest, now, 4));
        let mut informer = LoopInformer::new(peer_key, 16, 60);

        prop_assert!(informer.inform_duplicates());

        // First direct arrival runs.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in flight emits a verifiable DuplicateInFlight notice.
        let dup_in_flight = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!dup_in_flight.should_run());
        prop_assert_eq!(dup_in_flight.as_str(), "duplicate");
        match dup_in_flight {
            Arrival::Duplicate { completed, notice: Some(n) } => {
                prop_assert_eq!(completed, None);
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(!n.kind.is_loop());
                prop_assert_eq!(n.recipients(), vec![query.origin]);
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => return Err(TestCaseError::fail(format!("expected Duplicate with notice, got {other:?}"))),
        }

        // Complete the request, then a repeat reports DuplicateCompleted with cached outcome.
        prop_assert_eq!(informer.complete(&query, outcome_id), Ok(()));
        let dup_done = informer.arrive(&query, &[], true, now + 2);
        match dup_done {
            Arrival::Duplicate { completed, notice: Some(n) } => {
                prop_assert_eq!(completed, Some(outcome_id));
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome: outcome_id });
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => return Err(TestCaseError::fail(format!("expected DuplicateCompleted, got {other:?}"))),
        }

        // Rollback switch suppresses duplicate notices while keeping dedup active.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let silent_dup = informer.arrive(&query, &[], true, now + 3);
        prop_assert_eq!(
            silent_dup,
            Arrival::Duplicate {
                completed: Some(outcome_id),
                notice: None,
            }
        );
    }

    #[test]
    fn loop_arrival_emits_verifiable_loop_notice_with_chain_evidence(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 100u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let mut peer_b_seed = peer_a_seed;
        peer_b_seed[0] ^= 0xff;
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);

        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();
        let query = OriginQuery::sign(&origin_key, nonce, make_binding(query_digest, now, 4));
        let exp = query.binding.expires_at;

        // Grant chain: peer_a -> peer_b -> peer_a (loop back to peer_a).
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, exp);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_id, exp);
        let grants = vec![g1, g2];

        let mut informer_a = LoopInformer::new(peer_a_key, 16, 60);
        // Even with duplicate notices turned off, loops are still reported.
        informer_a.set_inform_duplicates(false);

        let arrival = informer_a.arrive(&query, &grants, false, now);
        prop_assert_eq!(arrival.as_str(), "loop");
        prop_assert!(!arrival.should_run());
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(&notice.evidence, &grants);
                prop_assert_eq!(notice.sender, Some(peer_b_id));
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

                let recipients = notice.recipients();
                prop_assert_eq!(recipients[0], query.origin);
                if peer_b_id != query.origin {
                    prop_assert_eq!(recipients.len(), 2);
                    prop_assert_eq!(recipients[1], peer_b_id);
                } else {
                    prop_assert_eq!(recipients.len(), 1);
                }

                // Tampering with signature must fail BadSignature.
                let mut bad_sig = notice.clone();
                bad_sig.signature[0] ^= 0xff;
                prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

                // Clearing evidence and re-signing with wrong shape must fail EvidenceShape.
                let mut empty_ev = notice;
                empty_ev.evidence.clear();
                let re_sign_key = SigningKey::from_bytes(&peer_a_seed);
                empty_ev.sign(&re_sign_key);
                prop_assert_eq!(verify_notice(&query, &empty_ev), Err(NoticeError::EvidenceShape));
            }
            other => return Err(TestCaseError::fail(format!("expected Loop, got {other:?}"))),
        }
    }

    #[test]
    fn unaddressed_and_self_grant_arrivals_are_refused_without_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 100u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let mut peer_b_seed = peer_a_seed;
        peer_b_seed[0] ^= 0x55;
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);

        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();
        let query = OriginQuery::sign(&origin_key, nonce, make_binding(query_digest, now, 4));
        let exp = query.binding.expires_at;

        let mut informer_a = LoopInformer::new(SigningKey::from_bytes(&peer_a_seed), 16, 60);

        // Direct arrival not addressed to peer_a is refused without notice.
        let unaddressed = informer_a.arrive(&query, &[], false, now);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        // Grant addressed to peer_b arriving at peer_a is refused as NotAddressed.
        let grant_to_b = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, exp);
        let wrong_holder = informer_a.arrive(&query, &[grant_to_b], true, now);
        prop_assert_eq!(&wrong_holder, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(wrong_holder.notice().is_none());

        // Self-grant (peer_a granting peer_a) is refused as SelfGrant.
        let self_grant = RelayGrant::issue(&peer_a_key, &query, None, peer_a_id, exp);
        let refused_self = informer_a.arrive(&query, &[self_grant], true, now);
        prop_assert_eq!(&refused_self, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(refused_self.notice().is_none());
    }

    #[test]
    fn replay_with_same_nonce_and_different_binding_is_refused(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        now in 100u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut digest_b = digest_a;
        digest_b[0] ^= 0xff;

        let q1 = OriginQuery::sign(&origin_key, nonce, make_binding(digest_a, now, 3));
        let q2 = OriginQuery::sign(&origin_key, nonce, make_binding(digest_b, now, 3));
        let mut informer = LoopInformer::new(peer_key, 16, 60);

        prop_assert_eq!(informer.arrive(&q1, &[], true, now), Arrival::Run);
        let replay = informer.arrive(&q2, &[], true, now + 1);
        prop_assert_eq!(&replay, &Arrival::Refused(Refusal::Replay));
        prop_assert!(replay.notice().is_none());
    }
}
