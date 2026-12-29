//! Cross-platform semantic rendering vocabulary, portability classification,
//! and parser/validator contract tests for `id-render`
//! (Refs #5855, Refs #7918).

use id_render::vocabulary::{
    CONDITIONAL, NON_PORTABLE_KINDS, PREDICATE_ATTRS, PRESENTATION_ATTRS, REGISTRY,
    UNIVERSAL_ATTRS, is_portable_kind, lookup, nearest_names,
};
use id_render::{parse, parse_and_validate};

#[test]
fn vocabulary_registry_portability_and_attribute_tables_are_consistent() {
    assert!(!REGISTRY.is_empty());
    assert!(UNIVERSAL_ATTRS.contains(&"assert"));
    assert!(UNIVERSAL_ATTRS.contains(&"show"));
    assert!(PRESENTATION_ATTRS.contains(&"class"));
    assert!(PRESENTATION_ATTRS.contains(&"style"));
    assert!(PREDICATE_ATTRS.contains(&"target"));
    assert!(PREDICATE_ATTRS.contains(&"form-factor"));
    assert!(PREDICATE_ATTRS.contains(&"capability"));

    for spec in REGISTRY {
        let looked_up = lookup(spec.name);
        assert!(looked_up.is_some());
        if let Some(found) = looked_up {
            assert_eq!(found.name, spec.name);
        }
    }

    assert!(NON_PORTABLE_KINDS.contains(&CONDITIONAL));
    for kind in NON_PORTABLE_KINDS {
        assert!(!is_portable_kind(kind));
    }
    assert!(lookup("definitely-unknown-element-0944z").is_none());
}

#[test]
fn nearest_names_and_parse_and_validate_reject_malformed_or_unknown_markup() {
    let suggestions = nearest_names("buton");
    assert!(!suggestions.is_empty());

    let unclosed = parse("<section><p>unterminated");
    assert!(unclosed.is_err());

    let unknown_el = parse_and_validate("<nonexistent-widget-0944z />");
    assert!(unknown_el.is_err());
}
