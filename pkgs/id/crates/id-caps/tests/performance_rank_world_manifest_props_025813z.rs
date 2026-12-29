//! Property-based tests for `performance_rank` and `world_manifest` (`id-caps`).
//!
//! Covers rank classification monotonicity, worst-dimension dominance, shield-action
//! policy invariants, default-ceiling folding, manifest TOML round-trips, and
//! plan/apply convergence without invoking any panicking test helpers.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::world_caps::default_ceiling_names;
use id_caps::world_limits::WorldExecutionProfile;
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, diff, fold_reported_ceiling, parse, plan,
    round_trip,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        0_u64..=(6_u64 << 30),
        0_u64..=8_000_000_u64,
        0_u64..=(768_u64 << 20),
        0_u64..=40_000_u64,
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,64}"
}

fn arb_schedule_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    /// Increasing any resource dimension can never improve (lower) the classified rank.
    #[test]
    fn classify_is_monotone_in_all_dimensions(
        base in arb_measurement(),
        d_mem in 0_u64..=(1_u64 << 30),
        d_fuel in 0_u64..=2_000_000_u64,
        d_blob in 0_u64..=(128_u64 << 20),
        d_media in 0_u64..=10_000_u64,
    ) {
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: base.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: base.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: base.blob_download_bytes.saturating_add(d_blob),
            media_complexity: base.media_complexity.saturating_add(d_media),
        };
        prop_assert!(classify(&heavier) >= classify(&base));
    }

    /// The overall rank equals the maximum (worst) of classifying each dimension in isolation.
    #[test]
    fn classify_equals_worst_single_dimension(m in arb_measurement()) {
        let only_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: m.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let only_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: m.blob_download_bytes,
            media_complexity: 0,
        });
        let only_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: m.media_complexity,
        });
        let worst = only_mem.max(only_fuel).max(only_blob).max(only_media);
        prop_assert_eq!(classify(&m), worst);
    }

    /// `PerformanceRank::ALL` is strictly ordered and every rank's Display matches `as_str`.
    #[test]
    fn rank_all_ordering_and_display_consistency(rank in arb_rank()) {
        prop_assert_eq!(rank.to_string(), rank.as_str());
        for pair in PerformanceRank::ALL.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
    }

    /// `shield_action` and `shield_decision` agree and enforce the exact trust-tier fallback table.
    #[test]
    fn shield_decision_matches_action_and_trust_policy(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }
    }

    /// `fold_reported_ceiling` folds exact default-ceiling sets (regardless of order/duplication)
    /// to `None` and preserves non-default ceilings as `Some`.
    #[test]
    fn fold_reported_ceiling_detects_default_set(
        reverse in any::<bool>(),
        duplicate_first in any::<bool>(),
    ) {
        let mut names: Vec<String> = default_ceiling_names().into_iter().collect();
        if reverse {
            names.reverse();
        }
        if duplicate_first && let Some(first) = names.first().cloned() {
            names.push(first);
        }
        prop_assert_eq!(fold_reported_ceiling(names), None);

        // An empty ceiling never equals a non-empty default ceiling.
        if !default_ceiling_names().is_empty() {
            prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
        }
    }

    /// Valid `WorldManifest` values round-trip cleanly through TOML and converge in one plan/apply cycle.
    #[test]
    fn world_manifest_round_trip_and_plan_apply_converge(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        sched_entries in prop::collection::btree_map(arb_schedule_id(), 1_u64..=10_000_000_u64, 0..=6),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hash),
            module_source: None,
            seed: Some(seed),
            grants: Some(Vec::new()),
            ceiling: None,
            profile: WorldExecutionProfile::default(),
            presentation: None,
            schedules: Some(sched_entries),
            role_config: None,
            level: None,
        };

        if let Err(err) = manifest.validate() {
            return Err(TestCaseError::fail(format!("manifest should validate: {err}")));
        }

        let rt = match round_trip(&manifest) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("round_trip failed: {err}"))),
        };
        prop_assert_eq!(&rt, &manifest);

        let toml_text = match manifest.to_toml() {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("to_toml failed: {err}"))),
        };
        let reparsed = match parse(&toml_text) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse failed: {err}"))),
        };
        prop_assert_eq!(&reparsed, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());

        let changed = match apply(&steps, &mut state) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("apply failed: {err}"))),
        };
        prop_assert!(changed <= steps.len());

        // Second plan against the applied state must converge to zero steps and empty diff.
        let follow_up = plan(&manifest, &state);
        prop_assert!(follow_up.is_empty());
        prop_assert!(diff(&manifest, &state).is_empty());
    }

    /// Cancelling stale schedules in `WorldState` removes only undeclared schedule ids.
    #[test]
    fn plan_and_apply_reconcile_schedule_additions_and_cancellations(
        initial_ids in prop::collection::btree_set(arb_schedule_id(), 0..=5),
        desired_entries in prop::collection::btree_map(arb_schedule_id(), 100_u64..=999_999_u64, 0..=5),
    ) {
        let mut initial_schedules = BTreeMap::new();
        for id in &initial_ids {
            initial_schedules.insert(id.clone(), 50_u64);
        }
        let mut state = WorldState {
            schedules: initial_schedules,
            ..WorldState::default()
        };
        let manifest = WorldManifest {
            schedules: Some(desired_entries.clone()),
            ..WorldManifest::default()
        };

        let steps = plan(&manifest, &state);
        let cancelled: BTreeSet<String> = steps
            .iter()
            .filter_map(|step| match step {
                ApplyStep::CancelSchedule { id } => Some(id.clone()),
                _ => None,
            })
            .collect();
        let expected_cancelled: BTreeSet<String> = initial_ids
            .iter()
            .filter(|id| !desired_entries.contains_key(id.as_str()))
            .cloned()
            .collect();
        prop_assert_eq!(cancelled, expected_cancelled);

        if let Err(err) = apply(&steps, &mut state) {
            return Err(TestCaseError::fail(format!("apply failed: {err}")));
        }
        prop_assert_eq!(state.schedules, desired_entries);
    }
}
