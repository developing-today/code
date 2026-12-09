#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    check_cross_boundary_call, evaluate, CapabilityProfile, CompositionMode,
    ISOLATION_BOUNDARY_VIOLATION,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn embed_mode_keeps_parent_and_child_profiles_isolated() {
    let parent = CapabilityProfile::empty_pure();
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["http.fetch".to_owned()]),
    );
    let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert_eq!(outcome.mode, CompositionMode::Embed);
    assert!(outcome.parent_effective.is_pure());
    assert!(!outcome.allow_direct_ipc);
    assert!(outcome.unified.is_none());
}

#[test]
fn integrate_mode_merges_profiles_and_allows_direct_ipc() {
    let parent = CapabilityProfile::empty_pure();
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["http.fetch".to_owned()]),
    );
    let outcome = evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    assert!(outcome.allow_direct_ipc);
    let unified = outcome.unified.expect("integrate produces unified profile");
    assert!(unified.all().contains("http.fetch"));
    assert!(!unified.is_pure());
}

#[test]
fn cross_boundary_call_is_refused_under_embed_and_allowed_under_integrate() {
    let err = check_cross_boundary_call(
        CompositionMode::Embed,
        "host-app",
        "embedded-app",
        "http.fetch",
    )
    .unwrap_err();
    assert_eq!(err.code, ISOLATION_BOUNDARY_VIOLATION);
    assert_eq!(err.to_cap_error().code(), "denied");

    assert!(check_cross_boundary_call(
        CompositionMode::Integrate,
        "host-app",
        "integrated-app",
        "http.fetch",
    )
    .is_ok());
}
