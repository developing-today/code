//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`
//! (Run 172 audit, Refs #10230).
//!
//! Covers direct and relayed arrivals, in-flight and completed duplicate
//! notices, the `set_inform_duplicates` rollback switch, signed loop evidence
//! verification and tamper rejection, refusal silence (`NotAddressed`,
//! `SelfGrant`, `LedgerFull`, expired chain), and `Notice::preimage` stability.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_query(origin_seed: u8, nonce_byte: u8, issued_at: u64, ttl: u64) -> OriginQuery {
    let origin_key = signing_key(origin_seed);
    let binding = QueryBinding {
        query_digest: [nonce_byte.wrapping_add(1); 32],
        scope: b"scope:test".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: 4,
    };
    OriginQuery::sign(&origin_key, [nonce_byte; 32], binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_direct_arrival_run_then_in_flight_and_completed_duplicate_notices(
        nonce_byte in any::<u8>(),
        outcome_byte in any::<u8>(),
        issued_at in 1_000u64..100_000u64,
        offset in 0u64..50u64,
    ) {
        let query = make_query(1, nonce_byte, issued_at, 600);
        let now = issued_at + offset;
        let mut informer = LoopInformer::new(signing_key(2), 16, 30);

        // First valid direct arrival runs locally.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in-flight emits a verifiable DuplicateInFlight notice.
        let second = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!second.should_run());
        let Arrival::Duplicate {
            completed: None,
            notice: Some(in_flight_notice),
        } = second
        else {
            return Err(TestCaseError::fail("expected DuplicateInFlight with notice"));
        };
        prop_assert_eq!(in_flight_notice.kind, NoticeKind::DuplicateInFlight);
        prop_assert_eq!(in_flight_notice.sender, None);
        prop_assert_eq!(in_flight_notice.recipients(), vec![query.origin]);
        prop_assert!(in_flight_notice.evidence.is_empty());
        prop_assert_eq!(verify_notice(&query, &in_flight_notice), Ok(()));

        // After completion, third arrival emits DuplicateCompleted carrying cached outcome.
        let outcome = [outcome_byte; 32];
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let third = informer.arrive(&query, &[], true, now + 2);
        let Arrival::Duplicate {
            completed: Some(cached),
            notice: Some(completed_notice),
        } = third
        else {
            return Err(TestCaseError::fail("expected DuplicateCompleted with notice"));
        };
        prop_assert_eq!(cached, outcome);
        prop_assert_eq!(
            completed_notice.kind,
            NoticeKind::DuplicateCompleted { outcome }
        );
        prop_assert_eq!(verify_notice(&query, &completed_notice), Ok(()));
    }

    #[test]
    fn prop_rollback_switch_suppresses_duplicate_notices_but_never_reruns_or_hides_loops(
        nonce_byte in any::<u8>(),
        issued_at in 1_000u64..100_000u64,
    ) {
        let query = make_query(1, nonce_byte, issued_at, 600);
        let peer_a_key = signing_key(2);
        let peer_b_key = signing_key(3);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 30);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        // First arrival runs; second is recognized as duplicate with notice = None.
        prop_assert_eq!(informer.arrive(&query, &[], true, issued_at + 1), Arrival::Run);
        let dup = informer.arrive(&query, &[], true, issued_at + 2);
        prop_assert_eq!(
            dup,
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );

        // A signed loop chain (A -> B -> A) is STILL detected and reported with full evidence.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b, query.binding.expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a, query.binding.expires_at);
        let loop_arrival = informer.arrive(&query, &[g1, g2], false, issued_at + 3);
        let Arrival::Loop { notice } = loop_arrival else {
            return Err(TestCaseError::fail("expected Loop arrival despite rollback switch"));
        };
        prop_assert_eq!(notice.kind, NoticeKind::Loop);
        prop_assert_eq!(notice.sender, Some(peer_b));
        prop_assert_eq!(notice.recipients(), vec![query.origin, peer_b]);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
    }

    #[test]
    fn prop_loop_detection_verifies_evidence_and_rejects_tampering(
        nonce_byte in any::<u8>(),
        flip_idx in 0usize..64usize,
        issued_at in 1_000u64..100_000u64,
    ) {
        let query = make_query(1, nonce_byte, issued_at, 600);
        let peer_a_key = signing_key(4);
        let peer_b_key = signing_key(5);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();

        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b, query.binding.expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a, query.binding.expires_at);

        let mut informer = LoopInformer::new(peer_a_key, 16, 30);
        let arrival = informer.arrive(&query, &[g1, g2], false, issued_at + 5);
        let Arrival::Loop { notice } = arrival else {
            return Err(TestCaseError::fail("expected Loop arrival"));
        };
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Flipping any signature byte fails with BadSignature.
        let mut bad_sig = notice.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Stripping evidence from a re-signed Loop notice fails with EvidenceShape.
        let mut empty_ev = notice;
        empty_ev.evidence.clear();
        empty_ev.sign(&signing_key(4));
        prop_assert_eq!(
            verify_notice(&query, &empty_ev),
            Err(NoticeError::EvidenceShape)
        );
    }

    #[test]
    fn prop_refusals_emit_no_notice_for_not_addressed_self_grant_expired_and_full_ledger(
        nonce_byte in any::<u8>(),
        issued_at in 1_000u64..100_000u64,
    ) {
        let query = make_query(1, nonce_byte, issued_at, 300);
        let peer_a_key = signing_key(6);
        let peer_b_key = signing_key(7);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 30);

        // Unaddressed direct arrival -> Refused(NotAddressed), no notice.
        let unaddressed = informer.arrive(&query, &[], false, issued_at + 1);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        // Grant addressed to peer_b arriving at peer_a -> Refused(NotAddressed).
        let wrong_holder = RelayGrant::issue(&peer_a_key, &query, None, peer_b, query.binding.expires_at);
        let bad_holder = informer.arrive(&query, &[wrong_holder], false, issued_at + 1);
        prop_assert_eq!(&bad_holder, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(bad_holder.notice().is_none());

        // Self-grant (peer_a granting peer_a) -> Refused(SelfGrant).
        let self_grant = RelayGrant::issue(&peer_a_key, &query, None, peer_a, query.binding.expires_at);
        let self_refused = informer.arrive(&query, &[self_grant], false, issued_at + 1);
        prop_assert_eq!(&self_refused, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(self_refused.notice().is_none());

        // Expired arrival -> Refused(Chain(_)), no notice.
        let expired = informer.arrive(&query, &[], true, query.binding.expires_at);
        prop_assert!(matches!(expired, Arrival::Refused(Refusal::Chain(_))));
        prop_assert!(expired.notice().is_none());

        // Zero-capacity ledger -> Refused(LedgerFull), no notice.
        let mut full_informer = LoopInformer::new(peer_a_key, 0, 30);
        let full = full_informer.arrive(&query, &[], true, issued_at + 1);
        prop_assert_eq!(&full, &Arrival::Refused(Refusal::LedgerFull));
        prop_assert!(full.notice().is_none());
    }

    #[test]
    fn prop_verify_notice_rejects_wrong_request_and_duplicate_with_evidence(
        nonce_a in 0u8..120u8,
        nonce_delta in 1u8..120u8,
        issued_at in 1_000u64..100_000u64,
    ) {
        let query_a = make_query(1, nonce_a, issued_at, 600);
        let query_b = make_query(1, nonce_a.wrapping_add(nonce_delta), issued_at, 600);
        let peer_a_key = signing_key(8);
        let peer_b_key = signing_key(9);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 30);
        prop_assert_eq!(informer.arrive(&query_a, &[], true, issued_at + 1), Arrival::Run);
        let Arrival::Duplicate {
            notice: Some(mut dup_notice),
            ..
        } = informer.arrive(&query_a, &[], true, issued_at + 2)
        else {
            return Err(TestCaseError::fail("expected Duplicate notice"));
        };

        // Verifying against a different query fails with WrongRequest.
        prop_assert_eq!(
            verify_notice(&query_b, &dup_notice),
            Err(NoticeError::WrongRequest)
        );

        // Attaching evidence to a duplicate notice and re-signing fails with EvidenceShape.
        let grant = RelayGrant::issue(&peer_b_key, &query_a, None, peer_a, query_a.binding.expires_at);
        dup_notice.evidence.push(grant);
        dup_notice.sign(&peer_a_key);
        prop_assert_eq!(
            verify_notice(&query_a, &dup_notice),
            Err(NoticeError::EvidenceShape)
        );
    }

    #[test]
    fn prop_notice_preimage_deterministic_and_sensitive_to_fields(
        obs_a in 0u64..10_000u64,
        obs_delta in 1u64..10_000u64,
        sender_byte in any::<u8>(),
    ) {
        let base = Notice {
            request_id: RequestId([1u8; 32]),
            origin: [2u8; 32],
            reporter: [3u8; 32],
            sender: None,
            kind: NoticeKind::DuplicateInFlight,
            observed_at: obs_a,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        let p1 = base.preimage();
        prop_assert!(p1.starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(&p1, &base.preimage());

        let mut diff_time = base.clone();
        diff_time.observed_at = obs_a.saturating_add(obs_delta);
        prop_assert_ne!(&p1, &diff_time.preimage());

        let mut diff_sender = base.clone();
        diff_sender.sender = Some([sender_byte; 32]);
        prop_assert_ne!(&p1, &diff_sender.preimage());

        let mut diff_kind = base;
        diff_kind.kind = NoticeKind::Loop;
        prop_assert_ne!(&p1, &diff_kind.preimage());
    }
}

#[test]
fn notice_kind_refusal_and_arrival_stable_labels() {
    assert_eq!(
        NoticeKind::DuplicateInFlight.as_str(),
        "duplicate_in_flight"
    );
    assert!(!NoticeKind::DuplicateInFlight.is_loop());
    assert_eq!(
        NoticeKind::DuplicateCompleted { outcome: [1u8; 32] }.as_str(),
        "duplicate_completed"
    );
    assert!(!NoticeKind::DuplicateCompleted { outcome: [1u8; 32] }.is_loop());
    assert_eq!(NoticeKind::Loop.as_str(), "loop");
    assert!(NoticeKind::Loop.is_loop());

    assert_eq!(Refusal::NotAddressed.as_str(), "not_addressed");
    assert_eq!(Refusal::SelfGrant.as_str(), "self_grant");
    assert_eq!(Refusal::Replay.as_str(), "replay");
    assert_eq!(Refusal::BindingConflict.as_str(), "binding_conflict");
    assert_eq!(Refusal::Expired.as_str(), "expired");
    assert_eq!(Refusal::LedgerFull.as_str(), "ledger_full");

    assert_eq!(Arrival::Run.as_str(), "run");
    assert!(Arrival::Run.should_run());
    assert_eq!(Arrival::Refused(Refusal::Replay).as_str(), "refused");
    assert!(!Arrival::Refused(Refusal::Replay).should_run());
}
