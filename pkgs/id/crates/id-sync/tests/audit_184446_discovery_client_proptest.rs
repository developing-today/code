#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based integration tests for [`id_sync::discovery_client`].
//!
//! Claim seed `41152033b8956aaf` (`id-sync-audit-184446-discovery-client-v1`),
//! finalized in Run 90 (`e6703acaf1d0a862`).
//! Refs #4406, Refs #20785, Refs #10709.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum RegistryOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
    SetRelayRequired(bool),
    SetFactsRequired(bool),
}

fn small_key_strategy() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12u8).prop_map(|b| [b; 32])
}

fn op_strategy() -> impl Strategy<Value = RegistryOp> {
    prop_oneof![
        small_key_strategy().prop_map(RegistryOp::Subscribe),
        small_key_strategy().prop_map(RegistryOp::Unsubscribe),
        any::<bool>().prop_map(RegistryOp::SetRelayRequired),
        any::<bool>().prop_map(RegistryOp::SetFactsRequired),
    ]
}

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn subscription_state_machine_matches_deduped_insertion_order(
        curated in prop::option::of(small_key_strategy()),
        ops in prop::collection::vec(op_strategy(), 0..64),
    ) {
        let mut cfg = match curated {
            Some(k) => ClientDiscoveryConfig::hosted_with_curated(k),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model_keys: Vec<[u8; 32]> = curated.into_iter().collect();
        let mut model_relay = false;
        let mut model_facts = false;

        for op in ops {
            match op {
                RegistryOp::Subscribe(k) => {
                    cfg.subscribe(k);
                    if !model_keys.contains(&k) {
                        model_keys.push(k);
                    }
                }
                RegistryOp::Unsubscribe(k) => {
                    cfg.unsubscribe(&k);
                    model_keys.retain(|x| x != &k);
                }
                RegistryOp::SetRelayRequired(v) => {
                    cfg = cfg.with_relay_required(v);
                    model_relay = v;
                }
                RegistryOp::SetFactsRequired(v) => {
                    cfg = cfg.with_facts_required(v);
                    model_facts = v;
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model_keys);
            prop_assert_eq!(cfg.subscription_count(), model_keys.len());
            prop_assert_eq!(cfg.is_invite_only(), model_keys.is_empty());
            prop_assert_eq!(cfg.relay_required, model_relay);
            prop_assert_eq!(cfg.facts_required, model_facts);
            prop_assert_eq!(cfg.allows_direct_connections(), !model_relay);
            prop_assert_eq!(
                cfg.allows_direct_connections(),
                direct_connections_allowed(cfg.relay_required),
            );
            prop_assert_eq!(
                cfg.relay_disclosure(),
                if model_relay { Some(RELAY_REQUIRED_DISCLOSURE) } else { None },
            );

            for probe in 0u8..12u8 {
                let key = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&key), model_keys.contains(&key));
            }
        }
    }

    #[test]
    fn subscribe_and_unsubscribe_are_idempotent(
        keys in prop::collection::vec(small_key_strategy(), 0..24),
        target in small_key_strategy(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for k in keys {
            cfg.subscribe(k);
        }

        cfg.subscribe(target);
        let after_first_sub = cfg.clone();
        cfg.subscribe(target);
        prop_assert_eq!(&cfg, &after_first_sub);
        prop_assert!(cfg.is_subscribed(&target));

        cfg.unsubscribe(&target);
        let after_first_unsub = cfg.clone();
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg, &after_first_unsub);
        prop_assert!(!cfg.is_subscribed(&target));
    }

    #[test]
    fn visibility_hierarchy_and_relay_disclosure_invariants(
        vis in visibility_strategy(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        if listed {
            prop_assert!(pkarr);
        }
        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listed);
            }
        }

        let cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        prop_assert_eq!(cfg.allows_direct_connections(), direct_connections_allowed(relay_required));
        prop_assert_eq!(cfg.relay_disclosure().is_some(), relay_required);
        if let Some(msg) = cfg.relay_disclosure() {
            prop_assert_eq!(msg, RELAY_REQUIRED_DISCLOSURE);
            prop_assert!(!msg.is_empty());
        }
    }
}
