//! Integration contract tests for `id-platform-gopher` RFC 1436 dot-stuffing,
//! empty `GopherRegistry` lifecycle, and Gopher-to-HTML compatibility rendering
//! (`Refs #5849`, `Refs #5855`).

use id_platform_gopher::{
    GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html, unstuff_gopher_text,
};

#[test]
fn gopher_dot_stuffing_round_trips_lines_starting_with_period() {
    let input = "hello\n.dotline\n..double\nplain";
    let stuffed = dot_stuff_gopher_text(input);
    assert!(stuffed.contains("..dotline"));
    assert!(stuffed.ends_with(".\r\n"));

    let restored = unstuff_gopher_text(&stuffed);
    assert!(restored.is_some());
    if let Some(text) = restored {
        assert!(text.contains(".dotline"));
        assert!(text.contains("..double"));
    }
}

#[test]
fn empty_gopher_registry_and_compat_html_behave_deterministically() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("demo"));
    assert!(registry.app_ids().is_empty());
    assert!(!registry.unregister("demo"));

    let root = registry.dispatch_selector("", "example.org", 70);
    assert!(root.ends_with(".\r\n"));

    let menu = "iWelcome to Roc\t\texample.org\t70\r\n1Home\t/home\texample.org\t70\r\n.\r\n";
    let html = gopher_menu_to_compat_html("demo", menu);
    assert!(html.contains("Welcome to Roc"));
    assert!(html.contains("Home"));
}
