//! RFC 1436 Gopher platform dot-stuffing, registry lifecycle, and
//! menu-to-HTML compatibility lowering tests for `id_platform_gopher`.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoGopherApp;

impl GopherAppDriver for EchoGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("Selector: {selector}\nQuery: {q}"),
            None => format!("Selector: {selector}"),
        }
    }
}

#[test]
fn dot_stuffing_roundtrips_leading_dots_and_terminates_cleanly() {
    let raw = "first line\n.leading dot\n..double dot\nlast line";
    let stuffed = dot_stuff_gopher_text(raw);
    assert!(stuffed.ends_with(".\r\n"));
    assert!(stuffed.contains("..leading dot\r\n"));
    assert!(stuffed.contains("...double dot\r\n"));

    let restored = unstuff_gopher_text(&stuffed);
    assert_eq!(restored.as_deref(), Some(raw));

    // Missing RFC 1436 terminator returns None.
    assert_eq!(unstuff_gopher_text("unterminated\r\n"), None);
}

#[test]
fn registry_lifecycle_and_selector_dispatch_handle_queries_and_html_compat() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("echo"));

    registry.register("echo", Arc::new(EchoGopherApp));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 1);
    assert!(registry.contains("echo"));
    assert_eq!(registry.app_ids(), vec![String::from("echo")]);

    let root_menu = registry.dispatch_selector("", "localhost", 70);
    assert!(root_menu.ends_with(".\r\n"));
    assert!(root_menu.contains("echo"));

    let query_menu = registry.dispatch_selector("/echo/search\troc-parity", "localhost", 70);
    assert!(query_menu.ends_with(".\r\n"));
    assert!(query_menu.contains("roc-parity"));

    let rendered = render_view_as_gopher("echo", "Hello Gopher\nLine two", "localhost", 70);
    assert!(rendered.ends_with(".\r\n"));

    let compat_html = gopher_menu_to_compat_html("echo", &rendered);
    assert!(compat_html.contains('<'));
    assert!(compat_html.contains("Hello Gopher"));

    assert!(registry.unregister("echo"));
    assert!(!registry.unregister("echo"));
    assert!(registry.is_empty());
}
