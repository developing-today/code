//! Run 53 cross-module property tests for `federation::slices::b22_loop_inform`
//! and `federation::slices::b06_rejection_events` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, RejectionEvent, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, Refusal, verify_notice,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization,
};
use proptest::prelude::*;

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> OriginQuery {
    OriginQuery::sign(
        origin_key,
        nonce,
        QueryBinding {
            query_digest: [0x11u8; 32],
            scope: b"scope-a".to_vec(),
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: max_hops,
        },
    )
}

proptest! {
    #[test]
    fn b22_loop_informer_duplicate_notice_toggle_and_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        inform_dups in any::<bool>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let query = make_query(&origin_sk, nonce, 100, 500, 4);

        let mut informer = LoopInformer::new(peer_sk, 16, 60);
        informer.set_inform_duplicates(inform_dups);
        prop_assert_eq!(informer.inform_duplicates(), inform_dups);

        // Unaddressed direct arrival is refused fail-closed.
        let unaddr = informer.arrive(&query, &[], false, 200);
        prop_assert_eq!(unaddr.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!unaddr.should_run());

        // First addressed arrival runs.
        let first = informer.arrive(&query, &[], true, 200);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());

        // Second arrival while in-flight is Duplicate; notice respects toggle and verifies.
        let dup_inflight = informer.arrive(&query, &[], true, 201);
        prop_assert!(!dup_inflight.should_run());
        match dup_inflight {
            Arrival::Duplicate { completed, notice } => {
                prop_assert!(completed.is_none());
                if inform_dups {
                    let n = notice.expect("notice emitted when inform_duplicates is true");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert_eq!(verify_notice(&query, &n), Ok(()));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate, got {other:?}"),
        }

        // Complete query, then third arrival surfaces cached outcome.
        prop_assert!(informer.complete(&query, outcome).is_ok());
        let dup_done = informer.arrive(&query, &[], true, 202);
        match dup_done {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                if inform_dups {
                    let n = notice.expect("completed duplicate notice emitted");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert_eq!(verify_notice(&query, &n), Ok(()));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate, got {other:?}"),
        }
    }

    #[test]
    fn b22_loop_detection_emits_verifiable_loop_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let peer_a_sk = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_sk = SigningKey::from_bytes(&peer_b_seed);
        let pk_a = peer_a_sk.verifying_key().to_bytes();
        let pk_b = peer_b_sk.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let query = make_query(&origin_sk, nonce, 100, 500, 4);
        let g1 = RelayGrant::issue(&peer_a_sk, &query, None, pk_b, 550);
        let g2 = RelayGrant::issue(&peer_b_sk, &query, Some(&g1), pk_a, 540);

        let mut informer_a = LoopInformer::new(peer_a_sk, 16, 60);
        informer_a.set_inform_duplicates(false);
        let arrival = informer_a.arrive(&query, &[g1, g2], true, 200);
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => prop_assert!(false, "expected Loop, got {other:?}"),
        }
    }

    #[test]
    fn b06_policy_digest_order_invariance_and_chain_tamper_detection(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=5),
        max_age in 1u64..10_000u64,
        max_skew in 0u64..1_000u64,
        event_count in 1usize..=5usize,
        tamper_idx in 0usize..5usize,
    ) {
        let mut signers: Vec<SignerAuthorization> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| SignerAuthorization {
                identity: format!("signer-{i}"),
                verifying_key: *k,
                scopes: BTreeSet::from(["scope-a".to_owned(), "scope-b".to_owned()]),
            })
            .collect();
        let fw = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let d1 = policy_digest(&signers, fw);
        signers.reverse();
        let d2 = policy_digest(&signers, fw);
        prop_assert_eq!(d1, d2);

        // Build a valid hash-chained sequence of RejectionEvents starting at GENESIS.
        let mut events = Vec::with_capacity(event_count);
        let mut prev = GENESIS;
        for seq in 0..event_count {
            let ev = RejectionEvent {
                sequence: u64::try_from(seq).expect("small usize"),
                observed_at: 1_000 + u64::try_from(seq).expect("small usize"),
                path: IngressPath::Internal,
                reason: RejectReason::Unsigned,
                claimed_signer: "alice".to_owned(),
                verifying_key: keys[0],
                key_status: KeyStatus::Unbound,
                signed: false,
                scope: "scope-a".to_owned(),
                event_id: [u8::try_from(seq).expect("small"); 32],
                claimed_issued_at: 900,
                declared_digest: [0x22u8; 32],
                presented_digest: [0x33u8; 32],
                policy_digest: d1,
                prev,
                visibility: Visibility::LocalOnly,
            };
            prev = ev.digest();
            events.push(ev);
        }
        prop_assert_eq!(verify_chain(&events), Ok(()));

        // Corrupting sequence or prev link is caught deterministically.
        let idx = tamper_idx % event_count;
        let mut bad_seq = events.clone();
        bad_seq[idx].sequence = bad_seq[idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(idx)));

        let mut bad_link = events;
        bad_link[idx].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(idx)));
    }
}
