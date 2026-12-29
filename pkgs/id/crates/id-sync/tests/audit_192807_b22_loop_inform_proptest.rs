//! Property-based tests for `id_sync::federation::slices::b22_loop_inform` (Run 159 audit).
//!
//! Covers first-arrival execution, duplicate in-flight and completed notices,
//! `set_inform_duplicates` rollback switch behavior, signed loop detection and
//! `verify_notice` tamper rejection, and unaddressed / self-grant refusals.
//! Refs #10230.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

const ISSUED_AT: u64 = 1_000;
const EXPIRES_AT: u64 = 2_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    scope: Vec<u8>,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope,
        issued_at: ISSUED_AT,
        expires_at: EXPIRES_AT,
        initial_max_hops: 4,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #[test]
    fn first_arrival_runs_and_duplicates_emit_verifiable_notices(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in ISSUED_AT..EXPIRES_AT,
    ) {
        let origin_key = key(1);
        let peer_key = key(2);
        let query = make_query(&origin_key, nonce, query_digest, b"scope-a".to_vec());
        let mut informer = LoopInformer::new(peer_key, 16, 60);

        // First direct addressed arrival runs locally.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert_eq!(first.as_str(), "run");
        prop_assert!(first.notice().is_none());

        // Second arrival while in flight emits DuplicateInFlight notice.
        let dup_in_flight = informer.arrive(&query, &[], true, now);
        prop_assert!(!dup_in_flight.should_run());
        prop_assert_eq!(dup_in_flight.as_str(), "duplicate");
        let Arrival::Duplicate {
            completed: None,
            notice: Some(notice1),
        } = dup_in_flight
        else {
            prop_assert!(false, "expected Duplicate in-flight with notice");
            unreachable!();
        };
        prop_assert_eq!(notice1.kind, NoticeKind::DuplicateInFlight);
        prop_assert_eq!(notice1.kind.as_str(), "duplicate_in_flight");
        prop_assert!(!notice1.kind.is_loop());
        prop_assert_eq!(notice1.recipients(), vec![query.origin]);
        prop_assert!(notice1.preimage().starts_with(NOTICE_DOMAIN));
        prop_assert!(verify_notice(&query, &notice1).is_ok());

        // After completion, repeat arrival emits DuplicateCompleted carrying the outcome.
        informer.complete(&query, outcome).unwrap();
        let dup_done = informer.arrive(&query, &[], true, now);
        let Arrival::Duplicate {
            completed: Some(got_outcome),
            notice: Some(notice2),
        } = dup_done
        else {
            prop_assert!(false, "expected Duplicate completed with notice");
            unreachable!();
        };
        prop_assert_eq!(got_outcome, outcome);
        prop_assert_eq!(notice2.kind, NoticeKind::DuplicateCompleted { outcome });
        prop_assert_eq!(notice2.kind.as_str(), "duplicate_completed");
        prop_assert!(verify_notice(&query, &notice2).is_ok());
    }

    #[test]
    fn rollback_switch_suppresses_duplicate_notices_but_preserves_loop_reports(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in ISSUED_AT..EXPIRES_AT,
    ) {
        let origin_key = key(10);
        let key_a = key(11);
        let key_b = key(12);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, query_digest, b"scope-b".to_vec());
        let mut informer = LoopInformer::new(key(11), 16, 60);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        let dup = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(
            dup,
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );

        // Loop still produces a signed notice even with inform_duplicates = false.
        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, EXPIRES_AT);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, EXPIRES_AT);
        let looped = informer.arrive(&query, &[g1, g2], true, now);
        let Arrival::Loop { notice } = looped else {
            prop_assert!(false, "expected Loop");
            unreachable!();
        };
        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.recipients(), vec![query.origin, peer_b]);
        prop_assert!(verify_notice(&query, &notice).is_ok());
    }

    #[test]
    fn loop_notice_verification_rejects_tampering(
        nonce in any::<[u8; 32]>(),
        other_nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
        now in ISSUED_AT..EXPIRES_AT,
    ) {
        prop_assume!(nonce != other_nonce);
        let origin_key = key(20);
        let key_a = key(21);
        let key_b = key(22);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, query_digest, b"scope-c".to_vec());
        let other_query = make_query(&origin_key, other_nonce, query_digest, b"scope-c".to_vec());
        let mut informer = LoopInformer::new(key(21), 16, 60);

        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, EXPIRES_AT);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, EXPIRES_AT);
        let Arrival::Loop { notice } = informer.arrive(&query, &[g1, g2], true, now) else {
            prop_assert!(false, "expected Loop");
            unreachable!();
        };
        prop_assert!(verify_notice(&query, &notice).is_ok());

        // Wrong request rejected.
        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        // Tampered signature rejected.
        let mut bad_sig = notice.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Loop notice stripped of evidence and re-signed fails EvidenceShape.
        let mut no_ev = notice;
        no_ev.evidence.clear();
        no_ev.sign(&key_a);
        prop_assert_eq!(verify_notice(&query, &no_ev), Err(NoticeError::EvidenceShape));
    }

    #[test]
    fn unaddressed_and_self_grant_refused_without_notice(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in ISSUED_AT..EXPIRES_AT,
    ) {
        let origin_key = key(30);
        let key_a = key(31);
        let peer_a = key_a.verifying_key().to_bytes();
        let query = make_query(&origin_key, nonce, query_digest, b"scope-d".to_vec());
        let mut informer = LoopInformer::new(key(31), 16, 60);

        let unaddressed = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        let self_grant = RelayGrant::issue(&key_a, &query, None, peer_a, EXPIRES_AT);
        let refused = informer.arrive(&query, &[self_grant], true, now);
        prop_assert_eq!(&refused, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(refused.notice().is_none());
    }
}
