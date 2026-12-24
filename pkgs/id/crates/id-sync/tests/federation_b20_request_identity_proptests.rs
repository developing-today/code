//! Property-based tests for [`id_sync::federation::slices::b20_request_identity`].
//!
//! Covers `RequestId::derive` determinism and sensitivity, `RequestIdentity::binding_is_valid`,
//! `DedupLedger` lifecycle transitions (`New`, `DuplicateInFlight`, `DuplicateCompleted`,
//! `Replay`, `Cycle`, `BindingConflict`, `Expired`, `LedgerFull`), idempotent vs.
//! conflicting `complete`, and `prune` retention bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding(min_expires: u64, max_expires: u64) -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..32),
        0u64..min_expires,
        min_expires..=max_expires,
        1u32..=8,
    )
        .prop_map(
            |(query_digest, scope, issued_at, expires_at, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at,
                initial_max_hops,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_id_derivation_is_deterministic_and_tamper_evident(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(1_000, 100_000),
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let mut ident = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(ident.binding_is_valid());

        // Flipping any bit in the derived ID must invalidate binding_is_valid().
        ident.id.0[0] ^= 0x01;
        prop_assert!(!ident.binding_is_valid());
    }

    #[test]
    fn dedup_ledger_lifecycle_and_idempotent_completion(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(2_000, 50_000),
        outcome in any::<[u8; 32]>(),
        other_outcome in any::<[u8; 32]>(),
    ) {
        prop_assume!(outcome != other_outcome);
        let now = binding.expires_at.saturating_sub(100);
        let ident = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(8, 60);

        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.observe(&ident, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);

        // First completion succeeds; repeat with same outcome is idempotent; different outcome conflicts.
        prop_assert_eq!(ledger.complete(&ident, outcome), Ok(()));
        prop_assert_eq!(ledger.complete(&ident, outcome), Ok(()));
        prop_assert_eq!(
            ledger.complete(&ident, other_outcome),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateCompleted);

        // At or after expiry, observe must classify as Expired even with cached outcome.
        prop_assert_eq!(
            ledger.observe(&ident, binding.expires_at),
            Classification::Expired
        );
    }

    #[test]
    fn dedup_ledger_detects_replay_cycle_and_capacity_limit(
        origin in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        mut binding_a in arb_binding(5_000, 50_000),
        mut binding_b in arb_binding(5_000, 50_000),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
    ) {
        prop_assume!(nonce_a != nonce_b);
        prop_assume!(binding_a.digest() != binding_b.digest());
        prop_assume!(local_peer != other_peer);
        binding_a.expires_at = 20_000;
        binding_b.expires_at = 20_000;
        let now = 10_000;

        let ident_a = RequestIdentity::new(origin, nonce_a, binding_a);
        let ident_replay = RequestIdentity::new(origin, nonce_a, binding_b.clone());
        let ident_b = RequestIdentity::new(origin, nonce_b, binding_b);

        let mut ledger = DedupLedger::new(1, 30);

        // Path containing local_peer must classify as Cycle without inserting into ledger.
        prop_assert_eq!(
            ledger.observe_with_path(&ident_a, &[other_peer, local_peer], &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // First clean observation fills capacity 1.
        prop_assert_eq!(
            ledger.observe_with_path(&ident_a, &[other_peer], &local_peer, now),
            Classification::New
        );

        // Same origin + nonce with a different binding is Replay.
        prop_assert_eq!(ledger.observe(&ident_replay, now), Classification::Replay);

        // Distinct live request when ledger is at capacity is LedgerFull.
        prop_assert_eq!(ledger.observe(&ident_b, now), Classification::LedgerFull);

        // Pruning past expires_at + grace clears the expired entry.
        let pruned = ledger.prune(20_000 + 30);
        prop_assert_eq!(pruned, 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_rejects_invalid_identity_on_observe_and_complete(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(2_000, 50_000),
        outcome in any::<[u8; 32]>(),
    ) {
        let mut ident = RequestIdentity::new(origin, nonce, binding);
        ident.id.0[31] ^= 0x80;
        let mut ledger = DedupLedger::new(4, 10);

        prop_assert_eq!(ledger.observe(&ident, 1_000), Classification::BindingConflict);
        prop_assert_eq!(
            ledger.complete(&ident, outcome),
            Err(DedupError::InvalidIdentity)
        );
    }
}
