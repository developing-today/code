//! RFC 1436 Gopher dot-stuffing, registry, and compat HTML contract tests.
#![allow(missing_docs)]

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct NoteDriver;

impl GopherAppDriver for NoteDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("sel={selector} q={q}"),
            None => format!("sel={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_leading_dots_and_require_sentinel() {
    let original = "Header\n.leading\n..double\nplain\twith\ttab";
    let encoded = dot_stuff_gopher_text(original);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading\r\n"));
    assert!(encoded.contains("\r\n...double\r\n"));

    let decoded = unstuff_gopher_text(&encoded);
    assert_eq!(decoded.as_deref(), Some(original));

    assert_eq!(unstuff_gopher_text(".\r\n").as_deref(), Some(""));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
}

#[test]
fn registry_tracks_apps_and_dispatches_selectors() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);

    registry.register("notes", Arc::new(NoteDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 1);
    assert!(registry.contains("notes"));
    assert_eq!(registry.app_ids(), vec!["notes".to_owned()]);

    // Apps are mounted under /apps/<id>/ on current main (root menu links
    // there); the old /app/<id> prefix no longer routes.
    let menu = registry.dispatch_selector("/apps/notes/list\tsearch-term", "localhost", 7070);
    assert!(menu.contains("sel=/list"));
    assert!(menu.contains("q=search-term"));
    assert!(menu.ends_with(".\r\n"));

    assert!(registry.unregister("notes"));
    assert!(!registry.unregister("notes"));
    assert!(registry.is_empty());
}

#[test]
fn gopher_render_and_compat_html_emit_structured_output() {
    let menu = render_view_as_gopher("demo", "Welcome to Gopher\nSecond line", "localhost", 70);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("Welcome to Gopher"));

    let html = gopher_menu_to_compat_html("demo", &menu);
    assert!(html.contains("Welcome to Gopher"));
}
