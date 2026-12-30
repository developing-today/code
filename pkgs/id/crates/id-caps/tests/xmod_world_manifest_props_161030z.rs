//! Property-based tests for [`id_caps::world_manifest`] (#6817, #21712, #6486, #13237, #1519).
//!
//! Producer batch `id-caps-world-manifest-161030z-v1` (Run 199).

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::world_caps::{MAX_NAME_BYTES, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;

const KNOWN_CAPS: &[&str] = &[
    "chat.say",
    "time.now",
    "records.read",
    "chat.history",
    "http.fetch",
];

fn select_caps(mask: u8) -> Vec<String> {
    KNOWN_CAPS
        .iter()
        .enumerate()
        .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
        .map(|(_, cap)| (*cap).to_owned())
        .collect()
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-fA-F]{1,64}"
}

fn arb_schedule_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

proptest! {
    #[test]
    fn prop_round_trip_and_plan_apply_idempotence(
        module_hash in prop::option::of(arb_hex_hash()),
        seed in prop::option::of(0u64..=9_223_372_036_854_775_807u64),
        grants_mask in prop::option::of(0u8..32u8),
        ceiling_mask in prop::option::of(0u8..32u8),
        schedules in prop::option::of(proptest::collection::btree_map(
            arb_schedule_id(),
            1u64..=1_000_000_000_000u64,
            0..=4,
        )),
    ) {
        let manifest = WorldManifest {
            module_hash,
            module_source: None,
            seed,
            grants: grants_mask.map(select_caps),
            ceiling: ceiling_mask.map(select_caps),
            schedules,
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());
        let rt = round_trip(&manifest);
        prop_assert!(rt.is_ok());
        if let Ok(parsed) = rt {
            prop_assert_eq!(parsed, manifest.clone());
        }

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let applied = apply(&steps, &mut state);
        prop_assert!(applied.is_ok());

        let second_steps = plan(&manifest, &state);
        prop_assert!(second_steps.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    #[test]
    fn prop_reordered_grants_and_ceiling_produce_no_drift(
        grants_mask in 1u8..32u8,
        ceiling_mask in 0u8..32u8,
        reverse_default in any::<bool>(),
    ) {
        let grants_fwd = select_caps(grants_mask);
        let mut grants_rev = grants_fwd.clone();
        grants_rev.reverse();

        let ceiling_fwd = select_caps(ceiling_mask);
        let mut ceiling_rev = ceiling_fwd.clone();
        ceiling_rev.reverse();

        let manifest_fwd = WorldManifest {
            grants: Some(grants_fwd),
            ceiling: Some(ceiling_fwd),
            ..WorldManifest::default()
        };
        let manifest_rev = WorldManifest {
            grants: Some(grants_rev),
            ceiling: Some(ceiling_rev),
            ..WorldManifest::default()
        };

        let mut state = WorldState::default();
        let first_steps = plan(&manifest_fwd, &state);
        prop_assert!(apply(&first_steps, &mut state).is_ok());

        prop_assert!(plan(&manifest_rev, &state).is_empty());
        prop_assert_eq!(diff(&manifest_rev, &state), "no drift");

        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        if reverse_default {
            defaults.reverse();
        }
        prop_assert_eq!(fold_reported_ceiling(defaults), None);
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    }

    #[test]
    fn prop_apply_is_atomic_on_failing_step(
        initial_grants_mask in 0u8..32u8,
        next_grants_mask in 0u8..32u8,
        initial_seed in prop::option::of(any::<u64>()),
        bad_kind in 0u8..3u8,
    ) {
        let mut state = WorldState {
            module_hash: Some("deadbeef".to_owned()),
            seed: initial_seed,
            grants: select_caps(initial_grants_mask),
            schedules: BTreeMap::from([("existing".to_owned(), 10_000)]),
            ..WorldState::default()
        };
        let snapshot = state.clone();

        let valid_first = ApplyStep::SetGrants {
            grants: select_caps(next_grants_mask),
        };
        let invalid_second = match bad_kind {
            0 => ApplyStep::ScheduleAt {
                id: "zero-fire".to_owned(),
                at_ms: 0,
            },
            1 => ApplyStep::InstallModule {
                hash: Some("not-hex!".to_owned()),
                source: None,
                seed: 7,
            },
            _ => ApplyStep::InstallModule {
                hash: Some("abcd".to_owned()),
                source: Some(PathBuf::from("world.roc")),
                seed: 7,
            },
        };

        let result = apply(&[valid_first, invalid_second], &mut state);
        prop_assert!(result.is_err());
        prop_assert_eq!(state, snapshot);
    }

    #[test]
    fn prop_check_schedule_horizon_boundary_and_saturation(
        now_ms in prop_oneof![
            Just(0u64),
            Just(u64::MAX),
            Just(u64::MAX.saturating_sub(MAX_SCHEDULE_HORIZON_MS)),
            any::<u64>(),
        ],
        over_delta in 1u64..=10_000u64,
        sched_id in arb_schedule_id(),
    ) {
        let horizon = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);

        let within_steps = vec![
            ApplyStep::SetGrants {
                grants: vec!["chat.say".to_owned()],
            },
            ApplyStep::ScheduleAt {
                id: sched_id.clone(),
                at_ms: horizon,
            },
            ApplyStep::CancelSchedule {
                id: "other".to_owned(),
            },
        ];
        prop_assert!(check_schedule_horizon(&within_steps, now_ms).is_ok());

        if horizon < u64::MAX {
            let past_horizon = horizon.saturating_add(over_delta);
            let bad_steps = vec![ApplyStep::ScheduleAt {
                id: sched_id,
                at_ms: past_horizon,
            }];
            prop_assert!(check_schedule_horizon(&bad_steps, now_ms).is_err());
        }
    }

    #[test]
    fn prop_parse_and_validate_reject_invalid_inputs(
        extra_len in 1usize..=16usize,
        bad_hash in "[g-zG-Z!@#]{1,16}",
        sched_id in arb_schedule_id(),
        unknown_key in "[a-z]{3,12}",
    ) {
        let overlong_hash = "a".repeat(MAX_NAME_BYTES + extra_len);
        for candidate in [String::new(), bad_hash, overlong_hash] {
            let m = WorldManifest {
                module_hash: Some(candidate),
                ..WorldManifest::default()
            };
            prop_assert!(m.validate().is_err());
        }

        let mutually_exclusive = WorldManifest {
            module_hash: Some("abcdef".to_owned()),
            module_source: Some(PathBuf::from("world.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(mutually_exclusive.validate().is_err());

        let zero_schedule = WorldManifest {
            schedules: Some(BTreeMap::from([(sched_id, 0)])),
            ..WorldManifest::default()
        };
        prop_assert!(zero_schedule.validate().is_err());

        let bad_profile_toml = format!("[profile]\nunknown_probe_{unknown_key} = 1\n");
        prop_assert!(parse(&bad_profile_toml).is_err());
    }
}
