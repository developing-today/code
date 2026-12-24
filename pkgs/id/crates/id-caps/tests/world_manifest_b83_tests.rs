#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_caps::default_ceiling_names;
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, diff, fold_reported_ceiling, parse, plan, round_trip,
};

#[test]
fn empty_world_manifest_parses_validates_and_roundtrips() {
    let manifest = parse("").expect("empty manifest parses");
    assert!(manifest.validate().is_ok());
    let rt = round_trip(&manifest).expect("round trip succeeds");
    assert_eq!(rt, manifest);
}

#[test]
fn world_manifest_plan_and_apply_update_seed_and_diff() {
    // Current plan contract: a seed-only difference emits a step only
    // when a module is (or will be) installed; give the desired state
    // a module hash so the seed rides its install step.
    let desired = WorldManifest {
        seed: Some(42),
        module_hash: Some("abc123".to_owned()),
        ..WorldManifest::default()
    };
    let mut state = WorldState::default();
    let steps = plan(&desired, &state);
    assert!(!steps.is_empty());
    // diff() renders drift as text ("no drift" when converged).
    assert_ne!(diff(&desired, &state), "no drift");

    let applied = apply(&steps, &mut state).expect("apply steps");
    assert!(applied > 0);
    assert_eq!(state.seed, Some(42));
}

#[test]
fn fold_reported_ceiling_collapses_default_ceiling_to_none() {
    let default_vec: Vec<String> = default_ceiling_names().into_iter().collect();
    assert_eq!(fold_reported_ceiling(default_vec), None);

    let custom = vec!["chat.post".to_owned()];
    assert_eq!(fold_reported_ceiling(custom.clone()), Some(custom));
}
