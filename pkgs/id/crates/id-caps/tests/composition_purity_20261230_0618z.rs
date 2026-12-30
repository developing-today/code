//! Integration regression tests for `id_caps::composition_purity` (#4403).
//!
//! Verifies the structural purity algebra for `CompositionMode::Embed`
//! (containment and isolation) vs. `CompositionMode::Integrate` (upsert
//! union), including wildcard `"*"` expansion, `<unknown>` certification
//! clearing, and disclosure-set propagation.

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, evaluate,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| String::from(*s)).collect()
}

#[test]
fn composition_mode_helpers_and_empty_pure_profile() {
    assert!(CompositionMode::Embed.is_embed());
    assert!(!CompositionMode::Embed.is_integrate());
    assert_eq!(CompositionMode::Embed.as_str(), "embed");

    assert!(CompositionMode::Integrate.is_integrate());
    assert!(!CompositionMode::Integrate.is_embed());
    assert_eq!(CompositionMode::Integrate.as_str(), "integrate");

    assert_eq!(ISOLATION_BOUNDARY_VIOLATION, "isolation_boundary_violation");

    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_pure());
    assert!(empty.is_empty());
    assert_eq!(empty.pure_count(), 0);
    assert_eq!(empty.impure_count(), 0);
    assert_eq!(empty.total_count(), 0);
}

#[test]
fn embed_preserves_parent_purity_and_blocks_direct_ipc() {
    let pure_parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&["layout.self"]));
    let impure_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&["http.fetch"]));

    assert!(pure_parent.is_pure());
    assert!(!impure_child.is_pure());
    assert!(impure_child.contains("http.fetch"));

    let outcome = evaluate(
        CompositionMode::Embed,
        &pure_parent,
        &impure_child,
        &PROVIDER_REGISTRY,
    );
    assert!(outcome.is_isolated());
    assert!(!outcome.is_unified());
    assert!(!outcome.allow_direct_ipc);
    assert!(outcome.unified.is_none());
    assert!(outcome.unified_disclosure.is_none());
    assert!(outcome.parent_effective.is_pure());
    assert!(!outcome.child_effective.is_pure());
    assert_eq!(outcome.parent_effective, pure_parent);
    assert_eq!(outcome.child_effective, impure_child);
}

#[test]
fn integrate_upserts_capabilities_and_propagates_impurity_and_uncertified_bit() {
    let pure_parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&["layout.self"]));
    let impure_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&["time.now"]));

    let outcome = evaluate(
        CompositionMode::Integrate,
        &pure_parent,
        &impure_child,
        &PROVIDER_REGISTRY,
    );
    assert!(!outcome.is_isolated());
    assert!(outcome.is_unified());
    assert!(outcome.allow_direct_ipc);
    assert!(outcome.unified_disclosure.is_some());

    if let Some(unified) = outcome.unified {
        assert!(!unified.is_pure());
        assert!(unified.certified);
        assert!(unified.contains("layout.self"));
        assert!(unified.contains("time.now"));
        assert_eq!(unified.total_count(), 2);
        assert_eq!(outcome.parent_effective, unified);
        assert_eq!(outcome.child_effective, unified);
    } else {
        assert!(false, "Integrate mode must produce a unified profile");
    }

    // Wildcard "*" never appears pure, and `<unknown>` clears `certified`.
    let wildcard = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&["*"]));
    assert!(!wildcard.is_pure());
    assert!(wildcard.impure_count() > 0);

    let unknown =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &cap_set(&[UNKNOWN_CAP_USAGE_KEY]));
    assert!(!unknown.certified);
    assert!(!unknown.is_pure());

    // Upserting a certified profile with an uncertified one clears `certified`.
    let merged = pure_parent.upsert(&unknown);
    assert!(!merged.certified);
    assert!(!merged.is_pure());
}
