#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::vocabulary::{
    CONDITIONAL, PREDICATE_ATTRS, PRESENTATION_ATTRS, REGISTRY, UNIVERSAL_ATTRS, lookup,
    nearest_names,
};

#[test]
fn vocabulary_registry_entries_resolve_via_lookup() {
    assert!(!REGISTRY.is_empty());
    assert!(UNIVERSAL_ATTRS.contains(&"assert"));
    assert!(PRESENTATION_ATTRS.contains(&"class"));
    assert_eq!(CONDITIONAL, "conditional");
    assert!(PREDICATE_ATTRS.contains(&"target"));

    for spec in REGISTRY {
        let found = lookup(spec.name).unwrap();
        assert_eq!(found.name, spec.name);
        assert!(!found.purpose.is_empty());
    }
    assert!(lookup("totally-unknown-element-name").is_none());
}

#[test]
fn nearest_names_suggests_close_vocabulary_elements() {
    let suggestions = nearest_names("docment");
    assert!(suggestions.iter().any(|s| s.name == "document"));
}
