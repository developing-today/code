#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::world_manifest::{
    WorldState, apply, check_schedule_horizon, diff, fold_reported_ceiling, parse, plan, round_trip,
};

#[test]
fn manifest_parse_validate_round_trip_and_plan_apply() {
    let toml = r#"
seed = 42
grants = ["time.now"]
"#;
    let manifest = parse(toml).unwrap();
    manifest.validate().unwrap();
    let rt = round_trip(&manifest).unwrap();
    assert_eq!(rt.seed, Some(42));
    assert!(!manifest.to_toml().unwrap().is_empty());

    let mut state = WorldState::default();
    let steps = plan(&manifest, &state);
    assert!(!steps.is_empty());
    check_schedule_horizon(&steps, 1_000).unwrap();
    let summary = diff(&manifest, &state);
    assert!(!summary.is_empty());

    let applied = apply(&steps, &mut state).unwrap();
    assert_eq!(applied, steps.len());
    assert_eq!(state.grants, vec!["time.now".to_owned()]);

    let second_plan = plan(&manifest, &state);
    assert!(second_plan.is_empty());
}

#[test]
fn fold_reported_ceiling_handles_empty_and_non_empty() {
    // Current contract: an empty reported ceiling folds to Some(vec![])
    // (cf. world_manifest_props_184845z); None is not produced.
    assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    assert_eq!(
        fold_reported_ceiling(vec!["time.now".to_owned()]),
        Some(vec!["time.now".to_owned()])
    );
}
