#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::world_manifest` (Run 38, 20261223-184845z).

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::world_caps::{
    MAX_NAME_BYTES, MAX_PENDING_SCHEDULES, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names,
};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

fn arb_hex_hash() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select(vec![
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
        ]),
        1..=MAX_NAME_BYTES,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_schedule_id() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select(vec!['a', 'b', 'c', 'd', 'e', '0', '1', '_', '-']),
        1..=16,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn validate_accepts_valid_hex_hash_and_rejects_mutual_exclusion(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
    ) {
        let valid = WorldManifest {
            module_hash: Some(hash.clone()),
            seed: Some(seed),
            ..WorldManifest::default()
        };
        prop_assert!(valid.validate().is_ok());

        let both = WorldManifest {
            module_hash: Some(hash),
            module_source: Some(PathBuf::from("app.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());
    }

    #[test]
    fn validate_rejects_empty_oversized_or_non_hex_module_hash(
        bad_len in (MAX_NAME_BYTES + 1)..=(MAX_NAME_BYTES + 16),
        bad_char in prop::sample::select(vec!['g', 'z', 'G', '-', '_', ' ']),
    ) {
        let empty = WorldManifest {
            module_hash: Some(String::new()),
            ..WorldManifest::default()
        };
        prop_assert!(empty.validate().is_err());

        let oversized = WorldManifest {
            module_hash: Some("a".repeat(bad_len)),
            ..WorldManifest::default()
        };
        prop_assert!(oversized.validate().is_err());

        let non_hex = WorldManifest {
            module_hash: Some(format!("ab{bad_char}cd")),
            ..WorldManifest::default()
        };
        prop_assert!(non_hex.validate().is_err());
    }

    #[test]
    fn validate_rejects_zero_fire_time_and_excess_schedule_count(
        id in arb_schedule_id(),
    ) {
        let mut zero_map = BTreeMap::new();
        zero_map.insert(id, 0);
        let zero_manifest = WorldManifest {
            schedules: Some(zero_map),
            ..WorldManifest::default()
        };
        prop_assert!(zero_manifest.validate().is_err());

        let mut too_many = BTreeMap::new();
        for i in 0..=MAX_PENDING_SCHEDULES {
            too_many.insert(format!("sched_{i}"), 1_000 + i as u64);
        }
        let excess_manifest = WorldManifest {
            schedules: Some(too_many),
            ..WorldManifest::default()
        };
        prop_assert!(excess_manifest.validate().is_err());
    }

    #[test]
    fn toml_round_trip_and_plan_apply_converge(
        hash in arb_hex_hash(),
        seed in 0u64..1_000_000u64,
        sched_entries in proptest::collection::btree_map(arb_schedule_id(), 1u64..1_000_000u64, 0..6),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hash),
            seed: Some(seed),
            grants: Some(Vec::new()),
            ceiling: Some(Vec::new()),
            schedules: Some(sched_entries),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        // TOML round-trip is lossless.
        let Ok(rt) = round_trip(&manifest) else {
            return Err(TestCaseError::fail("round_trip failed for valid manifest"));
        };
        prop_assert_eq!(&rt, &manifest);

        // Planning against default state and applying converges to an empty plan.
        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        prop_assert!(!diff(&manifest, &state).is_empty());

        let Ok(applied) = apply(&steps, &mut state) else {
            return Err(TestCaseError::fail("apply failed for planned steps"));
        };
        prop_assert_eq!(applied, steps.len());
        prop_assert!(plan(&manifest, &state).is_empty());
    }

    #[test]
    fn fold_reported_ceiling_collapses_default_set_only(
        reverse in any::<bool>(),
    ) {
        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        if reverse {
            defaults.reverse();
        }
        prop_assert_eq!(fold_reported_ceiling(defaults), None);
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    }

    #[test]
    fn schedule_horizon_enforces_exact_upper_bound(
        now_ms in 1u64..10_000_000u64,
        extra in 1u64..10_000_000u64,
    ) {
        let at_limit = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
        let ok_steps = vec![ApplyStep::ScheduleAt {
            id: "ok".to_owned(),
            at_ms: at_limit,
        }];
        prop_assert!(check_schedule_horizon(&ok_steps, now_ms).is_ok());

        let over_limit = at_limit.saturating_add(extra);
        if over_limit > at_limit {
            let bad_steps = vec![ApplyStep::ScheduleAt {
                id: "too_far".to_owned(),
                at_ms: over_limit,
            }];
            prop_assert!(check_schedule_horizon(&bad_steps, now_ms).is_err());
        }
    }

    #[test]
    fn apply_is_atomic_when_later_step_fails(
        seed in 1u64..10_000u64,
    ) {
        let mut state = WorldState::default();
        let snapshot = state.clone();
        // A non-hex module hash is the failing later step (installing
        // with neither hash nor source now succeeds, setting the seed).
        let steps = vec![
            ApplyStep::SetGrants { grants: Vec::new() },
            ApplyStep::InstallModule {
                hash: Some("not-a-hex-hash".to_owned()),
                source: None,
                seed,
            },
        ];
        prop_assert!(apply(&steps, &mut state).is_err());
        prop_assert_eq!(state, snapshot);
    }
}
