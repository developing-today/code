//! Contract tests for `id_render::vocabulary` (Refs #5849).

use std::collections::BTreeSet;

use id_render::vocabulary::{
    CONDITIONAL, CONDITIONAL_EMBELLISHMENT, FIELD_CONSTRAINT_KINDS, NAME_VALUED_ATTRS,
    NON_PORTABLE_KINDS, PREDICATE_ATTRS, PRESENTATION_ATTRS, REGISTRY, UNIVERSAL_ATTRS,
    is_embellishment, is_portable_kind, lookup, nearest_names,
};
use id_render::{Element, Span};

fn make_element(name: &str, attrs: &[(&str, Option<&str>)]) -> Element {
    Element {
        name: name.to_owned(),
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
            .collect(),
        children: Vec::new(),
        span: Span::default(),
    }
}

#[test]
fn registry_portability_partition_and_lookup_invariants() {
    assert_eq!(REGISTRY.len(), 41);
    assert_eq!(NON_PORTABLE_KINDS, &["conditional", "raw"]);

    let mut seen = BTreeSet::new();
    let mut portable_count = 0;
    for spec in REGISTRY {
        assert!(seen.insert(spec.name), "duplicate spec {}", spec.name);
        assert!(!spec.name.is_empty());
        assert!(!spec.purpose.is_empty());
        assert!(!spec.role.is_empty());
        assert_eq!(lookup(spec.name), Some(spec));

        if NON_PORTABLE_KINDS.contains(&spec.name) {
            assert!(!is_portable_kind(spec.name));
        } else {
            assert!(is_portable_kind(spec.name));
            portable_count += 1;
        }
    }
    assert_eq!(portable_count, 39);
    assert_eq!(lookup("unknown-widget"), None);
    assert!(!is_portable_kind("unknown-widget"));
}

#[test]
fn universal_presentation_name_and_constraint_tables_are_disjoint_and_valid() {
    for table in [
        UNIVERSAL_ATTRS,
        PRESENTATION_ATTRS,
        NAME_VALUED_ATTRS,
        PREDICATE_ATTRS,
    ] {
        let unique: BTreeSet<&str> = table.iter().copied().collect();
        assert_eq!(unique.len(), table.len());
    }

    for spec in REGISTRY {
        for &attr in spec.required.iter().chain(spec.optional.iter()) {
            assert!(
                !PRESENTATION_ATTRS.contains(&attr),
                "element {} must not accept presentation attr {}",
                spec.name,
                attr
            );
        }
    }

    let Some(field_spec) = lookup("field") else {
        unreachable!("field must exist in REGISTRY");
    };
    let field_kinds = field_spec
        .enums
        .iter()
        .find(|(attr, _)| *attr == "kind")
        .map_or(&[][..], |(_, vals)| *vals);

    for &(constraint_attr, allowed_kinds) in FIELD_CONSTRAINT_KINDS {
        assert!(
            field_spec.optional.contains(&constraint_attr),
            "field constraint {constraint_attr} missing from field.optional"
        );
        for &kind in allowed_kinds {
            assert!(
                field_kinds.contains(&kind),
                "field constraint kind {kind} missing from field.enums"
            );
        }
    }

    assert_eq!(CONDITIONAL, "conditional");
    let Some(cond_spec) = lookup(CONDITIONAL) else {
        unreachable!("conditional must exist in REGISTRY");
    };
    assert_eq!(cond_spec.optional, PREDICATE_ATTRS);
}

#[test]
fn nearest_names_returns_up_to_three_registry_suggestions() {
    let sect: Vec<&str> = nearest_names("sect").into_iter().map(|s| s.name).collect();
    assert!(sect.len() <= 3);
    assert!(sect.contains(&"section"));

    let tab: Vec<&str> = nearest_names("tab").into_iter().map(|s| s.name).collect();
    assert_eq!(tab.len(), 3);
    assert!(tab.contains(&"tabs"));
    assert!(tab.contains(&"tab"));

    let letter_fallback: Vec<&str> = nearest_names("tzzz").into_iter().map(|s| s.name).collect();
    assert_eq!(letter_fallback.len(), 3);
    assert!(letter_fallback.iter().all(|name| name.starts_with('t')));

    assert!(nearest_names("zzzz").is_empty());
}

#[test]
fn is_embellishment_matches_conditional_embellishment_and_raw_css_only() {
    for &kind in CONDITIONAL_EMBELLISHMENT {
        assert!(is_embellishment(&make_element(kind, &[])));
    }

    assert!(is_embellishment(&make_element(
        "raw",
        &[("kind", Some("css"))]
    )));
    assert!(!is_embellishment(&make_element(
        "raw",
        &[("kind", Some("html"))]
    )));
    assert!(!is_embellishment(&make_element("raw", &[])));

    for essential in [
        "button",
        "form",
        "field",
        "page",
        "conditional",
        "embed-slot",
    ] {
        assert!(
            !is_embellishment(&make_element(essential, &[])),
            "{essential} must not be classified as embellishment"
        );
    }
}
