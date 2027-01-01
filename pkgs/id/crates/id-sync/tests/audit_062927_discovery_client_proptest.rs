//! Property-based audit tests for `id_sync::discovery_client`
//! (`Refs #10709`, `Refs #15646`, `Refs #18843`).
//!
//! Strictly additive integration suite verifying:
//! - `ClientDiscoveryConfig::{default, fresh_self_host, hosted_with_curated}` baseline invariants
//! - Stateful `subscribe`/`unsubscribe` reference-model equivalence (order preservation,
//!   idempotence, deduplication, `is_subscribed`, `is_invite_only`, `subscription_count`)
//! - Duplicate scrubbing resilience when `subscribed_registries` contains pre-existing duplicates
//! - Builder orthogonality (`with_relay_required`, `with_facts_required`) and commutativity
//! - Relay-required disclosure and `allows_direct_connections`/`direct_connections_allowed` parity
//! - Exhaustive `pkarr_publishable` / `registry_listable` visibility implication invariants

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy)]
enum SubOp {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn key_from_tag(tag: u8) -> [u8; 32] {
    [tag; 32]
}

fn arb_sub_op() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0u8..8).prop_map(SubOp::Subscribe),
        (0u8..8).prop_map(SubOp::Unsubscribe),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

#[test]
fn fresh_self_host_and_disclosure_baseline_invariants() {
    let fresh = ClientDiscoveryConfig::fresh_self_host();
    assert_eq!(fresh, ClientDiscoveryConfig::default());
    assert!(fresh.is_invite_only());
    assert_eq!(fresh.subscription_count(), 0);
    assert!(!fresh.relay_required);
    assert!(!fresh.facts_required);
    assert!(fresh.allows_direct_connections());
    assert_eq!(fresh.relay_disclosure(), None);

    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    let lower = RELAY_REQUIRED_DISCLOSURE.to_ascii_lowercase();
    assert!(lower.contains("relay"));
    assert!(lower.contains("ip"));
}

proptest! {
    #[test]
    fn hosted_with_curated_starts_with_single_subscription_and_default_flags(
        curated in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[curated]);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.is_subscribed(&other), other == curated);
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
    }

    #[test]
    fn stateful_subscribe_unsubscribe_matches_ordered_unique_model(
        ops in prop::collection::vec(arb_sub_op(), 0..64),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for op in ops {
            match op {
                SubOp::Subscribe(tag) => {
                    let key = key_from_tag(tag);
                    cfg.subscribe(key);
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                SubOp::Unsubscribe(tag) => {
                    let key = key_from_tag(tag);
                    cfg.unsubscribe(&key);
                    model.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model);
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());

            for probe_tag in 0u8..8 {
                let probe_key = key_from_tag(probe_tag);
                prop_assert_eq!(cfg.is_subscribed(&probe_key), model.contains(&probe_key));
            }
        }
    }

    #[test]
    fn subscribe_is_idempotent_and_preserves_original_position(
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..20),
        repeat_idx in any::<prop::sample::Index>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            cfg.subscribe(k);
        }
        let snapshot = cfg.subscribed_registries.clone();
        let chosen = *repeat_idx.get(&snapshot);
        cfg.subscribe(chosen);
        prop_assert_eq!(&cfg.subscribed_registries, &snapshot);
        prop_assert_eq!(cfg.subscription_count(), snapshot.len());
    }

    #[test]
    fn unsubscribe_scrubs_all_duplicates_from_directly_constructed_config(
        tags in prop::collection::vec(0u8..6, 0..32),
        target_tag in 0u8..6,
    ) {
        let raw_keys: Vec<[u8; 32]> = tags.iter().map(|&t| key_from_tag(t)).collect();
        let target = key_from_tag(target_tag);
        let mut cfg = ClientDiscoveryConfig {
            subscribed_registries: raw_keys.clone(),
            relay_required: false,
            facts_required: false,
        };

        let expected: Vec<[u8; 32]> = raw_keys.into_iter().filter(|k| k != &target).collect();
        cfg.unsubscribe(&target);

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());

        // Second unsubscribe is a no-op.
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
    }

    #[test]
    fn builder_flags_are_orthogonal_and_commutative(
        initial_keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..8),
        r1 in any::<bool>(),
        f1 in any::<bool>(),
        r2 in any::<bool>(),
        f2 in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for k in initial_keys {
            base.subscribe(k);
        }

        let order_rf = base
            .clone()
            .with_relay_required(r1)
            .with_facts_required(f1)
            .with_relay_required(r2)
            .with_facts_required(f2);

        let order_fr = base
            .clone()
            .with_facts_required(f1)
            .with_relay_required(r1)
            .with_facts_required(f2)
            .with_relay_required(r2);

        prop_assert_eq!(&order_rf, &order_fr);
        prop_assert_eq!(&order_rf.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(order_rf.relay_required, r2);
        prop_assert_eq!(order_rf.facts_required, f2);
        prop_assert_eq!(
            order_rf.allows_direct_connections(),
            direct_connections_allowed(r2)
        );
        prop_assert_eq!(order_rf.allows_direct_connections(), !r2);

        if r2 {
            prop_assert_eq!(order_rf.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(order_rf.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_predicates_satisfy_inclusion_and_privacy_invariants(
        vis in arb_visibility(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        // Private (None) is never publishable or listable.
        if vis.is_none() {
            prop_assert!(!pkarr);
            prop_assert!(!listed);
        }
        // Any registry-listable world must also be pkarr-publishable.
        if listed {
            prop_assert!(pkarr);
        }
        // Exact truth table check.
        match vis {
            None => {
                prop_assert!(!pkarr && !listed);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr && !listed);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr && listed);
            }
        }
    }
}
