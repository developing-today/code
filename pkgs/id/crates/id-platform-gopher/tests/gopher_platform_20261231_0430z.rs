//! Contract tests for `id_platform_gopher` RFC 1436 dot-stuffing,
//! registry dispatch, and web-compat HTML gateway (#18621).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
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
fn dot_stuffing_round_trips_leading_dots_and_strips_control_chars() {
    let raw = "hello\n.\n.leading\n..double\nkeep\ttab\x07bell\x1b[31m";
    let stuffed = dot_stuff_gopher_text(raw);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(stuffed.contains("\r\n..\r\n"));
    assert!(stuffed.contains("\r\n..leading\r\n"));
    assert!(stuffed.contains("\r\n...double\r\n"));
    assert!(!stuffed.contains('\x07'));
    assert!(!stuffed.contains('\x1b'));

    let decoded = unstuff_gopher_text(&stuffed);
    assert_eq!(
        decoded.as_deref(),
        Some("hello\n.\n.leading\n..double\nkeep\ttabbell[31m")
    );

    assert_eq!(unstuff_gopher_text(".\r\n").as_deref(), Some(""));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
}

#[test]
fn registry_lifecycle_and_sorted_app_ids() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("zeta"));

    reg.register("zeta", Arc::new(EchoDriver));
    reg.register("alpha", Arc::new(EchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(
        reg.app_ids(),
        vec![String::from("alpha"), String::from("zeta")]
    );

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.app_ids(), vec![String::from("zeta")]);
}

#[test]
fn dispatch_selector_root_ipv6_apps_search_doc_and_custom_driver() {
    let reg = GopherRegistry::new();
    let empty_apps = reg.dispatch_selector("/apps", "localhost", 7070);
    assert!(empty_apps.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(empty_apps.ends_with(".\r\n"));

    reg.register("notes", Arc::new(EchoDriver));
    reg.register("arcade", Arc::new(EchoDriver));

    // Root menu includes #18621 non-world surface declaration and bracketed IPv6 web URL.
    let root = reg.dispatch_selector("/", "::1", 7070);
    assert!(root.contains("Standalone app surface - not a world session"));
    assert!(root.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(root.contains("1arcade\t/apps/arcade\t::1\t7070\r\n"));
    assert!(root.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(root.ends_with(".\r\n"));

    // Built-in /doc/1 is dot-stuffed plain text.
    let doc1 = reg.dispatch_selector("/doc/1", "localhost", 7070);
    let doc1_plain = unstuff_gopher_text(&doc1);
    assert!(
        doc1_plain
            .as_deref()
            .is_some_and(|s| s.contains(".leading-dot"))
    );

    // Type-7 search filters registered apps case-insensitively.
    let search_hit = reg.dispatch_selector("/search\tARC", "localhost", 7070);
    assert!(search_hit.contains("iSearch results for: ARC\tfake\t(NULL)\t0\r\n"));
    assert!(search_hit.contains("1arcade\t/apps/arcade\tlocalhost\t7070\r\n"));
    assert!(!search_hit.contains("1notes\t/apps/notes"));

    // App sub-selector + query dispatch forwards to GopherAppDriver.
    let app_resp = reg.dispatch_selector("/apps/notes/item/42\tfindme", "localhost", 7070);
    assert!(app_resp.contains("inotes\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.contains("iselector=/item/42\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.contains("iquery=findme\tfake\t(NULL)\t0\r\n"));

    // Unknown selector returns RFC 1436 error item type '3'.
    let unknown = reg.dispatch_selector("/apps/missing/page", "localhost", 7070);
    assert!(unknown.starts_with("3Unknown selector: /apps/missing/page\tfake\t(NULL)\t0\r\n"));
    assert!(unknown.ends_with(".\r\n"));
}

#[test]
fn render_view_and_compat_html_gateway_preserve_item_semantics() {
    let menu = render_view_as_gopher("demo", "line one\nline\ttwo", "localhost", 7070);
    assert!(menu.contains("idemo\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iline one\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("ilinetwo\tfake\t(NULL)\t0\r\n"));

    let sample_menu = concat!(
        "iWelcome\tfake\t(NULL)\t0\r\n",
        "1Apps\t/apps\tlocalhost\t7070\r\n",
        "hSite\tURL:https://example.org/\tlocalhost\t7070\r\n",
        "3Not found\tfake\t(NULL)\t0\r\n",
        ".\r\n"
    );
    let html = gopher_menu_to_compat_html("demo", sample_menu);
    assert!(html.contains("Welcome"));
    assert!(html.contains("/compat/gopher/demo/apps"));
    assert!(html.contains("https://example.org/"));
    assert!(html.contains("Not found"));
}
