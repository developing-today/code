//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` declarative
//! `world.toml` manifest contract (`world_manifest`, #20792, #20785, #28216).
//!
//! Covers Section 4k (World Manifest & Wants Declaration Contract):
//! - `parse()` strictness: rejects unknown top-level keys and unknown
//!   `[profile]` keys while accepting all 7 `WorldExecutionProfile` fields
//!   (including `total_memory_bytes`).
//! - `WorldManifest::validate()` rules: `module_hash` vs `module_source`
//!   mutual exclusion, hex-only `1..=MAX_NAME_BYTES` hash validation, grant
//!   and ceiling capability checks, `MAX_PENDING_SCHEDULES` cap and `at_ms > 0`,
//!   and `role_config.schema_version` / duplicate-name checks.
//! - `fold_reported_ceiling()` and set-based `plan()` convergence (reordered
//!   grants/ceilings produce zero drift; omitted fields leave live state alone;
//!   `Some([])` revokes/empties).
//! - `ApplyStep::kind()` stable wire labels and atomic rollback in `apply()`
//!   when a later step fails.
//! - `round_trip()` and property-based plan-apply convergence (`proptest!`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::role_config::ROLE_CONFIG_SCHEMA_VERSION;
use id_caps::world_caps::{MAX_NAME_BYTES, MAX_PENDING_SCHEDULES, default_ceiling_names};
use id_caps::world_limits::WorldExecutionProfile;
use id_caps::world_manifest::{
    ApplyStep, RoleConfigSection, WorldManifest, WorldState, apply, diff, fold_reported_ceiling,
    parse, plan, round_trip,
};
use proptest::prelude::*;

#[test]
fn parse_rejects_unknown_top_level_and_profile_keys_and_accepts_all_profile_fields() {
    let valid_toml = r#"
module_hash = "0123456789abcdef"
seed = 42
grants = ["time.now", "kv.get"]
ceiling = ["time.now", "kv.get", "kv.set"]

[profile]
wasm_fuel = 500000
wasm_memory_bytes = 131072
wasm_message_bytes = 4096
native_memory_bytes = 33554432
native_cpu_seconds = 5
native_call_deadline_ms = 2000
total_memory_bytes = 33554432

[schedules]
heartbeat = 1700000000000
"#;
    let parsed = parse(valid_toml);
    assert!(parsed.is_ok(), "valid world.toml must parse: {parsed:?}");
    if let Ok(manifest) = parsed {
        assert_eq!(manifest.module_hash.as_deref(), Some("0123456789abcdef"));
        assert_eq!(manifest.seed, Some(42));
        assert_eq!(manifest.profile.total_memory_bytes, Some(33_554_432));
        assert_eq!(round_trip(&manifest).ok(), Some(manifest));
    }

    // Unknown top-level key rejected.
    assert!(parse("unknown_top_key = 1\n").is_err());

    // Unknown [profile] key rejected (#2876).
    assert!(parse("[profile]\nwasm_fuell = 100\n").is_err());

    // Invalid profile floor rejected at parse time (#3015).
    assert!(parse("[profile]\nwasm_fuel = 0\n").is_err());
    assert!(parse("[profile]\nwasm_memory_bytes = 1024\n").is_err());
}

#[test]
fn validate_enforces_module_hash_exclusivity_schedules_and_role_config() {
    // module_hash and module_source are mutually exclusive.
    let both = WorldManifest {
        module_hash: Some("deadbeef".to_owned()),
        module_source: Some(PathBuf::from("world.wasm")),
        ..WorldManifest::default()
    };
    assert!(both.validate().is_err());

    // module_hash bounds: 1..=MAX_NAME_BYTES ASCII hex digits only.
    let max_hex = "a".repeat(MAX_NAME_BYTES);
    assert!(
        WorldManifest {
            module_hash: Some(max_hex),
            ..WorldManifest::default()
        }
        .validate()
        .is_ok()
    );
    let over_hex = "a".repeat(MAX_NAME_BYTES + 1);
    for bad_hash in ["", "blake3:abcd", "zzzz", over_hex.as_str()] {
        assert!(
            WorldManifest {
                module_hash: Some(bad_hash.to_owned()),
                ..WorldManifest::default()
            }
            .validate()
            .is_err(),
            "module_hash {bad_hash:?} must be rejected"
        );
    }

    // Grants accept "*" and known caps; ceiling rejects "*".
    assert!(
        WorldManifest {
            grants: Some(vec!["*".to_owned()]),
            ..WorldManifest::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        WorldManifest {
            ceiling: Some(vec!["*".to_owned()]),
            ..WorldManifest::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        WorldManifest {
            grants: Some(vec!["nonexistent.cap".to_owned()]),
            ..WorldManifest::default()
        }
        .validate()
        .is_err()
    );

    // Schedules: at_ms == 0 rejected; MAX_PENDING_SCHEDULES accepted, +1 rejected.
    assert!(
        WorldManifest {
            schedules: Some(BTreeMap::from([("s1".to_owned(), 0)])),
            ..WorldManifest::default()
        }
        .validate()
        .is_err()
    );
    let max_schedules: BTreeMap<String, u64> = (0..MAX_PENDING_SCHEDULES)
        .map(|i| (format!("sched-{i}"), 1_000))
        .collect();
    assert!(
        WorldManifest {
            schedules: Some(max_schedules.clone()),
            ..WorldManifest::default()
        }
        .validate()
        .is_ok()
    );
    let mut over_schedules = max_schedules;
    over_schedules.insert("sched-overflow".to_owned(), 1_000);
    assert!(
        WorldManifest {
            schedules: Some(over_schedules),
            ..WorldManifest::default()
        }
        .validate()
        .is_err()
    );

    // role_config schema_version must equal ROLE_CONFIG_SCHEMA_VERSION.
    assert!(
        WorldManifest {
            role_config: Some(RoleConfigSection {
                schema_version: ROLE_CONFIG_SCHEMA_VERSION,
                roles: Vec::new(),
            }),
            ..WorldManifest::default()
        }
        .validate()
        .is_ok()
    );
    for bad_ver in [0, ROLE_CONFIG_SCHEMA_VERSION + 1] {
        assert!(
            WorldManifest {
                role_config: Some(RoleConfigSection {
                    schema_version: bad_ver,
                    roles: Vec::new(),
                }),
                ..WorldManifest::default()
            }
            .validate()
            .is_err()
        );
    }
}

#[test]
fn plan_omission_set_equivalence_and_default_ceiling_folding() {
    // Omitted manifest fields leave live state untouched (zero steps).
    let live = WorldState {
        module_hash: Some("deadbeef".to_owned()),
        seed: Some(99),
        grants: vec!["time.now".to_owned(), "kv.get".to_owned()],
        ceiling: None,
        schedules: BTreeMap::from([("keep".to_owned(), 5_000)]),
        ..WorldState::default()
    };
    assert!(plan(&WorldManifest::default(), &live).is_empty());

    // Reordered grants and default-ceiling names produce zero drift (#1519, #6817).
    let mut default_list: Vec<String> = default_ceiling_names().into_iter().collect();
    default_list.reverse();
    assert_eq!(fold_reported_ceiling(default_list.clone()), None);

    let equivalent = WorldManifest {
        grants: Some(vec!["kv.get".to_owned(), "time.now".to_owned()]),
        ceiling: Some(default_list),
        ..WorldManifest::default()
    };
    assert!(plan(&equivalent, &live).is_empty());

    // Explicit empty grants revokes all; explicit empty schedules cancels existing.
    let revoke = WorldManifest {
        grants: Some(Vec::new()),
        ceiling: Some(Vec::new()),
        schedules: Some(BTreeMap::new()),
        ..WorldManifest::default()
    };
    let steps = plan(&revoke, &live);
    assert_eq!(
        steps.iter().map(ApplyStep::kind).collect::<Vec<_>>(),
        vec!["set_grants", "set_ceiling", "cancel_schedule"]
    );
    assert!(!diff(&revoke, &live).is_empty());
}

#[test]
fn apply_step_kinds_and_atomic_rollback_on_later_failure() {
    assert_eq!(
        ApplyStep::InstallModule {
            hash: Some("abcd".to_owned()),
            source: None,
            seed: 1,
        }
        .kind(),
        "install_module"
    );
    assert_eq!(
        ApplyStep::SetGrants { grants: Vec::new() }.kind(),
        "set_grants"
    );
    assert_eq!(
        ApplyStep::SetCeiling { ceiling: None }.kind(),
        "set_ceiling"
    );
    assert_eq!(
        ApplyStep::SetProfile {
            profile: WorldExecutionProfile::default(),
        }
        .kind(),
        "set_profile"
    );
    assert_eq!(
        ApplyStep::SetPresentation {
            policy: WorldState::default().presentation,
        }
        .kind(),
        "set_presentation"
    );
    assert_eq!(
        ApplyStep::ScheduleAt {
            id: "a".to_owned(),
            at_ms: 1,
        }
        .kind(),
        "schedule_at"
    );
    assert_eq!(
        ApplyStep::CancelSchedule { id: "a".to_owned() }.kind(),
        "cancel_schedule"
    );
    assert_eq!(
        ApplyStep::SetRoles { roles: Vec::new() }.kind(),
        "set_roles"
    );

    // Atomic rollback (#21712): step 1 is valid, step 2 fails -> state unchanged.
    let mut state = WorldState {
        grants: vec!["time.now".to_owned()],
        ..WorldState::default()
    };
    let original = state.clone();
    let bad_batch = vec![
        ApplyStep::SetGrants {
            grants: vec!["kv.get".to_owned()],
        },
        ApplyStep::ScheduleAt {
            id: "zero".to_owned(),
            at_ms: 0,
        },
    ];
    assert!(apply(&bad_batch, &mut state).is_err());
    assert_eq!(
        state, original,
        "failed apply must leave caller WorldState untouched"
    );
}

const KNOWN_SAMPLE_CAPS: &[&str] = &["time.now", "kv.get", "kv.set", "blob.get", "chat.say"];

proptest! {
    #[test]
    fn prop_plan_then_apply_converges_to_empty_followup_plan(
        grant_mask in 0u8..32u8,
        ceiling_mask in 0u8..32u8,
        sched_times in prop::collection::vec(1u64..10_000_000u64, 0..6),
        fuel in 1u64..1_000_000u64,
    ) {
        let grants: Vec<String> = KNOWN_SAMPLE_CAPS
            .iter()
            .enumerate()
            .filter(|(i, _)| (grant_mask & (1u8 << i)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();
        let ceiling: Vec<String> = KNOWN_SAMPLE_CAPS
            .iter()
            .enumerate()
            .filter(|(i, _)| (ceiling_mask & (1u8 << i)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();
        let schedules: BTreeMap<String, u64> = sched_times
            .into_iter()
            .enumerate()
            .map(|(i, t)| (format!("s{i}"), t))
            .collect();

        let desired = WorldManifest {
            grants: Some(grants),
            ceiling: Some(ceiling),
            profile: WorldExecutionProfile {
                wasm_fuel: Some(fuel),
                ..WorldExecutionProfile::default()
            },
            schedules: Some(schedules),
            ..WorldManifest::default()
        };
        prop_assert!(desired.validate().is_ok());

        let mut state = WorldState::default();
        let steps = plan(&desired, &state);
        prop_assert!(apply(&steps, &mut state).is_ok());
        prop_assert!(
            plan(&desired, &state).is_empty(),
            "applying a valid plan must converge with zero follow-up drift"
        );
    }
}
