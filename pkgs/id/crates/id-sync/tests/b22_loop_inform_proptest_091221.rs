//! Property-based tests for [`id_sync::federation::slices::b22_loop_inform`].
//!
//! Covers first-arrival execution, duplicate in-flight and completed notices,
//! duplicate-notice rollback switch, signed loop-evidence detection, refusal
//! paths, and notice signature tamper rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(origin_seed: u8, nonce_seed: u8, now: u64, ttl: u64, max_hops: u32) -> OriginQuery {
    let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
    let binding = QueryBinding {
        query_digest: [nonce_seed; 32],
        scope: b"world:test".to_vec(),
        issued_at: now,
        expires_at: now.saturating_add(ttl),
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(&origin_key, [nonce_seed; 32], binding)
}

proptest! {
    /// A valid direct arrival runs once, a repeat while in-flight emits a
    /// verifiable `DuplicateInFlight` notice, and after `complete` a repeat
    /// returns the cached outcome with a verifiable `DuplicateCompleted` notice.
    /// Turning `set_inform_duplicates(false)` suppresses the notice while
    /// preserving deduplication.
    #[test]
    fn duplicate_lifecycle_and_rollback_switch(
        origin_seed in 1u8..=80u8,
        peer_seed in 81u8..=160u8,
        nonce_seed in 1u8..=250u8,
        outcome_seed in 1u8..=250u8,
        now in 100u64..=10_000u64,
    ) {
        let query = make_query(origin_seed, nonce_seed, now, 600, 4);
        let peer_key = SigningKey::from_bytes(&[peer_seed; 32]);
        let mut informer = LoopInformer::new(peer_key, 16, 60);

        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        match informer.arrive(&query, &[], true, now.saturating_add(1)) {
            Arrival::Duplicate { completed: outcome, notice } => {
                prop_assert!(outcome.is_none());
                let notice = notice.expect("duplicate notice enabled by default");
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(verify_notice(&query, &notice).is_ok());

                let mut tampered = notice;
                tampered.signature[0] ^= 0xFF;
                prop_assert_eq!(verify_notice(&query, &tampered), Err(NoticeError::BadSignature));
            }
            other => prop_assert!(false, "expected DuplicateInFlight, got {other:?}"),
        }

        let outcome_id: OutcomeId = [outcome_seed; 32];
        informer.complete(&query, outcome_id).expect("complete");
        match informer.arrive(&query, &[], true, now.saturating_add(2)) {
            Arrival::Duplicate { completed: outcome, notice } => {
                prop_assert_eq!(outcome, Some(outcome_id));
                let notice = notice.expect("duplicate notice enabled");
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome: outcome_id });
                prop_assert!(verify_notice(&query, &notice).is_ok());
            }
            other => prop_assert!(false, "expected DuplicateCompleted, got {other:?}"),
        }

        informer.set_inform_duplicates(false);
        match informer.arrive(&query, &[], true, now.saturating_add(3)) {
            Arrival::Duplicate { completed: outcome, notice } => {
                prop_assert_eq!(outcome, Some(outcome_id));
                prop_assert!(notice.is_none());
            }
            other => prop_assert!(false, "expected silent Duplicate, got {other:?}"),
        }
    }

    /// When a relayed query returns to a peer already present on its signed
    /// grant path (via another relay), `LoopInformer::arrive` returns
    /// `Arrival::Loop` with verifiable signed chain evidence, and refuses
    /// unaddressed direct arrivals and self-grants.
    #[test]
    fn loop_detection_and_refusal_paths(
        origin_seed in 1u8..=60u8,
        relay_a_seed in 61u8..=120u8,
        relay_b_seed in 121u8..=180u8,
        nonce_seed in 1u8..=250u8,
        now in 100u64..=10_000u64,
    ) {
        let expires = now.saturating_add(600);
        let query = make_query(origin_seed, nonce_seed, now, 600, 4);
        let key_a = SigningKey::from_bytes(&[relay_a_seed; 32]);
        let key_b = SigningKey::from_bytes(&[relay_b_seed; 32]);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let mut informer_a = LoopInformer::new(key_a.clone(), 16, 60);

        prop_assert_eq!(
            informer_a.arrive(&query, &[], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        );

        let self_grant = RelayGrant::issue(&key_a, &query, None, peer_a, expires);
        prop_assert_eq!(
            informer_a.arrive(&query, &[self_grant], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        );

        let g1 = RelayGrant::issue(&key_a, &query, None, peer_b, expires);
        let g2 = RelayGrant::issue(&key_b, &query, Some(&g1), peer_a, expires);
        match informer_a.arrive(&query, &[g1, g2], false, now) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.reporter, peer_a);
                prop_assert_eq!(notice.sender, Some(peer_b));
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert!(verify_notice(&query, &notice).is_ok());
                let recipients = notice.recipients();
                prop_assert_eq!(recipients[0], query.origin);
                prop_assert!(recipients.contains(&peer_b));
            }
            other => prop_assert!(false, "expected Arrival::Loop, got {other:?}"),
        }
    }
}
