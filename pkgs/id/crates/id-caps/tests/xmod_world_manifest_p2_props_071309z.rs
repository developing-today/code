//! Pass-2 property-based tests for `id_caps::world_manifest`.
//!
//! Covers:
//! 1. `WorldManifest` TOML round-trip and `plan`/`apply`/`diff` convergence (idempotence).
//! 2. `fold_reported_ceiling` collapsing default-set permutations to `None` while preserving non-default subsets.
//! 3. `module_hash` hex validation bounds (1..=MAX_NAME_BYTES) and mutual exclusivity with `module_source`.
//! 4. Set-equivalence of `grants` and `ceiling` (reordering causes no drift; `None` leaves live state alone).
//! 5. `apply` atomicity: a failing trailing step leaves `WorldState` completely unchanged.
//! 6. `check_schedule_horizon` boundary enforcement (past, within horizon, and 1 ms past horizon).
//! 7. `parse` rejecting unknown top-level and `[profile]` keys.
//! 8. Schedule reconciliation (`ScheduleAt` / `CancelSchedule`), `ApplyStep::kind()`, and exact state convergence.
//!
//! Refs #10049, #10050, #6302.

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::world_caps::{MAX_NAME_BYTES, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;

fn known_cap_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("chat.say".to_owned()),
        Just("time.now".to_owned()),
        Just("records.read".to_owned()),
    ]
}

fn hex_hash_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{1,64}"
}

fn schedule_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn schedules_strategy(max_len: usize) -> impl Strategy<Value = BTreeMap<String, u64>> {
    proptest::collection::btree_map(
        schedule_id_strategy(),
        1u64..=2_000_000_000_000u64,
        0..=max_len,
    )
}

proptest! {
    #[test]
    fn prop_manifest_toml_roundtrip_and_idempotent_plan(
        module_hash in proptest::option::of(hex_hash_strategy()),
        seed in proptest::option::of(0u64..=(i64::MAX as u64)),
        grants in proptest::option::of(proptest::collection::vec(known_cap_strategy(), 0..=3)),
        ceiling in proptest::option::of(proptest::collection::vec(known_cap_strategy(), 0..=3)),
        schedules in proptest::option::of(schedules_strategy(6)),
    ) {
        let manifest = WorldManifest {
            module_hash,
            seed,
            grants,
            ceiling,
            schedules,
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let rt = round_trip(&manifest)
            .map_err(|err| TestCaseError::fail(format!("round_trip failed: {err}")))?;
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let first_plan = plan(&manifest, &state);
        apply(&first_plan, &mut state)
            .map_err(|err| TestCaseError::fail(format!("apply failed: {err}")))?;

        let second_plan = plan(&manifest, &state);
        prop_assert!(second_plan.is_empty(), "expected converged plan, got {second_plan:?}");
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    #[test]
    fn prop_fold_reported_ceiling_default_vs_non_default(
        reverse in any::<bool>(),
        duplicate_first in any::<bool>(),
    ) {
        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        if reverse {
            defaults.reverse();
        }
        if duplicate_first && let Some(first) = defaults.first().cloned() {
            defaults.push(first);
        }
        prop_assert_eq!(fold_reported_ceiling(defaults.clone()), None);

        // Empty list is a strict subset (provided default ceiling is non-empty)
        // and must stay Some(vec![]), never folding to None.
        if !default_ceiling_names().is_empty() {
            prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
            let mut strict_subset = defaults;
            if let Some(removed) = strict_subset.pop() {
                strict_subset.retain(|name| name != &removed);
                let expected = strict_subset.clone();
                prop_assert_eq!(fold_reported_ceiling(strict_subset), Some(expected));
            }
        }
    }

    #[test]
    fn prop_module_hash_validation_accepts_hex_and_rejects_invalid(
        valid_hex in hex_hash_strategy(),
        overlong_extra in 1usize..=16usize,
        bad_char in prop::sample::select(vec!['g', 'z', 'G', 'Z', '-', '_', ':']),
    ) {
        // Valid 1..=64 hex passes.
        let ok_manifest = WorldManifest {
            module_hash: Some(valid_hex.clone()),
            ..WorldManifest::default()
        };
        prop_assert!(ok_manifest.validate().is_ok());

        // Mutual exclusivity with module_source fails.
        let both = WorldManifest {
            module_hash: Some(valid_hex),
            module_source: Some(PathBuf::from("world.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());

        // Empty hash fails.
        let empty = WorldManifest {
            module_hash: Some(String::new()),
            ..WorldManifest::default()
        };
        prop_assert!(empty.validate().is_err());

        // Over-length (> MAX_NAME_BYTES) hex fails.
        let overlong = WorldManifest {
            module_hash: Some("a".repeat(MAX_NAME_BYTES + overlong_extra)),
            ..WorldManifest::default()
        };
        prop_assert!(overlong.validate().is_err());

        // Non-hex character fails.
        let non_hex = WorldManifest {
            module_hash: Some(format!("ab{bad_char}cd")),
            ..WorldManifest::default()
        };
        prop_assert!(non_hex.validate().is_err());
    }

    #[test]
    fn prop_grants_and_ceiling_set_equivalence_no_drift(
        grants in proptest::collection::vec(known_cap_strategy(), 0..=4),
        ceiling in proptest::collection::vec(known_cap_strategy(), 0..=4),
    ) {
        let state = WorldState {
            grants: grants.clone(),
            ceiling: Some(ceiling.clone()),
            ..WorldState::default()
        };

        // Reversed lists represent identical sets -> zero drift.
        let mut rev_grants = grants;
        rev_grants.reverse();
        let mut rev_ceiling = ceiling;
        rev_ceiling.reverse();

        let reordered = WorldManifest {
            grants: Some(rev_grants),
            ceiling: Some(rev_ceiling),
            ..WorldManifest::default()
        };
        prop_assert!(plan(&reordered, &state).is_empty());
        prop_assert_eq!(diff(&reordered, &state), "no drift");

        // Omitting grants and ceiling leaves live state alone -> zero drift.
        let omitted = WorldManifest::default();
        prop_assert!(plan(&omitted, &state).is_empty());
    }

    #[test]
    fn prop_apply_atomicity_on_later_step_failure(
        seed in any::<u64>(),
        sched_id in schedule_id_strategy(),
        at_ms in 1u64..=1_000_000u64,
    ) {
        let mut state = WorldState::default();
        let before = state.clone();

        let steps = vec![
            ApplyStep::InstallModule {
                hash: Some("deadbeef".to_owned()),
                source: None,
                seed,
            },
            ApplyStep::SetGrants {
                grants: vec!["chat.say".to_owned()],
            },
            ApplyStep::ScheduleAt {
                id: sched_id.clone(),
                at_ms,
            },
            // Invalid trailing step: at_ms == 0 must fail and roll back all prior steps.
            ApplyStep::ScheduleAt {
                id: format!("{sched_id}-zero"),
                at_ms: 0,
            },
        ];

        prop_assert!(apply(&steps, &mut state).is_err());
        prop_assert_eq!(state, before);
    }

    #[test]
    fn prop_check_schedule_horizon_boundary(
        now_ms in 0u64..=(u64::MAX - MAX_SCHEDULE_HORIZON_MS - 2),
        within_offset in 0u64..=MAX_SCHEDULE_HORIZON_MS,
        sched_id in schedule_id_strategy(),
    ) {
        let within_step = vec![ApplyStep::ScheduleAt {
            id: sched_id.clone(),
            at_ms: now_ms + within_offset,
        }];
        prop_assert!(check_schedule_horizon(&within_step, now_ms).is_ok());

        // Past fire time is always allowed.
        let past_step = vec![ApplyStep::ScheduleAt {
            id: sched_id.clone(),
            at_ms: now_ms.saturating_sub(1),
        }];
        prop_assert!(check_schedule_horizon(&past_step, now_ms).is_ok());

        // 1 ms past horizon must be rejected.
        let past_horizon = vec![ApplyStep::ScheduleAt {
            id: sched_id,
            at_ms: now_ms + MAX_SCHEDULE_HORIZON_MS + 1,
        }];
        prop_assert!(check_schedule_horizon(&past_horizon, now_ms).is_err());
    }

    #[test]
    fn prop_parse_rejects_unknown_top_level_and_profile_keys(
        unknown_key in "zzz_unknown_[a-z]{1,8}",
        val in 1u64..=1000u64,
    ) {
        let bad_top = format!("{unknown_key} = {val}\n");
        prop_assert!(parse(&bad_top).is_err());

        let bad_profile = format!("[profile]\n{unknown_key} = {val}\n");
        prop_assert!(parse(&bad_profile).is_err());
    }

    #[test]
    fn prop_schedule_reconciliation_and_apply_step_kinds(
        current_schedules in schedules_strategy(8),
        desired_schedules in schedules_strategy(8),
    ) {
        let mut state = WorldState {
            schedules: current_schedules,
            ..WorldState::default()
        };
        let manifest = WorldManifest {
            schedules: Some(desired_schedules.clone()),
            ..WorldManifest::default()
        };

        let steps = plan(&manifest, &state);
        for step in &steps {
            match step {
                ApplyStep::ScheduleAt { .. } => prop_assert_eq!(step.kind(), "schedule_at"),
                ApplyStep::CancelSchedule { .. } => prop_assert_eq!(step.kind(), "cancel_schedule"),
                other => prop_assert!(false, "unexpected step kind: {}", other.kind()),
            }
        }

        apply(&steps, &mut state)
            .map_err(|err| TestCaseError::fail(format!("apply failed: {err}")))?;
        prop_assert_eq!(&state.schedules, &desired_schedules);
        prop_assert!(plan(&manifest, &state).is_empty());
    }
}
