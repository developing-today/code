//! Property-based tests for federation slices B17 (`b17_query_grants`)
//! and B22 (`b22_loop_inform`): signed query and relay-grant chain
//! verification, expiry narrowing, hop-bound enforcement, duplicate and
//! loop notices, rollback toggle, and notice verification.

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17_query_grants;

#[path = "../src/federation/slices/b22_loop_inform.rs"]
#[allow(dead_code)]
mod b22;

use b17_query_grants::{
    ChainError, HOP_CEILING, OriginQuery, QueryError, RelayGrant, verify_chain,
};
use b20_request_identity::QueryBinding;
use b22::{Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_valid_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_id32(),
        prop::collection::vec(any::<u8>(), 0..=48),
        0u64..10_000,
        10u64..10_000,
        1u32..=HOP_CEILING,
    )
        .prop_map(
            |(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at.saturating_add(ttl),
                initial_max_hops,
            },
        )
}

proptest! {
    /// B17 `OriginQuery::sign` verifies before expiry and rejects zero or
    /// over-ceiling hop bounds, expired timestamps, and signature tampering.
    #[test]
    fn b17_origin_query_verify_and_error_paths(
        origin_seed in arb_id32(),
        nonce in arb_id32(),
        binding in arb_valid_binding(),
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let query = OriginQuery::sign(&key, nonce, binding.clone());
        let now = binding.issued_at;

        prop_assert_eq!(query.verify(now), Ok(()));
        prop_assert_eq!(query.verify(binding.expires_at), Err(QueryError::Expired));

        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0xff;
        prop_assert_eq!(bad_sig.verify(now), Err(QueryError::BadSignature));

        let mut bad_id = query;
        bad_id.request_id.0[0] ^= 0xff;
        prop_assert_eq!(bad_id.verify(now), Err(QueryError::RequestIdMismatch));

        let mut zero_hops = binding.clone();
        zero_hops.initial_max_hops = 0;
        prop_assert_eq!(
            OriginQuery::sign(&key, nonce, zero_hops).verify(now),
            Err(QueryError::HopBound)
        );

        let mut over_hops = binding;
        over_hops.initial_max_hops = HOP_CEILING + 1;
        prop_assert_eq!(
            OriginQuery::sign(&key, nonce, over_hops).verify(now),
            Err(QueryError::HopBound)
        );
    }

    /// B17 `RelayGrant` chains verify up to `initial_max_hops - 1`, enforce
    /// monotonic expiry narrowing, and fail closed on hop-bound overflow or
    /// tampered grant signatures.
    #[test]
    fn b17_grant_chain_verification_and_narrowing(
        origin_seed in arb_id32(),
        r1_seed in arb_id32(),
        r2_seed in arb_id32(),
        target_seed in arb_id32(),
        nonce in arb_id32(),
        mut binding in arb_valid_binding(),
    ) {
        binding.initial_max_hops = 3;
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r1_key = SigningKey::from_bytes(&r1_seed);
        let r2_key = SigningKey::from_bytes(&r2_seed);
        let target_key = SigningKey::from_bytes(&target_seed);

        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        let now = binding.issued_at;
        let mid_exp = binding.expires_at.saturating_sub(2).max(now + 1);

        let g1 = RelayGrant::issue(
            &r1_key,
            &query,
            None,
            r2_key.verifying_key().to_bytes(),
            mid_exp,
        );
        let g2 = RelayGrant::issue(
            &r2_key,
            &query,
            Some(&g1),
            target_key.verifying_key().to_bytes(),
            mid_exp,
        );

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now);
        prop_assert!(path.is_ok());
        if let Ok(path) = path {
            prop_assert_eq!(path.relays.len(), 2);
            prop_assert_eq!(path.holder, Some(target_key.verifying_key().to_bytes()));
            prop_assert_eq!(path.remaining_hops, 0);
        }

        // Widening expiry beyond parent is rejected.
        let widened = RelayGrant::issue(
            &r2_key,
            &query,
            Some(&g1),
            target_key.verifying_key().to_bytes(),
            mid_exp.saturating_add(1),
        );
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], now),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Adding a 3rd grant exceeds initial_max_hops = 3.
        let g3 = RelayGrant::issue(
            &target_key,
            &query,
            Some(&g2),
            origin_key.verifying_key().to_bytes(),
            mid_exp,
        );
        prop_assert_eq!(
            verify_chain(&query, &[g1, g2, g3], now),
            Err(ChainError::HopBoundExceeded { index: 2 })
        );
    }

    /// B22 `LoopInformer` returns `Run` on first arrival, emits verifiable
    /// duplicate notices (respecting the `set_inform_duplicates` rollback
    /// switch), and emits verifiable loop notices with signed chain evidence.
    #[test]
    fn b22_duplicate_loop_and_notice_verification(
        origin_seed in arb_id32(),
        peer_a_seed in arb_id32(),
        peer_b_seed in arb_id32(),
        nonce in arb_id32(),
        outcome in arb_id32(),
        mut binding in arb_valid_binding(),
    ) {
        prop_assume!(peer_a_seed != peer_b_seed);
        binding.initial_max_hops = 4;

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);

        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        let now = binding.issued_at;
        let mut informer = LoopInformer::new(peer_a_key.clone(), 8, 60);

        // Direct arrival -> Run.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        // In-flight duplicate -> verifiable DuplicateInFlight notice.
        match informer.arrive(&query, &[], true, now) {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                let mut tampered = notice;
                tampered.signature[0] ^= 0xff;
                prop_assert_eq!(
                    verify_notice(&query, &tampered),
                    Err(NoticeError::BadSignature)
                );
            }
            other => prop_assert!(false, "expected in-flight duplicate notice, got {other:?}"),
        }

        // Complete and toggle rollback switch off: duplicate still recognized, notice suppressed.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        informer.set_inform_duplicates(false);
        prop_assert_eq!(
            informer.arrive(&query, &[], true, now),
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );

        // Self-grant (A -> A) is refused.
        let self_grant = RelayGrant::issue(
            &peer_a_key,
            &query,
            None,
            peer_a_key.verifying_key().to_bytes(),
            binding.expires_at,
        );
        prop_assert_eq!(
            informer.arrive(&query, &[self_grant], false, now),
            Arrival::Refused(Refusal::SelfGrant)
        );

        // Loop (A -> B -> A) produces a verifiable loop notice even with duplicate notices off.
        let g1 = RelayGrant::issue(
            &peer_a_key,
            &query,
            None,
            peer_b_key.verifying_key().to_bytes(),
            binding.expires_at,
        );
        let g2 = RelayGrant::issue(
            &peer_b_key,
            &query,
            Some(&g1),
            peer_a_key.verifying_key().to_bytes(),
            binding.expires_at,
        );
        match informer.arrive(&query, &[g1, g2], false, now) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => prop_assert!(false, "expected loop notice, got {other:?}"),
        }
    }
}
