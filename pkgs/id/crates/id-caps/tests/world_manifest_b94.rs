#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::world_caps::default_ceiling_names;
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, diff, fold_reported_ceiling, plan, round_trip,
};

#[test]
fn plan_and_apply_converge_to_empty_followup_plan() {
    let desired = WorldManifest {
        seed: Some(7),
        grants: Some(vec!["time.now".to_owned()]),
        schedules: Some(BTreeMap::from([("tick".to_owned(), 1_700_000_000_000)])),
        ..WorldManifest::default()
    };
    let mut state = WorldState::default();
    let steps = plan(&desired, &state);
    assert!(!steps.is_empty());
    let summary = diff(&desired, &state);
    assert!(!summary.is_empty());

    let applied = apply(&steps, &mut state).unwrap();
    assert_eq!(applied, steps.len());
    assert_eq!(state.grants, vec!["time.now".to_owned()]);
    assert!(plan(&desired, &state).is_empty());
}

#[test]
fn round_trip_preserves_manifest_fields() {
    let manifest = WorldManifest {
        seed: Some(42),
        grants: Some(vec!["time.now".to_owned()]),
        ..WorldManifest::default()
    };
    let rt = round_trip(&manifest).unwrap();
    assert_eq!(rt.seed, Some(42));
    assert_eq!(rt.grants, Some(vec!["time.now".to_owned()]));
}

#[test]
fn fold_reported_ceiling_handles_empty_and_populated_lists() {
    assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    let defaults: Vec<String> = default_ceiling_names().into_iter().collect();
    assert_eq!(fold_reported_ceiling(defaults), None);
    let folded = fold_reported_ceiling(vec!["time.now".to_owned()]);
    assert_eq!(folded, Some(vec!["time.now".to_owned()]));
}
