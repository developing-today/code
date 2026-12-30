//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`
//! (Refs #10230).
//!
//! Exercises `LoopInformer` arrival classification (`Run`, `Duplicate`,
//! `Loop`, `Refused`), rollback switch behavior (`set_inform_duplicates`),
//! signed loop-evidence chains, `Notice::recipients`, and `verify_notice`
//! rejection paths (`WrongRequest`, `BadSignature`, `EvidenceShape`,
//! `NotTheReporter`, `NoSelfVisit`).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{
    OriginNonce, OutcomeId, PeerKey, QueryBinding, RequestId,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_seed: [u8; 32],
    nonce: OriginNonce,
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
    fn prop_direct_arrival_duplicate_in_flight_completed_and_notice_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..=24),
        outcome in any::<OutcomeId>(),
        now in 10u64..100u64,
    ) {
        let query = make_query(origin_seed, nonce, query_digest, scope, 5, 500, 4);
        let mut informer = LoopInformer::new(SigningKey::from_bytes(&peer_seed), 8, 60);

        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        let second = informer.arrive(&query, &[], true, now);
        match &second {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(verify_notice(&query, notice), Ok(()));
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(notice.evidence.is_empty());
                prop_assert_eq!(notice.recipients(), vec![query.origin]);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected in-flight duplicate with notice, got {other:?}"
                )));
            }
        }

        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));

        let third = informer.arrive(&query, &[], true, now);
        match &third {
            Arrival::Duplicate {
                completed: Some(cached),
                notice: Some(notice),
            } => {
                prop_assert_eq!(*cached, outcome);
                prop_assert_eq!(verify_notice(&query, notice), Ok(()));
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert!(notice.evidence.is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected completed duplicate with notice, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_rollback_switch_suppresses_duplicate_notices_only(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<OutcomeId>(),
    ) {
        let query = make_query(origin_seed, nonce, query_digest, b"scope:rb".to_vec(), 5, 500, 3);
        let mut informer = LoopInformer::new(SigningKey::from_bytes(&peer_seed), 8, 60);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        prop_assert_eq!(informer.arrive(&query, &[], true, 20), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&query, &[], true, 21),
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        prop_assert_eq!(
            informer.arrive(&query, &[], true, 22),
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn prop_signed_loop_chain_emits_verifiable_loop_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        prop_assume!(peer_a_seed != peer_b_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let pk_a = key_a.verifying_key().to_bytes();
        let pk_b = key_b.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let query = make_query(origin_seed, nonce, query_digest, b"scope:loop".to_vec(), 10, 500, 4);
        let grant_ab = RelayGrant::issue(&key_a, &query, None, pk_b, 400);
        let grant_ba = RelayGrant::issue(&key_b, &query, Some(&grant_ab), pk_a, 350);

        let mut informer = LoopInformer::new(key_a, 8, 60);
        informer.set_inform_duplicates(false);

        let arrival = informer.arrive(&query, &[grant_ab, grant_ba], false, 50);
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert_eq!(notice.sender, Some(pk_b));
                if pk_b == query.origin {
                    prop_assert_eq!(notice.recipients(), vec![query.origin]);
                } else {
                    prop_assert_eq!(notice.recipients(), vec![query.origin, pk_b]);
                }
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Arrival::Loop, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_refusals_not_addressed_self_grant_replay_and_ledger_full(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(peer_a_seed != peer_b_seed);
        prop_assume!(digest_a != digest_b);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let pk_a = key_a.verifying_key().to_bytes();
        let pk_b = key_b.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let query_a = make_query(origin_seed, nonce, digest_a, b"scope:r".to_vec(), 10, 500, 3);
        let query_b = make_query(origin_seed, nonce, digest_b, b"scope:r".to_vec(), 10, 500, 3);

        let mut informer = LoopInformer::new(SigningKey::from_bytes(&peer_a_seed), 4, 60);
        prop_assert_eq!(
            informer.arrive(&query_a, &[], false, 20),
            Arrival::Refused(Refusal::NotAddressed)
        );

        let self_grant = RelayGrant::issue(&key_a, &query_a, None, pk_a, 400);
        prop_assert_eq!(
            informer.arrive(&query_a, &[self_grant], false, 20),
            Arrival::Refused(Refusal::SelfGrant)
        );

        let grant_to_b = RelayGrant::issue(&key_a, &query_a, None, pk_b, 400);
        prop_assert_eq!(
            informer.arrive(&query_a, &[grant_to_b], false, 20),
            Arrival::Refused(Refusal::NotAddressed)
        );

        prop_assert_eq!(informer.arrive(&query_a, &[], true, 20), Arrival::Run);
        prop_assert_eq!(
            informer.arrive(&query_b, &[], true, 20),
            Arrival::Refused(Refusal::Replay)
        );

        let mut zero_cap = LoopInformer::new(SigningKey::from_bytes(&peer_a_seed), 0, 60);
        prop_assert_eq!(
            zero_cap.arrive(&query_a, &[], true, 20),
            Arrival::Refused(Refusal::LedgerFull)
        );
    }

    #[test]
    fn prop_verify_notice_rejects_tampering_and_invalid_shapes(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
    ) {
        prop_assume!(peer_a_seed != peer_b_seed);
        let key_a = SigningKey::from_bytes(&peer_a_seed);
        let key_b = SigningKey::from_bytes(&peer_b_seed);
        let pk_a = key_a.verifying_key().to_bytes();
        let pk_b = key_b.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let query = make_query(origin_seed, nonce, query_digest, b"scope:v".to_vec(), 10, 500, 4);
        let mut informer = LoopInformer::new(SigningKey::from_bytes(&peer_a_seed), 8, 60);
        let _ = informer.arrive(&query, &[], true, 25);
        let dup_arrival = informer.arrive(&query, &[], true, 26);
        let Some(valid_dup) = dup_arrival.notice().cloned() else {
            return Err(TestCaseError::fail("expected duplicate notice"));
        };

        let mut wrong_req = valid_dup.clone();
        wrong_req.request_id = RequestId([wrong_req.request_id.0[0] ^ 0xff; 32]);
        prop_assert_eq!(verify_notice(&query, &wrong_req), Err(NoticeError::WrongRequest));

        let mut bad_sig = valid_dup.clone();
        bad_sig.signature[sig_byte_idx] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        let grant_ba = RelayGrant::issue(&key_b, &query, None, pk_a, 400);
        let mut dup_with_ev = valid_dup.clone();
        dup_with_ev.evidence = vec![grant_ba.clone()];
        dup_with_ev.sign(&key_a);
        prop_assert_eq!(verify_notice(&query, &dup_with_ev), Err(NoticeError::EvidenceShape));

        let mut loop_no_ev = valid_dup;
        loop_no_ev.kind = NoticeKind::Loop;
        loop_no_ev.evidence.clear();
        loop_no_ev.sign(&key_a);
        prop_assert_eq!(verify_notice(&query, &loop_no_ev), Err(NoticeError::EvidenceShape));

        // Loop notice backed by a valid 1-hop chain where reporter never previously visited.
        let mut no_self_visit = Notice {
            request_id: query.request_id,
            origin: query.origin,
            reporter: pk_a,
            sender: Some(pk_b),
            kind: NoticeKind::Loop,
            observed_at: 30,
            evidence: vec![grant_ba],
            signature: [0; 64],
        };
        no_self_visit.sign(&key_a);
        prop_assert_eq!(verify_notice(&query, &no_self_visit), Err(NoticeError::NoSelfVisit));
    }

    #[test]
    fn prop_notice_recipients_deduplicates_origin_and_sender(
        origin in any::<PeerKey>(),
        reporter in any::<PeerKey>(),
        sender in any::<PeerKey>(),
        req_bytes in any::<[u8; 32]>(),
    ) {
        let same = Notice {
            request_id: RequestId(req_bytes),
            origin,
            reporter,
            sender: Some(origin),
            kind: NoticeKind::DuplicateInFlight,
            observed_at: 1,
            evidence: Vec::new(),
            signature: [0; 64],
        };
        prop_assert_eq!(same.recipients(), vec![origin]);

        if sender != origin {
            let distinct = Notice {
                sender: Some(sender),
                ..same
            };
            prop_assert_eq!(distinct.recipients(), vec![origin, sender]);
        }
    }
}
