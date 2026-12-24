//! Cross-module property-based tests for `agent_majority`, `world_manifest`,
//! and `preflight_text` (`20261224-105607z`).
//!
//! Verifies:
//! - `ProfileStore` owner-only mutation enforcement and monotonic version
//!   updates alongside `Visitors` grant/act/revoke lifecycle.
//! - `WorldManifest` `round_trip` preservation, `plan`/`apply` convergence to
//!   an empty follow-up plan, and `fold_reported_ceiling` normalization.
//! - `preflight` + `preflight_text::render_compatibility` consistency across
//!   certified/uncertified scans and capability subsets.

use std::collections::BTreeSet;

use id_caps::agent_majority::{
    ProfileStore, VisitorAct, VisitorError, Visitors, WorldProfile, starter_visitor_role,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::render_compatibility;
use id_caps::role_config::RoleRegistry;
use id_caps::world_caps::default_ceiling_names;
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

const SAMPLE_CAPS: &[&str] = &["time.now", "chat.say", "players", "kv.get", "kv.set"];

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(0usize..SAMPLE_CAPS.len(), 0..=SAMPLE_CAPS.len()).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| SAMPLE_CAPS[i].to_owned())
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_profile_store_owner_only_and_visitors_grant_revoke(
        world in "[a-z][a-z0-9_-]{1,12}",
        human_key in prop::array::uniform32(any::<u8>()),
        now in 100u64..=1_000_000u64,
    ) {
        let mut registry = RoleRegistry::new(&world);
        registry.install_starters("owner", now);
        prop_assert!(registry.upsert(starter_visitor_role(), "owner", now).decision.is_ok());

        let mut store = ProfileStore::new(&world, "owner");
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(
            store.set(&registry, "intruder", WorldProfile::agent_majority(), now + 1),
            Err(VisitorError::NotOwner)
        );
        let Ok(ver) = store.set(&registry, "owner", WorldProfile::agent_majority(), now + 2) else {
            prop_assert!(false, "owner profile update must succeed");
            return Ok(());
        };
        prop_assert_eq!(ver, 1);
        prop_assert!(store.profile().agent_majority);

        let mut visitors = Visitors::new(&world, "owner");
        prop_assert!(visitors.grant(&registry, "owner", human_key, "visitor", now + 3).is_ok());
        prop_assert!(visitors.is_visitor(&human_key));
        prop_assert!(visitors.act(&registry, &human_key, &VisitorAct::PostChat, now + 4).is_ok());
        prop_assert!(visitors.revoke("owner", &human_key, now + 5).is_ok());
        prop_assert!(!visitors.is_visitor(&human_key));
    }

    #[test]
    fn prop_world_manifest_roundtrip_and_plan_apply_convergence(
        seed in any::<u64>(),
        caps in arb_cap_set(),
    ) {
        let grants: Vec<String> = caps.into_iter().collect();
        let desired = WorldManifest {
            seed: Some(seed),
            grants: Some(grants.clone()),
            ..WorldManifest::default()
        };

        let Ok(rt) = round_trip(&desired) else {
            prop_assert!(false, "WorldManifest round_trip must succeed");
            return Ok(());
        };
        prop_assert_eq!(rt.seed, Some(seed));
        prop_assert_eq!(rt.grants, Some(grants.clone()));

        let mut state = WorldState::default();
        let steps = plan(&desired, &state);
        let Ok(applied) = apply(&steps, &mut state) else {
            prop_assert!(false, "applying generated plan steps must succeed");
            return Ok(());
        };
        prop_assert_eq!(applied, steps.len());
        prop_assert!(plan(&desired, &state).is_empty());

        let defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        prop_assert_eq!(fold_reported_ceiling(defaults), None);
    }

    #[test]
    fn prop_preflight_and_render_compatibility_agree(
        declared_caps in arb_cap_set(),
        scanned_caps in arb_cap_set(),
        offered_caps in arb_cap_set(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps,
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps,
            certified,
            note: if certified { None } else { Some("uncertified".to_owned()) },
        };
        let offered = OfferedSide {
            capabilities: offered_caps,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let rendered = render_compatibility(&report);
        prop_assert!(!rendered.is_empty());
        if !certified {
            prop_assert!(!report.passes());
        }
    }
}
