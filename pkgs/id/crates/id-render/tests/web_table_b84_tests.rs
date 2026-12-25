#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::web_table` (Refs #10192).

use id_render::web_table::{
    ELEMENT_ROWS, ROLE_ROWS, alert_role, element_row, role_row, spacing_class,
};

#[test]
fn web_table_element_rows_map_document_to_html() {
    assert!(!ELEMENT_ROWS.is_empty());
    let doc = element_row("document").expect("document row");
    assert_eq!(doc.tag, "html");
    assert_eq!(doc.role_attr, None);
    assert!(element_row("nonexistent-element").is_none());
}

#[test]
fn web_table_role_rows_map_surface_base_and_alert_roles() {
    assert!(!ROLE_ROWS.is_empty());
    let surface = role_row("tone", "surface-base").expect("surface-base row");
    assert!(surface.classes.contains(&"bg-surface-base"));
    assert_eq!(alert_role(Some("error")), "alert");
    assert_ne!(alert_role(None), "alert");
}

#[test]
fn web_table_spacing_class_handles_valid_and_invalid_tokens() {
    assert!(spacing_class("pad", "space-4").is_some());
    assert!(spacing_class("gap", "space-2").is_some());
    assert!(spacing_class("pad", "invalid").is_none());
}
