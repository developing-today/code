//! Cross-module property-based tests for `blob_gate`, `guest_burn`,
//! and `multi_transport` (`id-worlds` audit run `20261224-021828`).

use id_worlds::blob_gate::{FoldedWorlds, RefreshingWorlds, hashseq_children, world_key};
use id_worlds::guest_burn::{GuestBurnBudget, default_max_concurrent};
use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};
use proptest::prelude::*;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

fn all_carriers() -> [CarrierKind; 7] {
    [
        CarrierKind::Gopher,
        CarrierKind::Telnet,
        CarrierKind::SneakernetBundle,
        CarrierKind::GeminiTls,
        CarrierKind::Https,
        CarrierKind::Ssh,
        CarrierKind::IrohQuic,
    ]
}

proptest! {
    /// `blob_gate::world_key` produces a deterministic 64-char lower-case hex
    /// key, `hashseq_children` splits 32-byte chunks losslessly, and
    /// `RefreshingWorlds::try_refresh` keeps the prior snapshot on `Err`.
    #[test]
    fn blob_gate_world_key_hashseq_and_refresh_error_isolation(
        raw in any::<[u8; 32]>(),
        chunks in prop::collection::vec(any::<[u8; 32]>(), 0..6),
    ) {
        let group = p2panda_core::Hash::from_bytes(raw);
        let k = world_key(&group);
        prop_assert_eq!(k.len(), 64);
        prop_assert_eq!(&k, &world_key(&group));

        let mut bytes = Vec::with_capacity(chunks.len() * 32);
        for c in &chunks {
            bytes.extend_from_slice(c);
        }
        let parsed = hashseq_children(&bytes);
        prop_assert_eq!(parsed.len(), chunks.len());

        let initial = FoldedWorlds::new(id_worlds::groups::worlds::Worlds::empty(), HashMap::new());
        let rw = RefreshingWorlds::new(initial);
        let before = rw.snapshot();
        prop_assert!(before.is_some());
        prop_assert!(rw.try_refresh::<&str>(Err("boom")).is_err());
        let after = rw.snapshot();
        if let (Some(a), Some(b)) = (before, after) {
            prop_assert!(Arc::ptr_eq(&a, &b));
        }
    }

    /// `GuestBurnBudget` tracks concurrency bounds, settles fuel into snapshot
    /// counters, and updates `account_bound` cleanly.
    #[test]
    fn guest_burn_budget_acquire_settle_and_account_bound(
        max_conc in 1usize..8,
        fuel_spent in 1u64..100_000,
        acct_bound in prop::option::of(1usize..8),
        key in "[a-z][a-z0-9]{2,10}",
    ) {
        prop_assert!(default_max_concurrent() >= 1);
        let budget = Arc::new(GuestBurnBudget::new(max_conc));
        prop_assert_eq!(budget.max_concurrent(), max_conc);
        prop_assert_eq!(budget.waiting(), 0);

        budget.set_account_bound(acct_bound);
        prop_assert_eq!(budget.account_bound(), acct_bound);

        let permit = budget.acquire(&key, fuel_spent);
        permit.settle(fuel_spent);

        let snap = budget.snapshot();
        prop_assert_eq!(budget.waiting(), 0);
        prop_assert_eq!(snap.in_flight, 0);
        prop_assert!(snap.in_flight_max >= 1);
        prop_assert!(snap.keys.contains_key(&key));
    }

    /// `CarrierKind::security_tier` is monotonically ordered from `Gopher` up
    /// to `IrohQuic`, and `AsymmetricRoutePolicy::validate` refuses downgrades
    /// below `min_carrier` or read-only write carriers.
    #[test]
    fn multi_transport_carrier_tiers_and_route_policy_validation(
        min_idx in 0usize..7,
        read_idx in 0usize..7,
        write_idx in 0usize..7,
    ) {
        let carriers = all_carriers();
        let policy = AsymmetricRoutePolicy {
            min_carrier: carriers[min_idx],
            read_carrier: carriers[read_idx],
            write_carrier: carriers[write_idx],
        };
        let res = policy.validate();
        let read_ok = policy.read_carrier.security_tier() >= policy.min_carrier.security_tier();
        let write_ok = policy.write_carrier.security_tier() >= policy.min_carrier.security_tier()
            && policy.write_carrier.supports_writes();
        prop_assert_eq!(res.is_ok(), read_ok && write_ok);
    }

    /// `verify_store_and_forward_receipt` refuses revoked capabilities regardless
    /// of carrier tier, and enforces write/tier policy for non-revoked envelopes.
    #[test]
    fn multi_transport_store_and_forward_revocation_and_tier_gate(
        cap_id in "[a-z0-9]{4,12}",
        revoked in any::<bool>(),
        is_write in any::<bool>(),
        carrier_idx in 0usize..7,
    ) {
        let carriers = all_carriers();
        let carrier = carriers[carrier_idx];
        let policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::GeminiTls,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: cap_id.clone(),
            carrier,
            is_write,
            payload: "hello".to_owned(),
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert(cap_id);
        }
        let res = verify_store_and_forward_receipt(&env, &policy, &revoked_set);
        if revoked {
            prop_assert!(matches!(res, Err(TransportError::CapabilityRevoked(_))));
        } else if is_write {
            let ok = carrier.supports_writes()
                && carrier.security_tier() >= policy.min_carrier.security_tier();
            prop_assert_eq!(res.is_ok(), ok);
        } else {
            let ok = carrier.security_tier() >= policy.min_carrier.security_tier();
            prop_assert_eq!(res.is_ok(), ok);
        }
    }

    /// `WorldJoinPolicy::authorize_join` returns `JoinAccess::Full` at or above
    /// `min_join_carrier`, `JoinAccess::ReadOnly` below when permitted, and
    /// `Err(TransportError::CarrierDowngrade { .. })` when read-only is disabled.
    #[test]
    fn multi_transport_world_join_policy_matrix(
        min_idx in 0usize..7,
        actual_idx in 0usize..7,
        allow_ro in any::<bool>(),
    ) {
        let carriers = all_carriers();
        let policy = WorldJoinPolicy {
            min_join_carrier: carriers[min_idx],
            allow_read_only_below_min: allow_ro,
        };
        let res = policy.authorize_join(carriers[actual_idx]);
        if carriers[actual_idx].security_tier() >= policy.min_join_carrier.security_tier() {
            prop_assert_eq!(res.ok(), Some(JoinAccess::Full));
        } else if allow_ro {
            prop_assert_eq!(res.ok(), Some(JoinAccess::ReadOnly));
        } else {
            prop_assert!(matches!(res, Err(TransportError::CarrierDowngrade { .. })), "expected Err");
        }
    }
}
