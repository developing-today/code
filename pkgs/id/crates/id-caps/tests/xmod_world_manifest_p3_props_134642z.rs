//! Pass-3 property-based tests for `id_caps::world_manifest`.
//!
//! Covers full-width `u64` TOML round-trips, `plan`/`apply` idempotent
//! convergence to `"no drift"`, atomic rollback on late-step failure in
//! `apply`, `fold_reported_ceiling` set equivalence for default vs custom
//! ceilings, exact `check_schedule_horizon` boundaries with saturation,
//! unknown top-level and `[profile]` key rejection in `parse`, and
//! `WorldManifest::validate` fail-closed invariants.
//!
//! Refs #10049, Refs #10050, Refs #6302.

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::role_config::ROLE_CONFIG_SCHEMA_VERSION;
use id_caps::world_caps::{MAX_NAME_BYTES, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, RoleConfigSection, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{1,64}"
}

fn arb_schedule_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_schedules() -> impl Strategy<Value = BTreeMap<String, u64>> {
    prop::collection::btree_map(arb_schedule_id(), 1_u64..=u64::MAX, 0..=5)
}

fn arb_default_subset() -> impl Strategy<Value = Vec<String>> {
    let defaults: Vec<String> = default_ceiling_names().into_iter().collect();
    prop::sample::subsequence(defaults, 0..=3)
}

proptest! {
    #[test]
    fn prop_round_trip_preserves_valid_manifest_with_full_u64_seed_and_schedules(
        hash in arb_hex_hash(),
        seed in prop_oneof![
            Just(0_u64),
            Just(u64::MAX),
            Just(1_u64 << 63),
            any::<u64>(),
        ],
        grants in arb_default_subset(),
        ceiling in arb_default_subset(),
        schedules in arb_schedules(),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hash),
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let Ok(rt) = round_trip(&manifest) else {
            return Err(TestCaseError::fail("round_trip must succeed for valid manifest"));
        };
        prop_assert_eq!(rt, manifest);
    }

    #[test]
    fn prop_plan_apply_converges_idempotently_to_no_drift(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        grants in arb_default_subset(),
        ceiling in arb_default_subset(),
        schedules in arb_schedules(),
        initial_schedules in arb_schedules(),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hash),
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };
        let mut state = WorldState {
            schedules: initial_schedules,
            ..WorldState::default()
        };

        let steps = plan(&manifest, &state);
        prop_assert!(apply(&steps, &mut state).is_ok());

        let after_steps = plan(&manifest, &state);
        prop_assert!(after_steps.is_empty());
        prop_assert_eq!(diff(&manifest, &state).as_str(), "no drift");
    }

    #[test]
    fn prop_apply_is_atomic_on_late_step_failure(
        good_hash in arb_hex_hash(),
        seed in any::<u64>(),
        grants in arb_default_subset(),
        bad_kind in 0_u8..2_u8,
    ) {
        let mut state = WorldState::default();
        let snapshot = state.clone();

        let bad_step = if bad_kind == 0 {
            ApplyStep::ScheduleAt {
                id: String::from("zero-fire"),
                at_ms: 0,
            }
        } else {
            ApplyStep::InstallModule {
                hash: Some(String::from("not-hex-zzzz")),
                source: None,
                seed: 1,
            }
        };

        let steps = vec![
            ApplyStep::InstallModule {
                hash: Some(good_hash),
                source: None,
                seed,
            },
            ApplyStep::SetGrants { grants },
            bad_step,
        ];

        prop_assert!(apply(&steps, &mut state).is_err());
        prop_assert_eq!(state, snapshot);
    }

    #[test]
    fn prop_fold_reported_ceiling_converges_default_set_and_preserves_custom(
        rotate_by in 0_usize..32_usize,
    ) {
        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        if !defaults.is_empty() {
            let shift = rotate_by % defaults.len();
            defaults.rotate_left(shift);
        }
        prop_assert_eq!(fold_reported_ceiling(defaults.clone()), None);

        // Pinning the exact default ceiling against a `None` live ceiling produces zero drift.
        let manifest = WorldManifest {
            ceiling: Some(defaults),
            ..WorldManifest::default()
        };
        let state = WorldState::default();
        prop_assert!(plan(&manifest, &state).is_empty());
        prop_assert_eq!(diff(&manifest, &state).as_str(), "no drift");

        // An empty custom ceiling does not fold to None.
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    }

    #[test]
    fn prop_check_schedule_horizon_exact_boundary_and_saturation(
        now_ms in any::<u64>(),
        frac in 0_u64..=100_u64,
    ) {
        let delta = (MAX_SCHEDULE_HORIZON_MS / 100) * frac;
        let in_bounds = vec![ApplyStep::ScheduleAt {
            id: String::from("ok"),
            at_ms: now_ms.saturating_add(delta),
        }];
        prop_assert!(check_schedule_horizon(&in_bounds, now_ms).is_ok());

        let exact_limit = vec![ApplyStep::ScheduleAt {
            id: String::from("edge"),
            at_ms: now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS),
        }];
        prop_assert!(check_schedule_horizon(&exact_limit, now_ms).is_ok());

        if let Some(past_limit) = now_ms
            .checked_add(MAX_SCHEDULE_HORIZON_MS)
            .and_then(|h| h.checked_add(1))
        {
            let too_far = vec![ApplyStep::ScheduleAt {
                id: String::from("far"),
                at_ms: past_limit,
            }];
            prop_assert!(check_schedule_horizon(&too_far, now_ms).is_err());
        }
    }

    #[test]
    fn prop_parse_rejects_unknown_top_level_and_profile_keys(
        stem in "[a-z]{4,10}",
    ) {
        let bogus_key = format!("{stem}_unknown_key");
        let top_toml = format!("{bogus_key} = 1\n");
        prop_assert!(parse(&top_toml).is_err());

        let profile_toml = format!("[profile]\n{bogus_key} = 1\n");
        prop_assert!(parse(&profile_toml).is_err());
    }

    #[test]
    fn prop_validate_rejects_mutual_exclusion_bad_hash_and_zero_schedule(
        valid_hash in arb_hex_hash(),
        bad_version in (ROLE_CONFIG_SCHEMA_VERSION + 1)..=(ROLE_CONFIG_SCHEMA_VERSION + 100),
    ) {
        // Mutual exclusion: module_hash + module_source both set.
        let both = WorldManifest {
            module_hash: Some(valid_hash),
            module_source: Some(PathBuf::from("world.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());

        // Overlong module_hash (> MAX_NAME_BYTES).
        let overlong = WorldManifest {
            module_hash: Some("a".repeat(MAX_NAME_BYTES + 1)),
            ..WorldManifest::default()
        };
        prop_assert!(overlong.validate().is_err());

        // Zero fire time in schedules.
        let zero_sched = WorldManifest {
            schedules: Some(BTreeMap::from([(String::from("tick"), 0_u64)])),
            ..WorldManifest::default()
        };
        prop_assert!(zero_sched.validate().is_err());

        // Unsupported role_config schema version.
        let bad_roles = WorldManifest {
            role_config: Some(RoleConfigSection {
                schema_version: bad_version,
                roles: Vec::new(),
            }),
            ..WorldManifest::default()
        };
        prop_assert!(bad_roles.validate().is_err());
    }
}
