#![forbid(unsafe_code)]

//! Cross-module integration property tests for [`id_sync::discovery_client`].
//!
//! Supplements the inline `subscribe`/`unsubscribe` ordered-set tests with
//! property coverage for constructor defaults, `ClientDiscoveryConfig` builder
//! orthogonality/commutativity (`with_relay_required`, `with_facts_required`),
//! query helpers (`is_invite_only`, `subscription_count`,
//! `allows_direct_connections`, `relay_disclosure`), and `Visibility` policy
//! monotonicity (Refs #10709).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum SubOp {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn sub_op_strategy() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0u8..12).prop_map(SubOp::Subscribe),
        (0u8..12).prop_map(SubOp::Unsubscribe),
    ]
}

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `fresh_self_host` matches `Default` with zero subscriptions and direct
    /// connections allowed, while `hosted_with_curated` starts subscribed only
    /// to the provided curated key.
    #[test]
    fn constructor_defaults_and_curated_invariants(
        curated in key_strategy(),
        other in key_strategy(),
    ) {
        let self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&self_host, &ClientDiscoveryConfig::default());
        prop_assert!(self_host.is_invite_only());
        prop_assert_eq!(self_host.subscription_count(), 0);
        prop_assert!(!self_host.is_subscribed(&curated));
        prop_assert!(self_host.allows_direct_connections());
        prop_assert!(!self_host.relay_required);
        prop_assert!(!self_host.facts_required);
        prop_assert_eq!(self_host.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert_eq!(hosted.subscribed_registries.as_slice(), &[curated]);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert!(!hosted.relay_required);
        prop_assert!(!hosted.facts_required);
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    /// `with_relay_required` and `with_facts_required` are orthogonal to each
    /// other and to `subscribed_registries`, idempotent, and commutative.
    #[test]
    fn policy_builders_are_orthogonal_idempotent_and_commutative(
        initial_keys in prop::collection::vec(0u8..12, 0..=8),
        init_relay in any::<bool>(),
        init_facts in any::<bool>(),
        relay_next in any::<bool>(),
        facts_next in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(init_relay)
            .with_facts_required(init_facts);
        for b in initial_keys {
            base.subscribe([b; 32]);
        }

        let after_relay = base.clone().with_relay_required(relay_next);
        prop_assert_eq!(after_relay.relay_required, relay_next);
        prop_assert_eq!(after_relay.facts_required, base.facts_required);
        prop_assert_eq!(&after_relay.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(
            after_relay.clone().with_relay_required(relay_next),
            after_relay,
        );

        let after_facts = base.clone().with_facts_required(facts_next);
        prop_assert_eq!(after_facts.facts_required, facts_next);
        prop_assert_eq!(after_facts.relay_required, base.relay_required);
        prop_assert_eq!(&after_facts.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(
            after_facts.clone().with_facts_required(facts_next),
            after_facts,
        );

        let relay_then_facts = base
            .clone()
            .with_relay_required(relay_next)
            .with_facts_required(facts_next);
        let facts_then_relay = base
            .with_facts_required(facts_next)
            .with_relay_required(relay_next);
        prop_assert_eq!(relay_then_facts, facts_then_relay);
    }

    /// `allows_direct_connections`, `direct_connections_allowed`, and
    /// `relay_disclosure` stay strictly synchronized with `relay_required`
    /// regardless of subscriptions or `facts_required`.
    #[test]
    fn relay_policy_helpers_and_disclosure_stay_consistent(
        curated in prop::option::of(key_strategy()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let cfg = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay_required),
        );
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);

        if relay_required {
            prop_assert_eq!(cfg.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
            prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
            prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));
        } else {
            prop_assert_eq!(cfg.relay_disclosure(), None);
        }
    }

    /// `is_invite_only` and `subscription_count` track arbitrary
    /// subscribe/unsubscribe sequences without perturbing policy flags, and
    /// clearing all tracked keys restores invite-only mode.
    #[test]
    fn invite_only_and_subscription_count_track_mutations(
        initial_curated in prop::option::of(0u8..12),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        ops in prop::collection::vec(sub_op_strategy(), 0..=48),
    ) {
        let mut cfg = match initial_curated {
            Some(b) => ClientDiscoveryConfig::hosted_with_curated([b; 32]),
            None => ClientDiscoveryConfig::fresh_self_host(),
        }
        .with_relay_required(relay_required)
        .with_facts_required(facts_required);

        for op in ops {
            match op {
                SubOp::Subscribe(b) => cfg.subscribe([b; 32]),
                SubOp::Unsubscribe(b) => cfg.unsubscribe(&[b; 32]),
            }

            prop_assert_eq!(cfg.subscription_count(), cfg.subscribed_registries.len());
            prop_assert_eq!(cfg.is_invite_only(), cfg.subscription_count() == 0);
            prop_assert_eq!(cfg.is_invite_only(), cfg.subscribed_registries.is_empty());
            prop_assert_eq!(cfg.relay_required, relay_required);
            prop_assert_eq!(cfg.facts_required, facts_required);
        }

        let remaining = cfg.subscribed_registries.clone();
        for key in &remaining {
            cfg.unsubscribe(key);
        }
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
    }

    /// Visibility discovery rules are monotonic: registry-listable implies
    /// pkarr-publishable, private (`None`) is undiscoverable, and `Unlisted`
    /// is pkarr-only.
    #[test]
    fn visibility_policy_monotonicity_and_exhaustiveness(vis in visibility_strategy()) {
        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        if listable {
            prop_assert!(pkarr);
        }
        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listable);
            }
        }
    }
}
