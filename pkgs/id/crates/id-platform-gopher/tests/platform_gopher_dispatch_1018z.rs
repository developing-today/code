//! Additive integration tests for `id-platform-gopher` built-in selectors,
//! IPv6 URL host formatting, search filtering, and compat HTML lowering.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoGopherApp;

impl GopherAppDriver for EchoGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("echo selector={selector} query={q}"),
            None => format!("echo selector={selector}"),
        }
    }
}

#[test]
fn builtin_doc_and_apps_and_ipv6_root_menu_formatting() {
    let registry = GopherRegistry::new();

    // Empty /apps directory reports no apps registered and ends with RFC 1436 terminator.
    let empty_apps = registry.dispatch_selector("/apps", "gopher.test", 70);
    assert!(empty_apps.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(empty_apps.ends_with(".\r\n"));

    // Built-in /doc/1 is dot-stuffed and round-trips through unstuff_gopher_text.
    let doc1 = registry.dispatch_selector("/doc/1", "gopher.test", 70);
    assert!(doc1.ends_with("\r\n.\r\n"));
    assert!(doc1.contains("\r\n..leading-dot\r\n"));
    let decoded = unstuff_gopher_text(&doc1);
    assert!(decoded.is_some());
    if let Some(plain) = decoded {
        assert!(plain.contains("\n.leading-dot\n"));
        assert_eq!(dot_stuff_gopher_text(&plain), doc1);
    }

    // IPv6 host addresses are bracketed in the root hWeb Gateway URL.
    let ipv6_root = registry.dispatch_selector("/", "::1", 7070);
    assert!(ipv6_root.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(ipv6_root.ends_with(".\r\n"));
}

#[test]
fn search_selector_handles_empty_and_case_insensitive_queries() {
    let registry = GopherRegistry::new();
    registry.register("NotesApp", Arc::new(EchoGopherApp));
    registry.register("CanvasTool", Arc::new(EchoGopherApp));

    // /search without query renders the search instructions and registered apps.
    let prompt_menu = registry.dispatch_selector("/search", "gopher.test", 70);
    assert!(prompt_menu.contains("iSearch Apps (send /search with tab-delimited query)"));
    assert!(prompt_menu.contains("1NotesApp\t/apps/NotesApp\tgopher.test\t70\r\n"));
    assert!(prompt_menu.ends_with(".\r\n"));

    // Tab-delimited query filters case-insensitively and emits a Match entry.
    let filtered = registry.dispatch_selector("/search\tnotes", "gopher.test", 70);
    assert!(filtered.contains("iSearch results for: notes"));
    assert!(filtered.contains("1NotesApp\t/apps/NotesApp\tgopher.test\t70\r\n"));
    assert!(!filtered.contains("1CanvasTool\t/apps/CanvasTool"));
    assert!(filtered.contains("0Match: notes\t/doc/1\tgopher.test\t70\r\n"));
    assert!(filtered.ends_with(".\r\n"));
}

#[test]
fn app_dispatch_unknown_selector_and_compat_html_lowering() {
    let registry = GopherRegistry::new();
    registry.register("notes", Arc::new(EchoGopherApp));

    let app_menu = registry.dispatch_selector("/apps/notes/item/42\tfind", "gopher.test", 70);
    assert!(app_menu.contains("echo selector=/item/42 query=find"));
    assert!(app_menu.ends_with(".\r\n"));

    let missing = registry.dispatch_selector("/no-such-selector", "gopher.test", 70);
    assert!(missing.starts_with("3Unknown selector: /no-such-selector\tfake\t(NULL)\t0\r\n"));
    assert!(missing.ends_with(".\r\n"));

    let rendered = render_view_as_gopher("notes", "Plain body line", "gopher.test", 70);
    assert!(rendered.contains("inotes\tfake\t(NULL)\t0\r\n"));
    assert!(rendered.contains("iPlain body line\tfake\t(NULL)\t0\r\n"));

    let compat_html = gopher_menu_to_compat_html(
        "notes",
        concat!(
            "iWelcome\tfake\t(NULL)\t0\r\n",
            "1Items\t/items\tgopher.test\t70\r\n",
            "hExternal\tURL:https://example.org/\tgopher.test\t70\r\n",
            "3Error Banner\tfake\t(NULL)\t0\r\n",
            ".\r\n",
        ),
    );
    assert!(compat_html.contains("Welcome"));
    assert!(compat_html.contains("/compat/gopher/notes/items"));
    assert!(compat_html.contains("https://example.org/"));
    assert!(compat_html.contains("Error Banner"));
}
