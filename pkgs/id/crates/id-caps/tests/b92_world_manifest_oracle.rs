#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_caps::MAX_SCHEDULE_HORIZON_MS;
use id_caps::world_manifest::{
    WorldState, apply, check_schedule_horizon, diff, parse, plan, round_trip,
};

const SAMPLE_MANIFEST: &str = r#"
seed = 42
module_hash = "abc123"
grants = ["time.now"]

[schedules]
daily = 10000
"#;

#[test]
fn parse_round_trip_and_plan_apply_converge_to_zero_diff() {
    let manifest = parse(SAMPLE_MANIFEST).unwrap();
    let rt = round_trip(&manifest).unwrap();
    assert_eq!(rt, manifest);

    let mut state = WorldState::default();
    let steps = plan(&manifest, &state);
    assert!(!steps.is_empty());
    let changed = apply(&steps, &mut state).unwrap();
    assert!(changed > 0);
    assert_eq!(state.seed, Some(42));
    assert!(plan(&manifest, &state).is_empty());
    // diff() renders drift as text; a converged state renders
    // exactly "no drift".
    assert_eq!(diff(&manifest, &state), "no drift");
}

#[test]
fn parse_rejects_unknown_top_level_and_profile_keys() {
    assert!(parse("unknown_key = 1").is_err());
    assert!(parse("[profile]\nunknown_profile_key = 1\n").is_err());
}

#[test]
fn check_schedule_horizon_enforces_max_horizon() {
    let manifest = parse("[schedules]\nfar = 999999999999\n").unwrap();
    let steps = plan(&manifest, &WorldState::default());
    assert!(check_schedule_horizon(&steps, 0).is_err());

    let near = format!("[schedules]\nsoon = {}\n", MAX_SCHEDULE_HORIZON_MS);
    let near_manifest = parse(&near).unwrap();
    let near_steps = plan(&near_manifest, &WorldState::default());
    assert!(check_schedule_horizon(&near_steps, 0).is_ok());
}
