//! Cross-module property tests for `used_caps` and `agent_majority`.
//!
//! Telemetry: model=Gemini (generic), run_utc=2026-12-25T08:01:48Z,
//! run_chicago=2026-12-25T02:01:48-06:00,
//! seed=Gemini|2026-12-25T08:01:48Z|2026-12-25T02:01:48-06:00.

use std::collections::BTreeSet;

use id_caps::agent_majority::{
    EVENT_PROFILE_SET, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, ProfileStore, VisitorAct,
    VisitorError, Visitors, WorldProfile, starter_visitor_role, visitor_summary,
};
use id_caps::role_config::RoleRegistry;
use id_caps::used_caps::UsedCaps;
use id_caps::work_surfaces::SurfaceId;
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn known_provider_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|m| m.name.to_owned())
        .collect()
}

fn arb_known_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let names = known_provider_names();
    prop::collection::btree_set(prop::sample::select(names), 0..=6)
}

proptest! {
    #[test]
    fn used_caps_sealing_roundtrip_and_pairing_invariants(
        used in arb_known_subset(),
        declared in arb_known_subset(),
        unreachable in arb_known_subset(),
        partial in any::<bool>(),
        subject in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let mut entry_points = BTreeSet::new();
        entry_points.insert("Main.main".to_owned());

        // Public constructor must always refuse certified = true (#25003).
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            unreachable.clone(),
        );
        prop_assert!(sealed.is_err());

        // Uncertified construction succeeds and strips used names from unreachable_refs.
        let Ok(record) = UsedCaps::new(
            used.clone(),
            false,
            entry_points.clone(),
            partial,
            unreachable.clone(),
        ) else {
            return Err(TestCaseError::fail("uncertified UsedCaps::new should succeed"));
        };
        prop_assert!(!record.certified());
        prop_assert_eq!(record.partial(), partial);
        prop_assert_eq!(record.used(), &used);
        prop_assert!(!record.is_certified_pure());
        for u in record.unreachable_refs() {
            prop_assert!(!record.used().contains(u));
        }

        // JSON record persistence round-trip.
        let wire = record.to_record_string(&subject);
        let Ok((parsed_subject, parsed_record)) = UsedCaps::parse_record(&wire) else {
            return Err(TestCaseError::fail("parse_record should round-trip to_record_string"));
        };
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed_record, record.clone());

        // Purity partition disjointness and completeness.
        let partition = record.partition_by_purity();
        prop_assert!(!partition.certified_pure);
        for pure_name in &partition.used_pure {
            prop_assert!(!partition.used_impure.contains(pure_name));
            prop_assert!(record.used().contains(pure_name));
        }
        prop_assert_eq!(
            partition.used_pure.len() + partition.used_impure.len(),
            record.used().len()
        );

        // Pairing against declared surface: uncertified records never claim over_declared.
        let pairing = record.pair_with_declared(&declared);
        prop_assert_eq!(pairing.partial, partial);
        prop_assert!(!pairing.unknown_use);
        prop_assert!(pairing.over_declared.is_none());
        let expected_under: BTreeSet<String> = used
            .iter()
            .filter(|n| n.as_str() != UNKNOWN_CAP_USAGE_KEY && !declared.contains(*n))
            .cloned()
            .collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
    }

    #[test]
    fn agent_majority_profile_and_visitor_lifecycle_invariants(
        key in prop::array::uniform32(any::<u8>()),
        ts in 100u64..100_000,
        toggle_agent_majority in any::<bool>(),
    ) {
        let mut registry = RoleRegistry::new("studio");
        registry.install_starters("owner", ts);
        prop_assert!(
            registry
                .upsert(starter_visitor_role(), "owner", ts)
                .decision
                .is_ok()
        );

        // ProfileStore enforces owner-only updates and monotonic versioning.
        let mut store = ProfileStore::new("studio", "owner");
        prop_assert_eq!(store.version(), 0);
        let intruder_err = store.set(&registry, "intruder", WorldProfile::agent_majority(), ts + 1);
        prop_assert_eq!(intruder_err, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.version(), 0);

        let target_profile = if toggle_agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };
        let Ok(ver) = store.set(&registry, "owner", target_profile, ts + 2) else {
            return Err(TestCaseError::fail("owner profile update should succeed"));
        };
        prop_assert_eq!(ver, 1);
        prop_assert_eq!(store.profile().agent_majority, toggle_agent_majority);
        prop_assert_eq!(store.events().len(), 2);
        prop_assert_eq!(store.events()[0].kind.as_str(), EVENT_PROFILE_SET);

        // Visitor grant -> act -> arrive -> depart -> revoke lifecycle.
        let mut visitors = Visitors::new("studio", "owner");
        let non_owner_grant = visitors.grant(&registry, "intruder", key, "visitor", ts + 3);
        prop_assert_eq!(non_owner_grant, Err(VisitorError::NotOwner));

        let Ok(()) = visitors.grant(&registry, "owner", key, "visitor", ts + 4) else {
            return Err(TestCaseError::fail("owner grant should succeed"));
        };
        prop_assert!(visitors.is_visitor(&key));
        prop_assert_eq!(visitors.grants().len(), 1);

        // Duplicate grant is refused.
        prop_assert_eq!(
            visitors.grant(&registry, "owner", key, "visitor", ts + 5),
            Err(VisitorError::AlreadyGranted)
        );

        // Override is never a visitor act.
        let override_act = VisitorAct::Override {
            board: "tasks".to_owned(),
            item: 1,
        };
        prop_assert_eq!(override_act.needed_scope(), None);
        prop_assert_eq!(
            visitors.act(&registry, &key, &override_act, ts + 6),
            Err(VisitorError::OwnerOnly)
        );

        // Observe needs JOIN and succeeds for starter visitor role.
        let observe_act = VisitorAct::Observe {
            surface: SurfaceId::Document("notes".to_owned()),
        };
        prop_assert_eq!(observe_act.needed_scope(), Some(WorldScopes::JOIN));
        prop_assert!(visitors.act(&registry, &key, &observe_act, ts + 7).is_ok());

        // Empty audit yields quiet visitor summary.
        let summary = visitor_summary(&[], None, ts + 8);
        prop_assert!(summary.is_quiet());

        visitors.depart(&key, ts + 9);
        prop_assert_eq!(visitors.last_seen(&key), Some(ts + 9));

        prop_assert!(visitors.revoke("owner", &key, ts + 10).is_ok());
        prop_assert!(!visitors.is_visitor(&key));
        prop_assert!(visitors.events().iter().any(|e| e.kind == EVENT_VISITOR_GRANT));
        prop_assert!(visitors.events().iter().any(|e| e.kind == EVENT_VISITOR_REVOKE));
    }
}
