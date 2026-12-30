#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::web_table::{
    ELEMENT_ROWS, ROLE_ROWS, alert_role, element_row, field_input_type, role_row, spacing_class,
    variant_tag,
};

#[test]
fn web_table_rows_resolve_consistently() {
    assert!(!ELEMENT_ROWS.is_empty());
    assert!(!ROLE_ROWS.is_empty());

    for row in ELEMENT_ROWS {
        let found = element_row(row.kind).unwrap();
        assert_eq!(found.tag, row.tag);
    }
    for row in ROLE_ROWS {
        let found = role_row(row.property, row.token).unwrap();
        assert_eq!(found.classes, row.classes);
    }
    assert!(element_row("not-a-kind").is_none());
    assert!(role_row("not-a-prop", "not-a-token").is_none());
}

#[test]
fn web_table_variant_and_helper_lookups_return_expected_values() {
    assert!(!alert_role(None).is_empty());
    assert!(!alert_role(Some("error")).is_empty());
    assert!(field_input_type(Some("not-a-variant")).is_none());
    assert!(variant_tag("not-a-kind", Some("primary")).is_none());
    assert!(spacing_class("not-a-spacing-prop", "md").is_none());
}
