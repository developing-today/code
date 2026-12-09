#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, evaluate,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn empty_pure_and_unknown_name_fail_closed() {
    assert_eq!(ISOLATION_BOUNDARY_VIOLATION, "isolation_boundary_violation");
    let pure = CapabilityProfile::empty_pure();
    assert!(pure.is_pure());
    assert!(pure.all().is_empty());

    let unknown = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["<unknown>".to_owned()]),
    );
    assert!(!unknown.is_pure());
    assert!(!unknown.certified);
}

#[test]
fn embed_keeps_parent_and_child_isolated() {
    let parent = CapabilityProfile::empty_pure();
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["nonexistent.cap".to_owned()]),
    );
    let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert_eq!(outcome.mode, CompositionMode::Embed);
    assert!(!outcome.allow_direct_ipc);
    assert!(outcome.unified.is_none());
    assert!(outcome.parent_effective.is_pure());
    assert!(!outcome.child_effective.is_pure());
}

#[test]
fn integrate_merges_profiles_via_upsert() {
    let parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["Screen".to_owned()]),
    );
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["Key".to_owned()]),
    );
    let outcome = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
    assert_eq!(outcome.mode, CompositionMode::Integrate);
    assert!(outcome.allow_direct_ipc);
    let unified = outcome.unified.unwrap();
    assert!(unified.all().contains("Screen"));
    assert!(unified.all().contains("Key"));
}
