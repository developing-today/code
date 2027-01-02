//! Contract tests for `id_render::web_table` data-driven DOM and utility mappings (Refs #5851).

use std::collections::BTreeSet;

use id_render::web_table::{
    ELEMENT_ROWS, ROLE_ROWS, alert_role, element_row, field_input_type, role_row, spacing_class,
    variant_tag,
};

#[test]
fn element_rows_have_unique_non_empty_kinds_and_tags_with_round_trip_lookup() {
    let mut seen_kinds = BTreeSet::new();
    for row in ELEMENT_ROWS {
        assert!(
            seen_kinds.insert(row.kind),
            "duplicate web element kind: {}",
            row.kind
        );
        assert!(!row.kind.is_empty());
        assert!(!row.tag.is_empty());
        if let Some(role) = row.role_attr {
            assert!(!role.is_empty());
        }
        assert_eq!(element_row(row.kind), Some(row));
    }
    assert_eq!(element_row("nonexistent-element-kind"), None);
}

#[test]
fn aria_role_bearing_elements_preserve_canonical_landmarks() {
    let expected = [
        ("menu", "div", Some("menu")),
        ("menu-item", "div", Some("menuitem")),
        ("toolbar", "div", Some("toolbar")),
        ("tabs", "div", Some("tablist")),
        ("tab", "button", Some("tab")),
        ("note", "div", Some("note")),
        ("split", "div", Some("group")),
        ("status-bar", "footer", Some("status")),
        ("embed-slot", "section", Some("region")),
    ];
    for (kind, tag, role) in expected {
        let row = element_row(kind);
        assert!(row.is_some(), "missing expected web element row: {kind}");
        if let Some(row) = row {
            assert_eq!(row.tag, tag);
            assert_eq!(row.role_attr, role);
        }
    }
}

#[test]
fn variant_tag_and_field_input_type_cover_all_spec_variants_and_reject_invalid() {
    for (level, tag) in [
        ("1", "h1"),
        ("2", "h2"),
        ("3", "h3"),
        ("4", "h4"),
        ("5", "h5"),
        ("6", "h6"),
    ] {
        assert_eq!(variant_tag("heading", Some(level)), Some(tag));
    }
    for invalid in ["0", "7", "h1", ""] {
        assert_eq!(variant_tag("heading", Some(invalid)), None);
    }
    assert_eq!(variant_tag("heading", None), None);

    assert_eq!(variant_tag("list", Some("unordered")), Some("ul"));
    assert_eq!(variant_tag("list", Some("ordered")), Some("ol"));
    assert_eq!(variant_tag("list", Some("description")), Some("dl"));
    assert_eq!(variant_tag("list", Some("numbered")), None);

    for kind in ["text", "password", "number", "date", "checkbox", "file"] {
        assert_eq!(variant_tag("field", Some(kind)), Some("input"));
        assert_eq!(field_input_type(Some(kind)), Some(kind));
    }
    assert_eq!(variant_tag("field", Some("choice")), Some("select"));
    assert_eq!(field_input_type(Some("choice")), None);
    assert_eq!(field_input_type(None), None);

    for pref in ["toggle", "text", "number"] {
        assert_eq!(variant_tag("preference", Some(pref)), Some("input"));
    }
    assert_eq!(variant_tag("preference", Some("choice")), Some("select"));
    assert_eq!(variant_tag("preference", Some("slider")), None);

    assert_eq!(variant_tag("cell", Some("header")), Some("th"));
    assert_eq!(variant_tag("cell", Some("data")), Some("td"));
    assert_eq!(variant_tag("cell", Some("footer")), None);

    assert_eq!(variant_tag("alert", Some("error")), Some("div"));
    assert_eq!(variant_tag("alert", Some("info")), Some("div"));
    assert_eq!(variant_tag("alert", None), None);
}

#[test]
fn alert_role_distinguishes_assertive_error_from_polite_status() {
    assert_eq!(alert_role(Some("error")), "alert");
    for polite in [
        Some("warning"),
        Some("info"),
        Some("success"),
        Some(""),
        None,
    ] {
        assert_eq!(alert_role(polite), "status");
    }
}

#[test]
fn role_rows_and_spacing_class_enforce_closed_v1_utility_contract() {
    let mut seen_roles = BTreeSet::new();
    for row in ROLE_ROWS {
        assert!(
            seen_roles.insert((row.property, row.token)),
            "duplicate web role row ({}, {})",
            row.property,
            row.token
        );
        assert!(
            !row.classes.is_empty(),
            "role row ({}, {}) must emit at least one utility",
            row.property,
            row.token
        );
        for class_name in row.classes {
            assert!(!class_name.is_empty());
        }
        assert_eq!(role_row(row.property, row.token), Some(row));
    }
    assert_eq!(role_row("tone", "not-a-role"), None);

    for n in 0..=8u8 {
        let token = format!("space-{n}");
        assert_eq!(spacing_class("pad", &token), Some(format!("p-space-{n}")));
        assert_eq!(spacing_class("gap", &token), Some(format!("gap-space-{n}")));
        assert_eq!(spacing_class("margin", &token), None);
    }
    for bad in ["space-9", "space-10", "space-00", "space-", "space-a", "0"] {
        assert_eq!(spacing_class("pad", bad), None);
        assert_eq!(spacing_class("gap", bad), None);
    }
}
