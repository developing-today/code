//! Regression tests for RFC 1436 §3.6 dot-stuffing and `GopherRegistry`
//! selector dispatch in `id-platform-gopher` (#5855, #18621).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector}\nquery={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_round_trip_and_strip_non_tab_control_bytes() {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);

    let input = "hello\tworld\n.leading\n..double\nplain\x1b[31mred\x07";
    let encoded = dot_stuff_gopher_text(input);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(!encoded.contains('\x1b'));
    assert!(!encoded.contains('\x07'));
    assert!(encoded.contains("..leading\r\n"));
    assert!(encoded.contains("...double\r\n"));

    let decoded = unstuff_gopher_text(&encoded);
    assert_eq!(
        decoded.as_deref(),
        Some("hello\tworld\n.leading\n..double\nplain[31mred")
    );
}

#[test]
fn gopher_registry_tracks_sorted_apps_and_dispatches_menus_and_doc() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("weather"));

    registry.register("zeta", Arc::new(EchoDriver));
    registry.register("alpha", Arc::new(EchoDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );

    // Root menu includes the #18621 standalone-surface notice and registered apps.
    let root_menu = registry.dispatch_selector("/", "gopher.local", 70);
    assert!(root_menu.ends_with(".\r\n"));
    assert!(root_menu.contains("Standalone app surface - not a world session"));
    assert!(root_menu.contains("1alpha\t/apps/alpha\tgopher.local\t70\r\n"));
    assert!(root_menu.contains("1zeta\t/apps/zeta\tgopher.local\t70\r\n"));

    // Built-in /doc/1 is dot-stuffed and round-trips cleanly.
    let doc1 = registry.dispatch_selector("/doc/1", "gopher.local", 70);
    assert!(doc1.ends_with("\r\n.\r\n"));
    assert!(doc1.contains("..leading-dot\r\n"));
    assert!(unstuff_gopher_text(&doc1).is_some_and(|s| s.contains(".leading-dot")));

    // Unregistering returns true once, then false.
    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.app_ids(), vec!["zeta".to_owned()]);
}
