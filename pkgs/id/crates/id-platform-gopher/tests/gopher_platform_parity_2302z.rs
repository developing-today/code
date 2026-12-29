//! Cross-platform parity tests for `id-platform-gopher` RFC 1436 menu lowering,
//! web-compat HTML gateway rendering, dot-stuffing, and selector dispatch.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct NotesGopherDriver;

impl GopherAppDriver for NotesGopherDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("sel={selector} q={q}"),
            None => format!("sel={selector}"),
        }
    }
}

#[test]
fn render_view_as_gopher_and_compat_html_preserve_items_and_links() {
    let menu = render_view_as_gopher("roc-notes", "Line one\nLine two", "gopher.test", 70);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("iroc-notes\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iLine one\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iLine two\tfake\t(NULL)\t0\r\n"));

    let custom_menu = concat!(
        "iWelcome to Roc\tfake\t(NULL)\t0\r\n",
        "1Submenu\t/apps/roc-notes/sub\tgopher.test\t70\r\n",
        "0Readme\t/apps/roc-notes/readme\tgopher.test\t70\r\n",
        "hExternal\tURL:https://example.org/roc\tgopher.test\t70\r\n",
        ".\r\n"
    );
    let html = gopher_menu_to_compat_html("roc-notes", custom_menu);
    assert!(html.contains("Welcome to Roc"));
    assert!(html.contains("/compat/gopher/roc-notes/apps/roc-notes/sub"));
    assert!(html.contains("/compat/gopher/roc-notes/apps/roc-notes/readme"));
    assert!(html.contains("https://example.org/roc"));
}

#[test]
fn gopher_dot_stuffing_preserves_empty_and_dot_prefixed_lines() {
    let text = ".\n..\nnormal line\n.end";
    let stuffed = dot_stuff_gopher_text(text);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert_eq!(unstuff_gopher_text(&stuffed), Some(text.to_owned()));
    assert_eq!(unstuff_gopher_text("not terminated"), None);
}

#[test]
fn gopher_registry_dispatches_app_selectors_and_queries() {
    let registry = GopherRegistry::new();
    registry.register("notes", Arc::new(NotesGopherDriver));
    assert!(registry.contains("notes"));
    assert_eq!(registry.len(), 1);

    let root = registry.dispatch_selector("", "gopher.test", 70);
    assert!(root.contains("notes"));
    assert!(root.ends_with(".\r\n"));

    let app_resp = registry.dispatch_selector("/apps/notes/item\tsearch-term", "gopher.test", 70);
    assert!(app_resp.ends_with(".\r\n"));
    assert!(app_resp.contains("search-term"));
}
