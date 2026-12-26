#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`
//! (Run 72 audit, Refs #4406, Refs #20785).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_seed: u8,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> OriginQuery {
    let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
    let binding = QueryBinding {
        query_digest,
        scope: b"scope/audit".to_vec(),
        issued_at,
        expires_at,
        initial_max_hops,
    };
    OriginQuery::sign(&origin_key, nonce, binding)
}

proptest! {
    #[test]
    fn notice_preimage_is_domain_separated_and_recipients_deduplicate_origin(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        reporter in any::<[u8; 32]>(),
        other_sender in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
        outcome in any::<[u8; 32]>(),
    ) {
        let base = Notice {
            request_id: RequestId(req_bytes),
            origin,
            reporter,
            sender: Some(origin),
            kind: NoticeKind::DuplicateInFlight,
            observed_at,
            evidence: Vec::new(),
            signature: [0; 64],
        };
        let p1 = base.preimage();
        prop_assert!(p1.starts_with(NOTICE_DOMAIN));
        prop_assert_eq!(p1.clone(), base.preimage());
        prop_assert_eq!(base.recipients(), vec![origin]);

        let mut completed = base.clone();
        completed.kind = NoticeKind::DuplicateCompleted { outcome };
        prop_assert_ne!(p1, completed.preimage());

        let mut distinct_sender = base;
        distinct_sender.sender = Some(other_sender);
        if other_sender == origin {
            prop_assert_eq!(distinct_sender.recipients(), vec![origin]);
        } else {
            prop_assert_eq!(distinct_sender.recipients(), vec![origin, other_sender]);
        }
    }

    #[test]
    fn direct_arrival_lifecycle_run_duplicate_in_flight_and_completed(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000,
        ttl in 10u64..=3_600,
    ) {
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;
        let query = make_query(1, nonce, query_digest, issued_at, expires_at, 4);
        let local_key = SigningKey::from_bytes(&[2; 32]);
        let mut informer = LoopInformer::new(local_key, 16, 60);

        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(first.as_str(), "run");
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        let second = informer.arrive(&query, &[], true, now + 1);
        prop_assert_eq!(second.as_str(), "duplicate");
        prop_assert!(!second.should_run());
        match second {
            Arrival::Duplicate { completed, notice } => {
                prop_assert!(completed.is_none());
                let n = notice.expect("duplicate notice enabled");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected Duplicate, got {:?}", other),
        }

        informer.complete(&query, outcome).expect("complete request");

        let third = informer.arrive(&query, &[], true, now + 2);
        match third {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                let n = notice.expect("completed duplicate notice");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected DuplicateCompleted, got {:?}", other),
        }
    }

    #[test]
    fn rollback_switch_suppresses_duplicate_notice_without_rerunning(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        let query = make_query(3, nonce, query_digest, 1_000, 2_000, 4);
        let local_key = SigningKey::from_bytes(&[4; 32]);
        let mut informer = LoopInformer::new(local_key, 16, 60);
        prop_assert!(informer.inform_duplicates());
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        let first = informer.arrive(&query, &[], true, 1_010);
        prop_assert!(first.should_run());

        let second = informer.arrive(&query, &[], true, 1_020);
        prop_assert!(!second.should_run());
        prop_assert!(second.notice().is_none());
        prop_assert!(matches!(
            second,
            Arrival::Duplicate {
                completed: None,
                notice: None
            }
        ), "expected Duplicate with no notice");
    }

    #[test]
    fn signed_loop_path_emits_verifiable_notice_and_detects_tampering(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000,
        ttl in 100u64..=3_600,
    ) {
        let expires_at = issued_at + ttl;
        let now = issued_at + 10;
        let query = make_query(10, nonce, query_digest, issued_at, expires_at, 4);

        let peer_a_key = SigningKey::from_bytes(&[11; 32]);
        let peer_b_key = SigningKey::from_bytes(&[12; 32]);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();

        // Peer A grants to Peer B, then Peer B grants back to Peer A.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_id, expires_at);
        let grants = vec![g1, g2];

        let mut informer = LoopInformer::new(peer_a_key, 16, 60);
        let arrival = informer.arrive(&query, &grants, false, now);
        prop_assert_eq!(arrival.as_str(), "loop");
        prop_assert!(!arrival.should_run());

        match arrival {
            Arrival::Loop { mut notice } => {
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

                // Tampering with observed_at invalidates the signature.
                let mut tampered_ts = notice.clone();
                tampered_ts.observed_at = tampered_ts.observed_at.wrapping_add(1);
                prop_assert_eq!(verify_notice(&query, &tampered_ts), Err(NoticeError::BadSignature));

                // Stripping evidence from a loop notice fails signature/shape checks.
                notice.evidence.clear();
                prop_assert!(verify_notice(&query, &notice).is_err());
            }
            other => prop_assert!(false, "expected Loop, got {:?}", other),
        }
    }

    #[test]
    fn not_addressed_and_self_grant_refusals_emit_no_notice(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        let query = make_query(20, nonce, query_digest, 1_000, 2_000, 4);
        let local_key = SigningKey::from_bytes(&[21; 32]);
        let local_id = local_key.verifying_key().to_bytes();
        let self_grant = RelayGrant::issue(&local_key, &query, None, local_id, 2_000);

        let mut informer = LoopInformer::new(local_key, 16, 60);

        let unaddressed = informer.arrive(&query, &[], false, 1_050);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        let self_granted = informer.arrive(&query, &[self_grant], false, 1_050);
        prop_assert_eq!(&self_granted, &Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(self_granted.notice().is_none());
    }
}
