//! Defensive offline-replay verification guards for `id_caps::composition_purity`.
//!
//! Covers embed-mode isolation preservation, unconditional cross-boundary IPC
//! refusal under `CompositionMode::Embed`, and deterministic impurity
//! propagation under `CompositionMode::Integrate`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn embed_mode_preserves_parent_purity_and_forbids_direct_ipc() {
    let parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &cap_set(&["LayoutPure", "Ui", "layout.self", "embed.slot"]),
    );
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &cap_set(&["exec.python", "net.connect", "layout.inspect.background"]),
    );

    assert!(parent.is_pure());
    assert!(!child.is_pure());

    let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert_eq!(outcome.mode, CompositionMode::Embed);
    assert!(outcome.is_isolated());
    assert!(!outcome.is_unified());
    assert!(!outcome.allow_direct_ipc);
    assert!(outcome.unified.is_none());
    assert!(outcome.parent_effective.is_pure());
    assert!(!outcome.child_effective.is_pure());
}

#[test]
fn embed_mode_refuses_every_direct_cross_boundary_call() {
    let refusal = check_cross_boundary_call(
        CompositionMode::Embed,
        "host.app",
        "embedded.widget",
        "layout.self",
    )
    .expect_err("embed mode must refuse direct cross-boundary calls");

    assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
    assert_eq!(refusal.source_app, "host.app");
    assert_eq!(refusal.target_app, "embedded.widget");
    assert_eq!(refusal.capability, "layout.self");
    assert!(!refusal.detail.is_empty());

    let cap_err = refusal.to_cap_error();
    assert!(!format!("{cap_err:?}").is_empty());
}

#[test]
fn integrate_mode_unifies_profiles_and_propagates_impurity() {
    let parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &cap_set(&["LayoutPure", "Ui", "layout.self"]),
    );
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &cap_set(&["exec.python", "net.connect"]),
    );

    assert!(parent.is_pure());
    assert!(!child.is_pure());

    let outcome = evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    assert_eq!(outcome.mode, CompositionMode::Integrate);
    assert!(outcome.is_unified());
    assert!(!outcome.is_isolated());
    assert!(outcome.allow_direct_ipc);
    assert!(!outcome.parent_effective.is_pure());
    assert!(!outcome.child_effective.is_pure());

    let unified = outcome
        .unified
        .as_ref()
        .expect("integrate mode must emit unified profile");
    assert!(!unified.is_pure());
    assert!(unified.impure_count() >= 2);
    assert!(unified.contains("LayoutPure"));
    assert!(unified.contains("exec.python"));
}

#[test]
fn integrate_mode_permits_direct_cross_boundary_call() {
    let result = check_cross_boundary_call(
        CompositionMode::Integrate,
        "host.app",
        "integrated.module",
        "layout.self",
    );
    assert!(result.is_ok());
}
