#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, evaluate,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn composition_mode_helpers_and_wire_labels() {
    assert!(CompositionMode::Embed.is_embed());
    assert!(!CompositionMode::Embed.is_integrate());
    assert_eq!(CompositionMode::Embed.as_str(), "embed");

    assert!(CompositionMode::Integrate.is_integrate());
    assert!(!CompositionMode::Integrate.is_embed());
    assert_eq!(CompositionMode::Integrate.as_str(), "integrate");
    assert_eq!(ISOLATION_BOUNDARY_VIOLATION, "isolation_boundary_violation");
}

#[test]
fn capability_profile_empty_unknown_wildcard_and_upsert() {
    let registry = PROVIDER_REGISTRY;
    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_pure());
    assert!(empty.is_empty());
    assert_eq!(empty.pure_count(), 0);
    assert_eq!(empty.impure_count(), 0);
    assert_eq!(empty.total_count(), 0);
    assert!(!empty.contains("net.http"));

    // Unregistered capability fails closed into impure while remaining certified.
    let unreg = CapabilityProfile::from_names(&registry, &set(&["custom.unregistered"]));
    assert!(!unreg.is_pure());
    assert!(unreg.certified);
    assert_eq!(unreg.impure_count(), 1);
    assert!(unreg.contains("custom.unregistered"));

    // UNKNOWN_CAP_USAGE_KEY clears certified and fails closed into impure.
    let unknown = CapabilityProfile::from_names(&registry, &set(&[UNKNOWN_CAP_USAGE_KEY]));
    assert!(!unknown.certified);
    assert!(!unknown.is_pure());
    assert!(unknown.contains(UNKNOWN_CAP_USAGE_KEY));

    // Wildcard "*" can never appear pure.
    let wildcard = CapabilityProfile::from_names(&registry, &set(&["*"]));
    assert!(!wildcard.is_pure());
    assert!(!wildcard.is_empty());

    // Upsert merges pure/impure sets and ANDs certified.
    let merged = unreg.upsert(&unknown);
    assert!(!merged.certified);
    assert!(merged.contains("custom.unregistered"));
    assert!(merged.contains(UNKNOWN_CAP_USAGE_KEY));
    assert_eq!(merged.all().len(), merged.total_count());
}

#[test]
fn evaluate_embed_isolates_and_integrate_unifies() {
    let registry = PROVIDER_REGISTRY;
    let pure_parent = CapabilityProfile::empty_pure();
    let impure_child = CapabilityProfile::from_names(&registry, &set(&["custom.net"]));

    // Embed keeps parent pure, child isolated, and forbids direct IPC.
    let embed = evaluate(
        CompositionMode::Embed,
        &pure_parent,
        &impure_child,
        &registry,
    );
    assert!(embed.is_isolated());
    assert!(!embed.is_unified());
    assert!(!embed.allow_direct_ipc);
    assert!(embed.unified.is_none());
    assert!(embed.unified_disclosure.is_none());
    assert!(embed.parent_effective.is_pure());
    assert!(!embed.child_effective.is_pure());

    // Integrate merges both profiles and enables direct IPC.
    let integrate = evaluate(
        CompositionMode::Integrate,
        &pure_parent,
        &impure_child,
        &registry,
    );
    assert!(!integrate.is_isolated());
    assert!(integrate.is_unified());
    assert!(integrate.allow_direct_ipc);
    assert!(integrate.unified_disclosure.is_some());
    if let Some(unified) = integrate.unified {
        assert!(!unified.is_pure());
        assert!(unified.contains("custom.net"));
    } else {
        assert!(integrate.is_unified());
    }
}
