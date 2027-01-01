//! Cross-platform Gopher (`roc-gopher`) RFC 1436 dot-stuffing, registry
//! lifecycle, selector dispatch, and HTML compat gateway parity tests
//! (Refs #18621).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoGopherApp;

impl GopherAppDriver for EchoGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector}\nquery={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_leading_dots_and_require_terminator() {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("no-terminator\r\n"), None);

    let raw = "first\n.dot\n..two-dots\ncol1\tcol2\nclean";
    let stuffed = dot_stuff_gopher_text(raw);
    assert!(stuffed.contains("\r\n..dot\r\n"));
    assert!(stuffed.contains("\r\n...two-dots\r\n"));
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert_eq!(unstuff_gopher_text(&stuffed).as_deref(), Some(raw));

    // Control chars other than tab are stripped during dot-stuffing.
    let with_ctrl = dot_stuff_gopher_text("ok\x07\x1btext\tkeep");
    assert!(!with_ctrl.contains('\x07'));
    assert!(!with_ctrl.contains('\x1b'));
    assert!(with_ctrl.contains("oktext\tkeep\r\n.\r\n"));
}

#[test]
fn registry_lifecycle_and_selector_dispatch_cover_ipv6_search_and_doc() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("zeta"));

    registry.register("zeta", Arc::new(EchoGopherApp));
    registry.register("alpha", Arc::new(EchoGopherApp));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );

    // Root menu brackets IPv6 host in URL:h item and lists registered apps.
    let root = registry.dispatch_selector("", "::1", 7070);
    assert!(root.contains("URL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(root.contains("Standalone app surface - not a world session"));
    assert!(root.contains("1alpha\t/apps/alpha\t::1\t7070\r\n"));
    assert!(root.contains("1zeta\t/apps/zeta\t::1\t7070\r\n"));
    assert!(root.ends_with(".\r\n"));

    // /apps lists registered apps; /doc/1 unstuffs cleanly.
    let apps_menu = registry.dispatch_selector("/apps", "localhost", 70);
    assert!(apps_menu.contains("1alpha\t/apps/alpha\tlocalhost\t70\r\n"));
    let doc1 = registry.dispatch_selector("/doc/1", "localhost", 70);
    assert!(doc1.ends_with(".\r\n"));
    let unstuffed = unstuff_gopher_text(&doc1);
    assert!(
        unstuffed
            .as_deref()
            .is_some_and(|s| s.contains(".leading-dot"))
    );

    // /search filters case-insensitively when a tab-delimited query is sent.
    let search_hit = registry.dispatch_selector("/search\tZET", "localhost", 70);
    assert!(search_hit.contains("1zeta\t/apps/zeta\tlocalhost\t70\r\n"));
    assert!(!search_hit.contains("1alpha\t/apps/alpha\tlocalhost\t70\r\n"));

    // Registered app dispatch and unknown selector error item (type 3).
    let app_menu = registry.dispatch_selector("/apps/alpha/item\troc", "localhost", 70);
    assert!(app_menu.contains("iselector=/item\tfake\t(NULL)\t0\r\n"));
    assert!(app_menu.contains("iquery=roc\tfake\t(NULL)\t0\r\n"));

    let unknown = registry.dispatch_selector("/nope", "localhost", 70);
    assert!(unknown.starts_with("3Unknown selector: /nope\tfake\t(NULL)\t0\r\n"));

    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.len(), 1);
}

#[test]
fn render_view_and_gopher_menu_to_compat_html_preserve_item_semantics() {
    let menu = render_view_as_gopher("board\t1", "hello\tworld\x07\nsecond", "localhost", 70);
    assert!(menu.starts_with("iboard1\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("ihelloworld\tfake\t(NULL)\t0\r\n"));
    assert!(menu.ends_with(".\r\n"));

    let sample_menu = concat!(
        "iWelcome info\tfake\t(NULL)\t0\r\n",
        "0Read Me\t/doc/1\tlocalhost\t70\r\n",
        "1Submenu\t/apps\tlocalhost\t70\r\n",
        "7Find\t/search\tlocalhost\t70\r\n",
        "hExternal Site\tURL:https://example.org/\tlocalhost\t70\r\n",
        "3Missing item\tfake\t(NULL)\t0\r\n",
        ".\r\n",
    );
    let html = gopher_menu_to_compat_html("board", sample_menu);
    assert!(html.contains("Welcome info"));
    assert!(html.contains("/compat/gopher/board/doc/1"));
    assert!(html.contains("/compat/gopher/board/apps"));
    assert!(html.contains("/compat/gopher/board/search"));
    assert!(html.contains("https://example.org/"));
    assert!(html.contains("Missing item"));
}
