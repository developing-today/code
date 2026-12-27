//! Cross-module property-based tests for `world_manifest` and `cap_class`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:00:49Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:00:49-06:00
//! - Randomization seed: Gemini|2026-12-27T13:00:49Z|2026-12-27T07:00:49-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

fn catalog_cap_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn cap_subset_strategy() -> impl Strategy<Value = Vec<String>> {
    let names = catalog_cap_names();
    let len = names.len();
    prop::collection::btree_set(0usize..len, 0..=8)
        .prop_map(move |indices| indices.into_iter().map(|i| names[i].clone()).collect())
}

proptest! {
    #[test]
    fn manifest_plan_apply_converges_and_round_trips(
        grants in cap_subset_strategy(),
        ceiling in cap_subset_strategy(),
        seed in any::<u64>(),
        sched_offset in 1u64..=100_000u64,
    ) {
        let mut schedules = BTreeMap::new();
        schedules.insert("tick".to_owned(), 1_700_000_000_000u64.saturating_add(sched_offset));

        let manifest = WorldManifest {
            module_hash: Some("abcdef0123456789".to_owned()),
            seed: Some(seed),
            grants: Some(grants.clone()),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());
        let rt = round_trip(&manifest).unwrap();
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        let applied = apply(&steps, &mut state).unwrap();
        prop_assert_eq!(applied, steps.len());

        let second_plan = plan(&manifest, &state);
        prop_assert!(second_plan.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");

        // Cross-module invariant: every granted catalog cap resolves to a known CapClass.
        for name in &grants {
            let resolved = PROVIDER_REGISTRY.class_for_name(name);
            prop_assert!(is_known_cap_class(resolved.id));
            prop_assert_eq!(resolved.disclosing(), resolved.message.is_some());
        }
    }

    #[test]
    fn cap_class_resolution_fails_closed_for_unknown_ids(
        raw in "[a-z0-9._-]{1,24}",
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 1);
        let known = is_known_cap_class(&raw);
        let resolved = resolve_cap_class(&raw);
        if known {
            prop_assert_eq!(cap_class(&raw), Some(resolved));
            prop_assert_eq!(resolved.id, raw.as_str());
        } else {
            prop_assert_eq!(cap_class(&raw), None);
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert!(resolved.is_unknown());
            prop_assert!(resolved.disclosing());
        }

        // Unregistered provider names also fail closed to UNKNOWN_CAP_CLASS.
        let unknown_provider = format!("unregistered.cap.{raw}");
        let via_registry = PROVIDER_REGISTRY.class_for_name(&unknown_provider);
        prop_assert_eq!(via_registry, &UNKNOWN_CAP_CLASS);
        prop_assert!(via_registry.is_unknown());
    }

    #[test]
    fn fold_reported_ceiling_preserves_empty_and_non_default_subsets(
        subset in cap_subset_strategy(),
    ) {
        // Empty reported ceiling must never fold to None (default ceiling).
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));

        let folded = fold_reported_ceiling(subset.clone());
        if let Some(kept) = folded {
            let kept_set: BTreeSet<String> = kept.into_iter().collect();
            let orig_set: BTreeSet<String> = subset.into_iter().collect();
            prop_assert_eq!(kept_set, orig_set);
        }
    }

    #[test]
    fn check_schedule_horizon_accepts_near_and_rejects_far_future(
        now_ms in 1_000_000u64..=10_000_000_000u64,
        near_delta in 0u64..=86_400_000u64,
    ) {
        let near_step = ApplyStep::ScheduleAt {
            id: "near".to_owned(),
            at_ms: now_ms.saturating_add(near_delta),
        };
        prop_assert_eq!(near_step.kind(), "schedule_at");
        prop_assert!(check_schedule_horizon(&[near_step], now_ms).is_ok());

        let far_step = ApplyStep::ScheduleAt {
            id: "far".to_owned(),
            at_ms: u64::MAX,
        };
        prop_assert!(check_schedule_horizon(&[far_step], now_ms).is_err());
    }

    #[test]
    fn cap_classes_table_has_unique_ids_and_single_messageless_slot(_unit in Just(())) {
        let mut seen = BTreeSet::new();
        for class in CAP_CLASSES {
            prop_assert!(seen.insert(class.id));
            if class.is_none() {
                prop_assert_eq!(class.id, CLASS_NONE);
                prop_assert!(!class.disclosing());
                prop_assert!(!class.is_unknown());
            } else {
                prop_assert!(class.disclosing());
            }
            if class.is_unknown() {
                prop_assert_eq!(class.id, CLASS_UNKNOWN);
            }
        }
        prop_assert!(seen.contains(CLASS_NONE));
        prop_assert!(seen.contains(CLASS_UNKNOWN));
    }
}
