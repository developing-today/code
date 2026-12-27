#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive cross-platform parity integration tests for `id_render`:
//! vocabulary uniqueness, web/native/GUI target table consistency, and
//! nearest-name diagnostic stability.

use std::collections::BTreeSet;

use id_render::gui_table::{DEFAULT_STATES, STATE_SETS, state_set};
use id_render::native_table::{
    CONTROL_ROWS, PLATFORMS, ROLE_ROWS as NATIVE_ROLE_ROWS, control_row, is_platform,
    role_row as native_role_row,
};
use id_render::vocabulary::{
    CONDITIONAL, PREDICATE_ATTRS, PRESENTATION_ATTRS, REGISTRY, UNIVERSAL_ATTRS, lookup,
    nearest_names,
};
use id_render::web_table::{
    ELEMENT_ROWS, ROLE_ROWS as WEB_ROLE_ROWS, element_row, role_row as web_role_row,
};

#[test]
fn vocabulary_registry_names_are_unique_and_non_empty() {
    let mut seen = BTreeSet::new();
    for spec in REGISTRY {
        assert!(!spec.name.is_empty());
        assert!(!spec.purpose.is_empty());
        assert!(
            seen.insert(spec.name),
            "duplicate vocabulary entry: {}",
            spec.name
        );
        assert_eq!(lookup(spec.name).unwrap().name, spec.name);
    }

    assert!(!UNIVERSAL_ATTRS.is_empty());
    assert!(!PRESENTATION_ATTRS.is_empty());
    assert!(!PREDICATE_ATTRS.is_empty());
    assert_eq!(CONDITIONAL, "conditional");
}

#[test]
fn web_and_native_element_tables_cover_known_vocabulary_without_duplicates() {
    let mut web_kinds = BTreeSet::new();
    for row in ELEMENT_ROWS {
        assert!(!row.kind.is_empty());
        assert!(!row.tag.is_empty());
        assert!(
            web_kinds.insert(row.kind),
            "duplicate web element row: {}",
            row.kind
        );
        assert_eq!(element_row(row.kind).unwrap().tag, row.tag);
    }

    let mut native_kinds = BTreeSet::new();
    for row in CONTROL_ROWS {
        assert!(!row.kind.is_empty());
        assert!(
            native_kinds.insert(row.kind),
            "duplicate native control row: {}",
            row.kind
        );
        let found = control_row(row.kind).unwrap();
        for &platform in PLATFORMS {
            assert!(is_platform(platform));
            assert!(
                !found.control_on(platform).is_empty(),
                "empty native control for {} on {}",
                row.kind,
                platform
            );
        }
    }
}

#[test]
fn role_tables_and_gui_state_sets_are_self_consistent() {
    for row in WEB_ROLE_ROWS {
        let found = web_role_row(row.property, row.token).unwrap();
        assert_eq!(found.classes, row.classes);
    }
    for row in NATIVE_ROLE_ROWS {
        let found = native_role_row(row.property, row.token).unwrap();
        assert_eq!(found.mac, row.mac);
        assert_eq!(found.windows, row.windows);
        assert_eq!(found.gnome, row.gnome);
    }

    let mut gui_kinds = BTreeSet::new();
    for &(kind, states) in STATE_SETS {
        assert!(gui_kinds.insert(kind), "duplicate gui state_set: {kind}");
        assert_eq!(state_set(kind), states);
        assert!(states.contains(&"default"));
    }
    assert_eq!(state_set("unknown-kind-0924z"), DEFAULT_STATES);

    // Typo suggestions remain deterministic for close names.
    let suggestions = nearest_names("docment");
    assert!(suggestions.iter().any(|s| s.name == "document"));
}
