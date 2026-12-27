//! RFC 1436 dot-stuffing round-trip, Gopher registry lifecycle, selector
//! dispatch, and web-compat HTML parity tests for `id-platform-gopher`
//! (Refs #5855).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct SelectorEchoApp;

impl GopherAppDriver for SelectorEchoApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("sel={selector};q={q}"),
            None => format!("sel={selector}"),
        }
    }
}

#[test]
fn gopher_dot_stuff_and_unstuff_round_trip_preserves_leading_dots() {
    let original = "first line\n.dot-prefixed\n..double-dot\nlast line";
    let stuffed = dot_stuff_gopher_text(original);
    assert!(stuffed.contains("..dot-prefixed"));
    assert!(stuffed.contains("...double-dot"));

    let unstuffed = unstuff_gopher_text(&stuffed);
    assert_eq!(unstuffed.as_deref(), Some(original));
}

#[test]
fn gopher_registry_lifecycle_register_lookup_list_and_unregister() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("roc-gopher"));

    reg.register("roc-gopher", Arc::new(SelectorEchoApp));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 1);
    assert!(reg.contains("roc-gopher"));
    assert_eq!(reg.app_ids(), vec!["roc-gopher".to_owned()]);

    let menu = reg.dispatch_selector("/roc-gopher/index\tsearch-term\r\n", "localhost", 70);
    assert!(menu.contains("sel=/index"));
    assert!(menu.contains("q=search-term"));

    assert!(reg.unregister("roc-gopher"));
    assert!(!reg.unregister("roc-gopher"));
    assert!(reg.is_empty());
}

#[test]
fn gopher_view_rendering_and_web_compat_html_preserve_content() {
    let menu = render_view_as_gopher("roc-gopher", "Gopher parity text", "localhost", 70);
    assert!(menu.contains("Gopher parity text"));

    let html = gopher_menu_to_compat_html("roc-gopher", &menu);
    assert!(html.contains("Gopher parity text"));
}
