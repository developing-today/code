//! Cross-platform data-table parity integration tests for `id-render`
//! (`gui_table` interaction state sets and `vocabulary::REGISTRY` invariants).
//!
//! Refs #5853, #5855, #7918.

use std::collections::BTreeSet;

use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};
use id_render::vocabulary::{NON_PORTABLE_KINDS, REGISTRY};

#[test]
fn portable_vocabulary_has_39_unique_rendered_kinds() {
    let mut names = BTreeSet::new();
    for spec in REGISTRY {
        assert!(!spec.name.is_empty(), "empty element name in REGISTRY");
        assert!(!spec.purpose.is_empty(), "empty purpose for {}", spec.name);
        assert!(!spec.role.is_empty(), "empty role for {}", spec.name);
        assert!(names.insert(spec.name), "duplicate element {}", spec.name);
    }

    for directive in NON_PORTABLE_KINDS {
        assert!(
            names.contains(directive),
            "NON_PORTABLE_KINDS entry {directive} missing from REGISTRY"
        );
    }
    let portable_count = REGISTRY
        .iter()
        .filter(|spec| !NON_PORTABLE_KINDS.contains(&spec.name))
        .count();
    assert_eq!(portable_count, 39);
}

#[test]
fn every_registry_enum_attribute_is_declared_in_required_or_optional() {
    for spec in REGISTRY {
        for (attr, values) in spec.enums {
            assert!(
                !values.is_empty(),
                "enum attribute {attr} on {} has no allowed values",
                spec.name
            );
            let declared = spec.required.contains(attr) || spec.optional.contains(attr);
            assert!(
                declared,
                "enum attribute {attr} on {} is neither required nor optional",
                spec.name
            );
            let mut uniq = BTreeSet::new();
            for val in *values {
                assert!(
                    uniq.insert(*val),
                    "duplicate enum value {val} for {attr} on {}",
                    spec.name
                );
            }
        }
    }
}

#[test]
fn every_gui_table_interactive_kind_exists_in_portable_vocabulary() {
    let portable: BTreeSet<&str> = REGISTRY
        .iter()
        .map(|spec| spec.name)
        .filter(|name| !NON_PORTABLE_KINDS.contains(name))
        .collect();

    assert_eq!(STATE_SETS.len(), 7);
    for (kind, states) in STATE_SETS {
        assert!(
            portable.contains(kind),
            "gui_table interactive kind {kind} not in 39-element portable vocabulary"
        );
        assert!(is_interactive_kind(kind));
        assert_eq!(state_set(kind), *states);
        assert_eq!(states.first().copied(), Some("default"));
    }
}

#[test]
fn non_interactive_runtime_kinds_resolve_to_default_states_only() {
    for kind in [
        "code",
        "pre",
        "divider",
        "panel",
        "split",
        "status-bar",
        "document",
        "page",
        "section",
        "heading",
        "card",
        "list",
    ] {
        assert!(
            !is_interactive_kind(kind),
            "{kind} should not have interactive state overrides"
        );
        assert_eq!(state_set(kind), DEFAULT_STATES);
        assert_eq!(missing_states(kind, &[]), vec!["default"]);
        assert!(missing_states(kind, &["default"]).is_empty());
    }
}

#[test]
fn validation_kinds_include_error_state_and_embed_slot_is_three_state() {
    for kind in ["field", "preference"] {
        assert!(state_set(kind).contains(&"error"));
        assert_eq!(
            state_set(kind),
            &["default", "hover", "focus", "active", "disabled", "error"]
        );
    }

    assert_eq!(state_set("embed-slot"), &["default", "focus", "disabled"]);
    assert!(!state_set("embed-slot").contains(&"hover"));
    assert!(!state_set("embed-slot").contains(&"error"));

    for kind in ["button", "link", "tab", "menu-item"] {
        assert_eq!(
            state_set(kind),
            &["default", "hover", "focus", "active", "disabled"]
        );
    }
}

#[test]
fn missing_states_preserves_table_order_and_ignores_extra_states() {
    assert_eq!(
        missing_states("preference", &["error", "hover", "extra-custom"]),
        vec!["default", "focus", "active", "disabled"]
    );
    assert!(
        missing_states("embed-slot", &["disabled", "default", "focus", "hover"]).is_empty()
    );
    assert_eq!(
        missing_states("unknown-kind", &[]),
        vec!["default"]
    );
}
