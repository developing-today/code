//! Property-based and boundary tests for `federation::slices::b22_loop_inform`.
//!
//! Verifies first-arrival execution, in-flight and completed duplicate notices
//! and rollback switch (`set_inform_duplicates`), signed loop detection with
//! verifiable evidence chains, refusal paths without notices, and `verify_notice`
//! tampering checks.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_sk: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope: b"sync:query".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(500),
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_sk, nonce, binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn direct_arrival_runs_once_and_duplicates_emit_verified_notices(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in 100u64..50_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let query = make_query(&origin_sk, nonce, query_digest, now, 3);
        let mut informer = LoopInformer::new(peer_sk, 8, 60);

        prop_assert!(informer.inform_duplicates());

        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        let dup_in_flight = informer.arrive(&query, &[], true, now);
        prop_assert!(!dup_in_flight.should_run());
        if let Arrival::Duplicate { completed, notice: Some(n) } = dup_in_flight {
            prop_assert_eq!(completed, None);
            prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
            prop_assert!(!n.kind.is_loop());
            prop_assert_eq!(n.recipients(), vec![query.origin]);
            prop_assert_eq!(verify_notice(&query, &n), Ok(()));
        } else {
            prop_assert!(false);
        }

        prop_assert!(informer.complete(&query, outcome).is_ok());

        let dup_done = informer.arrive(&query, &[], true, now);
        if let Arrival::Duplicate { completed, notice: Some(n) } = dup_done {
            prop_assert_eq!(completed, Some(outcome));
            prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
            prop_assert_eq!(verify_notice(&query, &n), Ok(()));
        } else {
            prop_assert!(false);
        }

        // Rollback switch disables duplicate notices without re-running work.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let dup_silent = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(
            dup_silent,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn relayed_loop_emits_verified_evidence_notice_even_with_duplicate_notices_off(
        origin_seed in any::<[u8; 32]>(),
        a_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 100u64..50_000u64,
    ) {
        prop_assume!(a_seed != b_seed && origin_seed != b_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let a_sk = SigningKey::from_bytes(&a_seed);
        let b_sk = SigningKey::from_bytes(&b_seed);
        let a_pk = a_sk.verifying_key().to_bytes();
        let b_pk = b_sk.verifying_key().to_bytes();

        let query = make_query(&origin_sk, nonce, query_digest, now, 4);
        let g1 = RelayGrant::issue(&a_sk, &query, None, b_pk, query.binding.expires_at);
        let g2 = RelayGrant::issue(&b_sk, &query, Some(&g1), a_pk, query.binding.expires_at);

        let mut informer_a = LoopInformer::new(a_sk, 8, 60);
        informer_a.set_inform_duplicates(false);

        let arrival = informer_a.arrive(&query, &[g1, g2], false, now);
        prop_assert!(!arrival.should_run());
        if let Arrival::Loop { notice } = arrival {
            prop_assert!(notice.kind.is_loop());
            prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            prop_assert_eq!(notice.recipients(), vec![query.origin, b_pk]);

            let mut bad_sig = notice.clone();
            bad_sig.signature[0] ^= 0xFF;
            prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

            let mut empty_ev = notice;
            empty_ev.evidence.clear();
            empty_ev.sign(&SigningKey::from_bytes(&a_seed));
            prop_assert_eq!(verify_notice(&query, &empty_ev), Err(NoticeError::EvidenceShape));
        } else {
            prop_assert!(false);
        }
    }

    #[test]
    fn refusal_paths_emit_no_notice(
        origin_seed in any::<[u8; 32]>(),
        a_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 100u64..50_000u64,
    ) {
        prop_assume!(a_seed != b_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let a_sk = SigningKey::from_bytes(&a_seed);
        let b_sk = SigningKey::from_bytes(&b_seed);
        let a_pk = a_sk.verifying_key().to_bytes();
        let b_pk = b_sk.verifying_key().to_bytes();

        let query = make_query(&origin_sk, nonce, query_digest, now, 3);
        let mut informer_a = LoopInformer::new(a_sk, 4, 60);

        let unaddressed = informer_a.arrive(&query, &[], false, now);
        prop_assert_eq!(unaddressed.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        let g_to_b = RelayGrant::issue(&SigningKey::from_bytes(&a_seed), &query, None, b_pk, query.binding.expires_at);
        prop_assert_eq!(
            informer_a.arrive(&query, &[g_to_b], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        );

        let g_self = RelayGrant::issue(&SigningKey::from_bytes(&a_seed), &query, None, a_pk, query.binding.expires_at);
        prop_assert_eq!(
            informer_a.arrive(&query, &[g_self], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        );

        let _ = b_sk;
    }
}

#[test]
fn arrival_refusal_and_notice_kind_labels_are_non_empty() {
    for kind in [
        NoticeKind::DuplicateInFlight,
        NoticeKind::DuplicateCompleted { outcome: [1u8; 32] },
        NoticeKind::Loop,
    ] {
        assert!(!kind.as_str().is_empty());
    }
    for refusal in [
        Refusal::NotAddressed,
        Refusal::SelfGrant,
        Refusal::Replay,
        Refusal::BindingConflict,
        Refusal::Expired,
        Refusal::LedgerFull,
    ] {
        assert!(!refusal.as_str().is_empty());
    }
    assert_eq!(Arrival::Run.as_str(), "run");
    assert_eq!(Arrival::Refused(Refusal::Replay).as_str(), "refused");
}
