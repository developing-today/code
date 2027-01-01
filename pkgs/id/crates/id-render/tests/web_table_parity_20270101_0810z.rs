//! Integration tests for `id_render::web_table` lowering contracts.
//!
//! Refs #5851, #5855, #5850.

use std::collections::BTreeSet;

use id_render::assertion_vocabulary::{SPACING_TOKENS, lookup_dimension};
use id_render::web_table::{
    ELEMENT_ROWS, ROLE_ROWS, alert_role, element_row, field_input_type, role_row, spacing_class,
    variant_tag,
};

#[test]
fn wire_and_semantic_element_rows_lower_to_expected_tags_and_roles() {
    let expected = [
        ("tabs", "div", Some("tablist")),
        ("tab", "button", Some("tab")),
        ("settings", "section", None),
        ("note", "div", Some("note")),
        ("code", "code", None),
        ("pre", "pre", None),
        ("divider", "hr", None),
        ("panel", "section", None),
        ("split", "div", Some("group")),
        ("status-bar", "footer", Some("status")),
        ("embed-slot", "section", Some("region")),
    ];

    for (kind, tag, role_attr) in expected {
        let row = element_row(kind);
        assert!(row.is_some(), "expected element row for {kind}");
        if let Some(row) = row {
            assert_eq!(row.kind, kind);
            assert_eq!(row.tag, tag);
            assert_eq!(row.role_attr, role_attr);
        }
    }

    assert!(element_row("nonexistent-element").is_none());
    assert!(element_row("").is_none());
}

#[test]
fn variant_tag_covers_all_variant_driven_kinds_and_rejects_out_of_domain() {
    for (level, expected_tag) in [
        ("1", "h1"),
        ("2", "h2"),
        ("3", "h3"),
        ("4", "h4"),
        ("5", "h5"),
        ("6", "h6"),
    ] {
        assert_eq!(variant_tag("heading", Some(level)), Some(expected_tag));
    }
    for bad_level in ["0", "7", "h1", ""] {
        assert_eq!(variant_tag("heading", Some(bad_level)), None);
    }
    assert_eq!(variant_tag("heading", None), None);

    assert_eq!(variant_tag("list", Some("unordered")), Some("ul"));
    assert_eq!(variant_tag("list", Some("ordered")), Some("ol"));
    assert_eq!(variant_tag("list", Some("description")), Some("dl"));
    assert_eq!(variant_tag("list", Some("numbered")), None);

    for input_kind in ["text", "password", "number", "date", "checkbox", "file"] {
        assert_eq!(variant_tag("field", Some(input_kind)), Some("input"));
    }
    assert_eq!(variant_tag("field", Some("choice")), Some("select"));
    assert_eq!(variant_tag("field", Some("unknown")), None);

    for pref_input in ["toggle", "text", "number"] {
        assert_eq!(variant_tag("preference", Some(pref_input)), Some("input"));
    }
    assert_eq!(variant_tag("preference", Some("choice")), Some("select"));
    assert_eq!(variant_tag("preference", Some("file")), None);

    assert_eq!(variant_tag("alert", Some("error")), Some("div"));
    assert_eq!(variant_tag("alert", Some("info")), Some("div"));
    assert_eq!(variant_tag("alert", None), None);

    assert_eq!(variant_tag("cell", Some("header")), Some("th"));
    assert_eq!(variant_tag("cell", Some("data")), Some("td"));
    assert_eq!(variant_tag("cell", Some("footer")), None);
}

#[test]
fn field_input_type_and_alert_role_preserve_exact_contracts() {
    for valid in ["text", "password", "number", "date", "checkbox", "file"] {
        assert_eq!(field_input_type(Some(valid)), Some(valid));
    }
    for non_input in [Some("choice"), Some("toggle"), Some(""), None] {
        assert_eq!(field_input_type(non_input), None);
    }

    assert_eq!(alert_role(Some("error")), "alert");
    for polite in [
        Some("info"),
        Some("warning"),
        Some("success"),
        Some(""),
        None,
    ] {
        assert_eq!(alert_role(polite), "status");
    }
}

#[test]
fn role_rows_are_unique_non_empty_and_match_v1_assertion_dimensions() {
    let mut seen_elements = BTreeSet::new();
    for row in ELEMENT_ROWS {
        assert!(seen_elements.insert(row.kind));
        assert!(!row.tag.is_empty());
        assert_eq!(element_row(row.kind), Some(row));
    }

    let mut seen_roles = BTreeSet::new();
    for row in ROLE_ROWS {
        assert!(seen_roles.insert((row.property, row.token)));
        assert!(!row.classes.is_empty());
        assert_eq!(role_row(row.property, row.token), Some(row));

        let dim = lookup_dimension(row.property);
        assert!(dim.is_some());
        if let Some(dim) = dim {
            assert!(dim.tokens.contains(&row.token));
        }
    }

    let primary = role_row("emphasis", "primary");
    assert!(primary.is_some());
    if let Some(row) = primary {
        assert_eq!(row.classes, &["bg-accent", "text-accent-content"]);
    }

    let destructive = role_row("emphasis", "destructive");
    assert!(destructive.is_some());
    if let Some(row) = destructive {
        assert_eq!(row.classes, &["text-danger", "border-danger"]);
    }

    let overlay = role_row("elevation", "elevation-overlay");
    assert!(overlay.is_some());
    if let Some(row) = overlay {
        assert_eq!(row.classes, &["shadow-lg"]);
    }

    assert!(role_row("tone", "nonexistent-token").is_none());
    assert!(role_row("unknown-prop", "primary").is_none());
}

#[test]
fn spacing_class_generates_pad_and_gap_utilities_only_for_canonical_tokens() {
    for token in SPACING_TOKENS {
        assert_eq!(spacing_class("pad", token), Some(format!("p-{token}")));
        assert_eq!(spacing_class("gap", token), Some(format!("gap-{token}")));
        assert_eq!(spacing_class("density", token), None);
        assert_eq!(spacing_class("tone", token), None);
        assert_eq!(spacing_class("", token), None);
    }

    for invalid in [
        "space-9",
        "space-10",
        "space-01",
        "space--1",
        "space-+1",
        "space-",
        "space-a",
        "p-space-1",
        "",
    ] {
        assert_eq!(spacing_class("pad", invalid), None);
        assert_eq!(spacing_class("gap", invalid), None);
    }
}
