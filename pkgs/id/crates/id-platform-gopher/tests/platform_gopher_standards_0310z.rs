//! Core Roc platform standards tests for `id-platform-gopher` covering RFC
//! 1436 dot-stuffing, sorted registry lifecycle, and Gopher-to-HTML
//! compatibility rendering (Refs #5781, #13403).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoGopherApp;

impl GopherAppDriver for EchoGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector} query={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn gopher_dot_stuffing_handles_empty_leading_dots_and_crlf_normalization() {
    assert_eq!(dot_stuff_gopher_text(""), "\r\n.\r\n");
    assert_eq!(unstuff_gopher_text("\r\n.\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));

    let tricky = ".\n..\n...\nnormal line";
    let stuffed = dot_stuff_gopher_text(tricky);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(stuffed.starts_with("..\r\n...\r\n....\r\n"));
    assert_eq!(unstuff_gopher_text(&stuffed), Some(tricky.to_owned()));

    assert_eq!(unstuff_gopher_text("unterminated body"), None);
}

#[test]
fn gopher_registry_sorting_unregister_and_compat_html_rendering() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());

    registry.register("zebra", Arc::new(EchoGopherApp));
    registry.register("alpha", Arc::new(EchoGopherApp));
    registry.register("middle", Arc::new(EchoGopherApp));

    assert_eq!(registry.len(), 3);
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "middle".to_owned(), "zebra".to_owned()]
    );

    let root = registry.dispatch_selector("", "gopher.example", 70);
    assert!(root.ends_with(".\r\n"));
    assert!(root.contains("alpha"));
    assert!(root.contains("middle"));
    assert!(root.contains("zebra"));

    assert!(registry.unregister("middle"));
    assert!(!registry.contains("middle"));
    assert_eq!(registry.len(), 2);

    let menu = render_view_as_gopher("alpha", "Welcome to Alpha", "gopher.example", 70);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("Welcome to Alpha"));

    let html = gopher_menu_to_compat_html("alpha", &menu);
    assert!(html.contains("Welcome to Alpha"));
}
