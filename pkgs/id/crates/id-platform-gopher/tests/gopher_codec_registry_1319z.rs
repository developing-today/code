//! Contract tests for `id-platform-gopher` RFC 1436 §3.6 dot-stuffing codec
//! and `GopherRegistry` app registration, listing, and selector dispatch.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector};query={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_leading_dots_tabs_and_empty_text() {
    let empty_encoded = dot_stuff_gopher_text("");
    assert_eq!(empty_encoded, ".\r\n");
    assert_eq!(unstuff_gopher_text(&empty_encoded), Some(String::new()));

    let sample = ".leading\n..double\nplain\twith\ttabs\n.\nlast";
    let encoded = dot_stuff_gopher_text(sample);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.starts_with("..leading\r\n...double\r\n"));
    assert_eq!(unstuff_gopher_text(&encoded), Some(sample.to_owned()));

    // Control characters other than tab are stripped on encode.
    let dirty = "ok\x1b[31mred\x07\n.dot";
    let cleaned = dot_stuff_gopher_text(dirty);
    assert!(!cleaned.contains('\x1b'));
    assert!(!cleaned.contains('\x07'));
    assert_eq!(
        unstuff_gopher_text(&cleaned),
        Some("ok[31mred\n.dot".to_owned())
    );

    // Missing RFC 1436 terminator is rejected by unstuff.
    assert_eq!(unstuff_gopher_text("hello\r\n"), None);
    assert_eq!(unstuff_gopher_text(""), None);
}

#[test]
fn registry_tracks_sorted_app_ids_lifecycle_and_root_menu_dispatch() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("notes"));
    assert!(registry.app_ids().is_empty());

    registry.register("z-app", Arc::new(EchoDriver));
    registry.register("a-app", Arc::new(EchoDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("a-app"));
    assert_eq!(
        registry.app_ids(),
        vec!["a-app".to_owned(), "z-app".to_owned()]
    );

    // Root selector emits RFC 1436 menu terminated with .\r\n.
    let root_menu = registry.dispatch_selector("", "localhost", 70);
    assert!(root_menu.ends_with(".\r\n"));
    assert!(root_menu.contains("id Gopher Platform"));

    // IPv6 host formatting & control-char sanitization in host do not break termination.
    let ipv6_menu = registry.dispatch_selector("/", "::1", 7070);
    assert!(ipv6_menu.ends_with(".\r\n"));

    // Unregistering returns true once and false on repeat.
    assert!(registry.unregister("a-app"));
    assert!(!registry.unregister("a-app"));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.app_ids(), vec!["z-app".to_owned()]);
}
