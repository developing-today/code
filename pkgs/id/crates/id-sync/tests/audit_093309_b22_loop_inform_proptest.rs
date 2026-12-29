#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b22_loop_inform`] (Run 125).
//!
//! Covers `LoopInformer::arrive` across unaddressed direct arrivals, first-run
//! admission, in-flight and completed duplicate notices, rollback-switch
//! suppression (`set_inform_duplicates(false)`), self-grant refusal, signed
//! loop detection with full grant-chain evidence, and `verify_notice` tamper
//! rejection (`WrongRequest`, `BadSignature`, `EvidenceShape`).
//!
//! Refs #10230, #9110.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops,
    }
}

proptest! {
    #[test]
    fn direct_and_relayed_duplicate_lifecycle_and_rollback_switch(
        origin_seed in any::<[u8; 32]>(),
        local_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 100u64..10_000,
        ttl in 100u64..5_000,
        now_offset in 0u64..99,
    ) {
        prop_assume!(origin_seed != local_seed);
        prop_assume!(relay_seed != local_seed);
        prop_assume!(relay_seed != origin_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let local_key = SigningKey::from_bytes(&local_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let expires_at = issued_at + ttl;
        let now = issued_at + now_offset;

        let binding = make_binding(query_digest, scope, issued_at, expires_at, 4);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let mut informer = LoopInformer::new(local_key.clone(), 16, 60);
        let local_peer = informer.peer();
        let relay_peer = relay_key.verifying_key().to_bytes();

        // Direct arrival not addressed to this peer is refused without a notice.
        let refused = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(refused.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!refused.should_run());
        prop_assert!(refused.notice().is_none());

        // First valid direct arrival runs locally.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Relayed repeat while in flight emits a signed DuplicateInFlight notice.
        let grant = RelayGrant::issue(&relay_key, &query, None, local_peer, expires_at);
        let dup_in_flight = informer.arrive(&query, std::slice::from_ref(&grant), false, now);
        match dup_in_flight {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(!notice.kind.is_loop());
                prop_assert!(notice.evidence.is_empty());
                prop_assert_eq!(notice.sender, Some(relay_peer));
                prop_assert_eq!(notice.recipients(), vec![query.origin, relay_peer]);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

                // Flipping a signature bit fails closed with BadSignature.
                let mut bad_sig = notice.clone();
                bad_sig.signature[0] ^= 0xff;
                prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

                // Attaching evidence to a duplicate notice and re-signing fails EvidenceShape.
                let mut bad_shape = notice;
                bad_shape.evidence.push(grant);
                bad_shape.sign(&local_key);
                prop_assert_eq!(
                    verify_notice(&query, &bad_shape),
                    Err(NoticeError::EvidenceShape)
                );
            }
            other => {
                prop_assert!(false, "expected Duplicate(None, Some(notice)), got {other:?}");
            }
        }

        // Complete the request and verify DuplicateCompleted notice carries cached outcome.
        prop_assert!(informer.complete(&query, outcome).is_ok());
        let dup_done = informer.arrive(&query, &[], true, now);
        match dup_done {
            Arrival::Duplicate {
                completed: Some(cached),
                notice: Some(notice),
            } => {
                prop_assert_eq!(cached, outcome);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(notice.sender, None);
                prop_assert_eq!(notice.recipients(), vec![query.origin]);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected Duplicate(Some, Some(notice)), got {other:?}");
            }
        }

        // Rollback switch suppresses duplicate notices while never re-running.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let suppressed = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(
            suppressed,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn signed_loop_detection_and_self_grant_refusal(
        origin_seed in any::<[u8; 32]>(),
        local_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        issued_at in 100u64..10_000,
        ttl in 100u64..5_000,
    ) {
        prop_assume!(origin_seed != local_seed);
        prop_assume!(relay_seed != local_seed);
        prop_assume!(relay_seed != origin_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let local_key = SigningKey::from_bytes(&local_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;

        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, 4);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let mut informer = LoopInformer::new(local_key.clone(), 16, 60);
        let local_peer = informer.peer();
        let relay_peer = relay_key.verifying_key().to_bytes();

        // A grant where local_peer grants itself is refused as SelfGrant (no loop notice).
        let self_grant = RelayGrant::issue(&local_key, &query, None, local_peer, expires_at);
        prop_assert_eq!(
            informer.arrive(&query, &[self_grant], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        );

        // Two-hop loop: local -> relay -> local is still reported even with duplicate notices off.
        informer.set_inform_duplicates(false);
        let hop1 = RelayGrant::issue(&local_key, &query, None, relay_peer, expires_at);
        let hop2 = RelayGrant::issue(&relay_key, &query, Some(&hop1), local_peer, expires_at);
        let chain = vec![hop1, hop2];
        let arrival = informer.arrive(&query, &chain, false, now);
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(notice.evidence.as_slice(), chain.as_slice());
                prop_assert_eq!(notice.sender, Some(relay_peer));
                prop_assert_eq!(notice.recipients(), vec![query.origin, relay_peer]);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

                // Verifying the notice against a different query fails with WrongRequest.
                let mut other_nonce = nonce;
                other_nonce[0] ^= 0x01;
                let other_query = OriginQuery::sign(
                    &origin_key,
                    other_nonce,
                    make_binding(query_digest, scope, issued_at, expires_at, 4),
                );
                prop_assert_eq!(
                    verify_notice(&other_query, &notice),
                    Err(NoticeError::WrongRequest)
                );
            }
            other => {
                prop_assert!(false, "expected Arrival::Loop, got {other:?}");
            }
        }
    }
}
