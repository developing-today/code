#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client`
//! (run `021623`, complementary invariants).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_key() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_opt_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn resubscribe_after_unsubscribe_appends_to_tail(
        k0 in arb_key(),
        k1 in arb_key(),
        k2 in arb_key(),
    ) {
        prop_assume!(k0 != k1 && k1 != k2 && k0 != k2);
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.subscribe(k0);
        cfg.subscribe(k1);
        cfg.subscribe(k2);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[k0, k1, k2]);

        cfg.unsubscribe(&k0);
        prop_assert!(!cfg.is_subscribed(&k0));
        prop_assert_eq!(cfg.subscription_count(), 2);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[k1, k2]);

        cfg.subscribe(k0);
        prop_assert!(cfg.is_subscribed(&k0));
        prop_assert_eq!(cfg.subscription_count(), 3);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[k1, k2, k0]);
    }

    #[test]
    fn hosted_with_curated_unsubscribed_equals_fresh_self_host(curated in arb_key()) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));

        cfg.unsubscribe(&curated);
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(!cfg.is_subscribed(&curated));
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::fresh_self_host());
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::default());
    }

    #[test]
    fn relay_and_facts_builder_toggles_are_idempotent_and_independent(
        keys in vec(arb_key(), 0..8),
        relay_seq in vec(any::<bool>(), 1..8),
        facts_seq in vec(any::<bool>(), 1..8),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }
        let expected_keys = base.subscribed_registries.clone();

        let mut cfg = base;
        let mut last_relay = false;
        for flag in &relay_seq {
            cfg = cfg.with_relay_required(*flag);
            last_relay = *flag;
        }
        let mut last_facts = false;
        for flag in &facts_seq {
            cfg = cfg.with_facts_required(*flag);
            last_facts = *flag;
        }

        // Re-applying final values is idempotent.
        let again = cfg
            .clone()
            .with_relay_required(last_relay)
            .with_facts_required(last_facts);
        prop_assert_eq!(&again, &cfg);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), expected_keys.as_slice());
        prop_assert_eq!(cfg.relay_required, last_relay);
        prop_assert_eq!(cfg.facts_required, last_facts);
        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(last_relay)
        );
        prop_assert_eq!(cfg.allows_direct_connections(), !last_relay);
        let expected_disclosure = if last_relay {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn unsubscribe_unknown_key_is_noop_and_preserves_order(
        keys in vec(arb_key(), 0..10),
        probe in arb_key(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assume!(!cfg.is_subscribed(&probe));
        let before = cfg.clone();

        cfg.unsubscribe(&probe);
        prop_assert_eq!(cfg, before);
    }

    #[test]
    fn clone_eq_debug_and_visibility_implications(
        keys in vec(arb_key(), 0..6),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        vis in arb_opt_visibility(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in &keys {
            cfg.subscribe(*key);
        }
        let cloned = cfg.clone();
        prop_assert_eq!(&cfg, &cloned);

        let dbg_text = format!("{cfg:?}");
        prop_assert!(dbg_text.contains("ClientDiscoveryConfig"));

        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);
        if listable {
            prop_assert!(pkarr);
        }
        if vis.is_none() {
            prop_assert!(!pkarr);
            prop_assert!(!listable);
        }
    }
}
