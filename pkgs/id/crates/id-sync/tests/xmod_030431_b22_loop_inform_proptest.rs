#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::federation::slices::b22_loop_inform`
//! (`LoopInformer`, `Notice`, and `verify_notice`, Refs #10230).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{OriginNonce, OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn key_from_tag(tag: u8, salt: u8) -> SigningKey {
    let mut bytes = [salt; 32];
    bytes[0] = tag;
    bytes[1] = tag.wrapping_add(salt);
    SigningKey::from_bytes(&bytes)
}

fn make_query(
    origin_key: &SigningKey,
    nonce_byte: u8,
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> OriginQuery {
    let nonce: OriginNonce = [nonce_byte; 32];
    let binding = QueryBinding {
        query_digest: [nonce_byte.wrapping_add(1); 32],
        scope: b"scope:test".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn direct_arrival_run_duplicate_in_flight_and_completed_verify_notice(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        outcome_byte in any::<u8>(),
        issued_at in 10u64..1000,
        ttl in 20u64..500,
        max_hops in 1u32..=8,
    ) {
        let origin_key = key_from_tag(1, salt);
        let peer_key = key_from_tag(2, salt);
        let query = make_query(&origin_key, nonce_byte, issued_at, ttl, max_hops);
        let now = issued_at + 1;

        let mut informer = LoopInformer::new(peer_key, 16, 60);

        // First direct arrival executes.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival while in-flight emits a verifiable DuplicateInFlight notice.
        let second = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!second.should_run());
        match second {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert_eq!(notice.sender, None);
                prop_assert!(notice.evidence.is_empty());
                prop_assert_eq!(notice.recipients(), vec![query.origin]);
                prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected in-flight duplicate with notice, got {:?}", other);
            }
        }

        // Complete the request and verify subsequent duplicate carries cached outcome.
        let outcome: OutcomeId = [outcome_byte; 32];
        prop_assert!(informer.complete(&query, outcome).is_ok());

        let third = informer.arrive(&query, &[], true, now + 2);
        match third {
            Arrival::Duplicate {
                completed: Some(got_outcome),
                notice: Some(notice),
            } => {
                prop_assert_eq!(got_outcome, outcome);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected completed duplicate with notice, got {:?}", other);
            }
        }
    }

    #[test]
    fn rollback_switch_suppresses_duplicate_notices_but_reports_loops(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        outcome_byte in any::<u8>(),
        issued_at in 10u64..1000,
    ) {
        let origin_key = key_from_tag(10, salt);
        let peer_a_key = key_from_tag(11, salt);
        let peer_b_key = key_from_tag(12, salt);
        let peer_a_pk = peer_a_key.verifying_key().to_bytes();
        let peer_b_pk = peer_b_key.verifying_key().to_bytes();

        let expires_at = issued_at + 100;
        let query = make_query(&origin_key, nonce_byte, issued_at, 100, 4);
        let now = issued_at + 5;

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 60);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        // First arrival runs; repeat does not rerun and emits no notice.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&query, &[], true, now + 1),
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );

        let outcome: OutcomeId = [outcome_byte; 32];
        prop_assert!(informer.complete(&query, outcome).is_ok());
        prop_assert_eq!(
            informer.arrive(&query, &[], true, now + 2),
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );

        // Loops are still detected and reported with verifiable evidence.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_pk, expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_pk, expires_at);
        let loop_arrival = informer.arrive(&query, &[g1, g2], false, now + 3);
        match loop_arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.sender, Some(peer_b_pk));
                prop_assert_eq!(notice.recipients(), vec![query.origin, peer_b_pk]);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected Loop arrival, got {:?}", other);
            }
        }
    }

    #[test]
    fn refused_arrivals_never_emit_notices(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..1000,
    ) {
        let origin_key = key_from_tag(20, salt);
        let peer_a_key = key_from_tag(21, salt);
        let peer_b_key = key_from_tag(22, salt);
        let peer_a_pk = peer_a_key.verifying_key().to_bytes();
        let peer_b_pk = peer_b_key.verifying_key().to_bytes();

        let expires_at = issued_at + 100;
        let query = make_query(&origin_key, nonce_byte, issued_at, 100, 4);
        let now = issued_at + 5;

        let mut informer = LoopInformer::new(peer_a_key.clone(), 1, 60);

        // Unaddressed direct arrival.
        let not_addr = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(&not_addr, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(not_addr.notice().is_none());

        // Chain granted to peer_b instead of peer_a.
        let g_wrong = RelayGrant::issue(&origin_key, &query, None, peer_b_pk, expires_at);
        let wrong_holder = informer.arrive(&query, &[g_wrong], false, now);
        prop_assert_eq!(&wrong_holder, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(wrong_holder.notice().is_none());

        // Self-grant (peer_a grants peer_a).
        let g_self = RelayGrant::issue(&peer_a_key, &query, None, peer_a_pk, expires_at);
        let self_grant = informer.arrive(&query, &[g_self], false, now);
        prop_assert_eq!(&self_grant, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(self_grant.notice().is_none());

        // Expired at arrival time.
        let expired = informer.arrive(&query, &[], true, expires_at);
        prop_assert!(matches!(expired, Arrival::Refused(Refusal::Chain(_))));
        prop_assert!(expired.notice().is_none());

        // Tampered query signature.
        let mut bad_query = query.clone();
        bad_query.signature[0] ^= 0xff;
        let bad_sig = informer.arrive(&bad_query, &[], true, now);
        prop_assert!(matches!(bad_sig, Arrival::Refused(Refusal::Chain(_))));
        prop_assert!(bad_sig.notice().is_none());

        // Fill capacity = 1 ledger, then a second distinct query is refused with LedgerFull.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        let q2 = make_query(&origin_key, nonce_byte.wrapping_add(1), issued_at, 100, 4);
        let full = informer.arrive(&q2, &[], true, now);
        prop_assert_eq!(&full, &Arrival::Refused(Refusal::LedgerFull));
        prop_assert!(full.notice().is_none());
    }

    #[test]
    fn loop_detection_only_triggers_for_local_peer_on_path(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..1000,
    ) {
        let origin_key = key_from_tag(30, salt);
        let peer_a_key = key_from_tag(31, salt);
        let peer_b_key = key_from_tag(32, salt);
        let peer_c_key = key_from_tag(33, salt);
        let peer_a_pk = peer_a_key.verifying_key().to_bytes();
        let peer_b_pk = peer_b_key.verifying_key().to_bytes();
        let peer_c_pk = peer_c_key.verifying_key().to_bytes();

        let expires_at = issued_at + 100;
        let query = make_query(&origin_key, nonce_byte, issued_at, 100, 6);
        let now = issued_at + 5;

        // Build path peer_a -> peer_b -> peer_a -> peer_c.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_pk, expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_pk, expires_at);
        let g3 = RelayGrant::issue(&peer_a_key, &query, Some(&g2), peer_c_pk, expires_at);

        // At peer_a, [g1, g2] is a loop.
        let mut informer_a = LoopInformer::new(peer_a_key, 16, 60);
        let at_a = informer_a.arrive(&query, &[g1.clone(), g2.clone()], false, now);
        let at_a_is_loop = matches!(at_a, Arrival::Loop { .. });
        prop_assert!(at_a_is_loop);

        // At peer_c, [g1, g2, g3] revisits peer_a (not peer_c), so peer_c runs it.
        let mut informer_c = LoopInformer::new(peer_c_key, 16, 60);
        let at_c = informer_c.arrive(&query, &[g1, g2, g3], false, now);
        prop_assert_eq!(at_c, Arrival::Run);
    }

    #[test]
    fn verify_notice_rejects_tampering_and_malformed_evidence(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..1000,
    ) {
        let origin_key = key_from_tag(40, salt);
        let peer_a_key = key_from_tag(41, salt);
        let peer_b_key = key_from_tag(42, salt);
        let peer_a_pk = peer_a_key.verifying_key().to_bytes();
        let peer_b_pk = peer_b_key.verifying_key().to_bytes();

        let expires_at = issued_at + 100;
        let query = make_query(&origin_key, nonce_byte, issued_at, 100, 4);
        let other_query = make_query(&origin_key, nonce_byte.wrapping_add(1), issued_at, 100, 4);
        let now = issued_at + 5;

        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_pk, expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_pk, expires_at);

        let mut informer_a = LoopInformer::new(peer_a_key.clone(), 16, 60);
        let valid_notice = match informer_a.arrive(&query, &[g1.clone(), g2], false, now) {
            Arrival::Loop { notice } => notice,
            other => {
                prop_assert!(false, "expected Loop notice, got {:?}", other);
                return Ok(());
            }
        };
        prop_assert_eq!(verify_notice(&query, &valid_notice), Ok(()));

        // Wrong request.
        prop_assert_eq!(
            verify_notice(&other_query, &valid_notice),
            Err(NoticeError::WrongRequest)
        );

        // Tampered signature.
        let mut bad_sig = valid_notice.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Loop notice with empty evidence (re-signed).
        let mut empty_ev = valid_notice.clone();
        empty_ev.evidence.clear();
        empty_ev.sign(&peer_a_key);
        prop_assert_eq!(
            verify_notice(&query, &empty_ev),
            Err(NoticeError::EvidenceShape)
        );

        // Duplicate notice carrying evidence (re-signed).
        let mut dup_with_ev = valid_notice.clone();
        dup_with_ev.kind = NoticeKind::DuplicateInFlight;
        dup_with_ev.sign(&peer_a_key);
        prop_assert_eq!(
            verify_notice(&query, &dup_with_ev),
            Err(NoticeError::EvidenceShape)
        );

        // Mismatched sender in loop notice (re-signed).
        let mut bad_sender = valid_notice.clone();
        bad_sender.sender = None;
        bad_sender.sign(&peer_a_key);
        prop_assert_eq!(
            verify_notice(&query, &bad_sender),
            Err(NoticeError::NotTheReporter)
        );

        // Evidence chain granted to peer_a by origin without peer_a in path -> NoSelfVisit.
        let g_no_visit = RelayGrant::issue(&origin_key, &query, None, peer_a_pk, expires_at);
        let mut no_visit = Notice {
            request_id: query.request_id,
            origin: query.origin,
            reporter: peer_a_pk,
            sender: Some(query.origin),
            kind: NoticeKind::Loop,
            observed_at: now,
            evidence: vec![g_no_visit],
            signature: [0; 64],
        };
        no_visit.sign(&peer_a_key);
        prop_assert_eq!(
            verify_notice(&query, &no_visit),
            Err(NoticeError::NoSelfVisit)
        );
    }

    #[test]
    fn notice_recipients_deduplicates_origin_and_sender(
        salt in any::<u8>(),
        nonce_byte in any::<u8>(),
        issued_at in 10u64..1000,
    ) {
        let origin_key = key_from_tag(50, salt);
        let peer_key = key_from_tag(51, salt);
        let relay_key = key_from_tag(52, salt);
        let query = make_query(&origin_key, nonce_byte, issued_at, 100, 4);
        let relay_pk = relay_key.verifying_key().to_bytes();

        let base = Notice {
            request_id: query.request_id,
            origin: query.origin,
            reporter: peer_key.verifying_key().to_bytes(),
            sender: None,
            kind: NoticeKind::DuplicateInFlight,
            observed_at: issued_at + 1,
            evidence: Vec::new(),
            signature: [0; 64],
        };
        prop_assert_eq!(base.recipients(), vec![query.origin]);

        let mut same_sender = base.clone();
        same_sender.sender = Some(query.origin);
        prop_assert_eq!(same_sender.recipients(), vec![query.origin]);

        let mut diff_sender = base;
        diff_sender.sender = Some(relay_pk);
        prop_assert_eq!(diff_sender.recipients(), vec![query.origin, relay_pk]);
    }
}
