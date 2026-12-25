#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::native_table` (Refs #10192).

use id_render::native_table::{
    CONTROL_ROWS, PLATFORMS, ROLE_ROWS, control_row, is_platform, role_row, spacing_rendering,
};

#[test]
fn native_table_recognizes_exact_three_platforms() {
    assert_eq!(PLATFORMS, &["mac", "windows", "gnome"]);
    assert!(is_platform("mac"));
    assert!(is_platform("windows"));
    assert!(is_platform("gnome"));
    assert!(!is_platform("web"));
    assert!(!is_platform("gui"));
}

#[test]
fn native_table_control_rows_cover_document_across_all_platforms() {
    assert!(!CONTROL_ROWS.is_empty());
    let doc_row = control_row("document").expect("document row");
    assert_eq!(doc_row.control_on("mac"), "window");
    assert_eq!(doc_row.control_on("windows"), "window");
    assert_eq!(doc_row.control_on("gnome"), "window");
    assert!(control_row("nonexistent-kind").is_none());
}

#[test]
fn native_table_role_rows_and_spacing_rendering_work() {
    assert!(!ROLE_ROWS.is_empty());
    let surface = role_row("tone", "surface-base").expect("surface-base row");
    assert!(surface.rendering_on("mac").is_some());
    assert!(surface.rendering_on("windows").is_some());
    assert!(surface.rendering_on("gnome").is_some());

    assert!(spacing_rendering("pad", "space-4", "mac").is_some());
    assert!(spacing_rendering("tone", "space-4", "mac").is_none());
}
