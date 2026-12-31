//! Contract tests for `id-platform-gopher` RFC 1436 §3.6 dot-stuffing,
//! `GopherRegistry` lifecycle, selector dispatch, and HTML gateway lowering
//! (Refs #18621).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("sel={selector} query={q}"),
            None => format!("sel={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_leading_dots_and_require_terminator() {
    let input = "first\n.dot\n..double\n\tindented\nlast";
    let stuffed = dot_stuff_gopher_text(input);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(stuffed.contains("\r\n..dot\r\n"));
    assert!(stuffed.contains("\r\n...double\r\n"));
    assert_eq!(unstuff_gopher_text(&stuffed).as_deref(), Some(input));

    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n").as_deref(), Some(""));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
}

#[test]
fn registry_lifecycle_sorts_app_ids_and_unregisters_cleanly() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("zeta"));

    reg.register("zeta", Arc::new(EchoDriver));
    reg.register("alpha", Arc::new(EchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn dispatch_selector_handles_root_ipv6_apps_doc_search_driver_and_unknown() {
    let reg = GopherRegistry::new();
    reg.register("notes", Arc::new(EchoDriver));

    // Root menu bracketizes IPv6 host in URL: line and lists registered apps.
    let root = reg.dispatch_selector("", "::1", 7070);
    assert!(root.contains("URL:http://[::1]:7070/"));
    assert!(root.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(root.ends_with(".\r\n"));

    // /apps directory lists registered apps.
    let apps = reg.dispatch_selector("/apps", "localhost", 70);
    assert!(apps.contains("1notes\t/apps/notes\tlocalhost\t70\r\n"));
    assert!(apps.ends_with(".\r\n"));

    // /doc/1 returns dot-stuffed RFC 1436 document that unstuffs cleanly.
    let doc1 = reg.dispatch_selector("/doc/1", "localhost", 70);
    let unstuffed = unstuff_gopher_text(&doc1);
    assert!(
        unstuffed
            .as_deref()
            .is_some_and(|s| s.contains(".leading-dot"))
    );

    // /search with tab-delimited query matches case-insensitively.
    let search = reg.dispatch_selector("/search\tNOTES", "localhost", 70);
    assert!(search.contains("iSearch results for: NOTES\t"));
    assert!(search.contains("1notes\t/apps/notes\tlocalhost\t70\r\n"));

    // App driver dispatch forwards sub-selector and optional tab query.
    let app_resp = reg.dispatch_selector("/apps/notes/item\thello", "localhost", 70);
    assert!(app_resp.contains("isel=/item query=hello\t"));
    assert!(app_resp.ends_with(".\r\n"));

    // Unknown selector yields RFC 1436 type-3 error item.
    let unknown = reg.dispatch_selector("/apps/missing", "localhost", 70);
    assert!(unknown.starts_with("3Unknown selector: /apps/missing\t"));
    assert!(unknown.ends_with(".\r\n"));
}

#[test]
fn render_view_and_compat_html_gateway_produce_valid_outputs() {
    let menu = render_view_as_gopher("demo", "line one\nline two", "localhost", 70);
    assert!(menu.contains("idemo\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iline one\tfake\t(NULL)\t0\r\n"));
    assert!(menu.ends_with(".\r\n"));

    let html = gopher_menu_to_compat_html("demo", &menu);
    assert!(html.contains("demo"));
    assert!(html.contains("line one"));
}
