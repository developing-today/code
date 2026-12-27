//! Integration tests for `id-platform-gopher` RFC 1436 dot-stuffing and registry parity.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct StaticGopherApp;

impl GopherAppDriver for StaticGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector} query={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn gopher_dot_stuffing_round_trips_leading_dots_and_rejects_unterminated_input() {
    let source = "Header line\n.leading dot\n..double dot\nplain\twith\ttabs";
    let encoded = dot_stuff_gopher_text(source);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading dot\r\n"));
    assert!(encoded.contains("\r\n...double dot\r\n"));

    assert_eq!(unstuff_gopher_text(&encoded), Some(source.to_owned()));
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
}

#[test]
fn gopher_registry_manages_sorted_apps_and_dispatches_root_menu() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("zeta"));

    registry.register("zeta", Arc::new(StaticGopherApp));
    registry.register("alpha", Arc::new(StaticGopherApp));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );

    let root_menu = registry.dispatch_selector("", "example.test", 70);
    assert!(root_menu.ends_with(".\r\n"));
    assert!(root_menu.contains("id Gopher Platform"));
    assert!(root_menu.contains("alpha"));
    assert!(root_menu.contains("zeta"));

    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.app_ids(), vec!["zeta".to_owned()]);
}
