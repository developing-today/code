#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_caps::{
    ArgumentType, DefaultCeiling, MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_NAME_BYTES, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope, WANTS_VERSION,
    default_ceiling_names,
};

#[test]
fn default_ceiling_names_match_provider_registry_and_are_non_empty() {
    let from_fn = default_ceiling_names();
    let from_reg = PROVIDER_REGISTRY.default_ceiling_names();
    assert_eq!(from_fn, from_reg);
    assert!(!from_fn.is_empty());
}

#[test]
fn wants_limits_and_version_invariants() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 64 * 1024);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);
    assert_eq!(MAX_EVENT_BYTES, 64 * 1024);
}

#[test]
fn catalog_enums_preserve_variant_distinctness() {
    assert_ne!(DefaultCeiling::Included, DefaultCeiling::Excluded);
    assert_ne!(ProviderKind::Request, ProviderKind::Subscription);
    assert_ne!(ProviderKind::Event, ProviderKind::PlatformModule);
    assert_ne!(ArgumentType::String, ArgumentType::UnsignedInteger);
    assert_ne!(RequiredScope::Join, RequiredScope::ChatRead);
    assert_ne!(ProviderSide::Host, ProviderSide::Client);
}
