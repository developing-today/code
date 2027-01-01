//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `cap_class` registry
//! resolution parity across all 90 `PRODUCTION_CATALOG_ENTRIES` and fail-closed `CLASS_UNKNOWN`):
//! - Every entry in `PRODUCTION_CATALOG_ENTRIES` maps to a known `CapClass` in `CAP_CLASSES`
//! - `entry.cap_class().id == entry.class` and `PROVIDER_REGISTRY.class_for_name(entry.name).id == entry.class`
//! - Unregistered names (`UNKNOWN_CAP_USAGE_KEY`, `"definitely.unregistered"`) resolve to
//!   `CLASS_UNKNOWN` (`is_unknown() == true`)
//!
//! Refs #2341, #31813.

use id_caps::cap_class::{
    CLASS_UNKNOWN, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::{
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY,
};

#[test]
fn production_catalog_entries_resolve_to_known_cap_classes() {
    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert!(
            is_known_cap_class(entry.class),
            "{} class {} must be registered in CAP_CLASSES",
            entry.name,
            entry.class
        );
        assert!(cap_class(entry.class).is_some());
        assert_eq!(entry.cap_class().id, entry.class);
        assert_eq!(resolve_cap_class(entry.class).id, entry.class);
        assert_eq!(PROVIDER_REGISTRY.class_for_name(entry.name).id, entry.class);
    }
}

#[test]
fn unregistered_capability_names_resolve_to_class_unknown() {
    assert_eq!(CLASS_UNKNOWN, "unknown");
    for name in [UNKNOWN_CAP_USAGE_KEY, "definitely.unregistered"] {
        let resolved = PROVIDER_REGISTRY.class_for_name(name);
        assert_eq!(resolved.id, CLASS_UNKNOWN);
        assert!(resolved.is_unknown());
    }
}
