//! Integration tests for `id_platform_gopher` RFC 1436 dot-stuffing,
//! registry lifecycle, selector dispatch, and HTML web-compat lowering.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector} query={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_preserve_leading_dots_and_strip_controls() {
    let input = "hello\n.leading\n..double\nplain\tcol\nwith\x1bescape";
    let stuffed = dot_stuff_gopher_text(input);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(!stuffed.contains('\x1b'));
    assert!(stuffed.contains("..leading\r\n"));
    assert!(stuffed.contains("...double\r\n"));

    let restored = unstuff_gopher_text(&stuffed);
    assert_eq!(
        restored.as_deref(),
        Some("hello\n.leading\n..double\nplain\tcol\nwithescape")
    );

    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
}

#[test]
fn registry_lifecycle_dispatch_and_compat_html_lowering() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);

    registry.register("notes", Arc::new(EchoDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 1);
    assert!(registry.contains("notes"));
    assert_eq!(registry.app_ids(), vec!["notes".to_owned()]);

    let menu = registry.dispatch_selector("/notes\tsearch-term", "gopher.local", 70);
    assert!(menu.contains("search-term"));

    let html = gopher_menu_to_compat_html("notes", &menu);
    assert!(html.contains("<!doctype html>") || html.contains("<html"));

    assert!(registry.unregister("notes"));
    assert!(!registry.unregister("notes"));
    assert!(registry.is_empty());
}
