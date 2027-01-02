//! Cross-platform Roc Gopher (RFC 1436) parity tests for `id-platform-gopher`
//! (#18621, #25105).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

#[derive(Debug)]
struct SampleGopherApp;

impl GopherAppDriver for SampleGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        let q = query.unwrap_or("");
        format!(
            r#"{{"kind":"semantic","version":1,"title":"Parity Menu","root":{{"kind":"page","attrs":{{"title":"Gopher App"}},"children":[{{"kind":"text","text":"Sel={selector} Q={q}"}},{{"kind":"link","attrs":{{"to":"/apps/parity/next"}},"text":"Next Item"}}]}},"actions":[]}}"#
        )
    }
}

#[test]
fn dot_stuff_and_unstuff_preserve_leading_dots_tabs_and_crlf_invariants() {
    let empty = dot_stuff_gopher_text("");
    assert_eq!(empty, ".\r\n");
    assert_eq!(unstuff_gopher_text(&empty).as_deref(), Some(""));

    let raw = "Header\n.single\n..double\n...triple\ncol1\tcol2\nstrip\x1b[31mctrl";
    let stuffed = dot_stuff_gopher_text(raw);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(!stuffed.contains('\x1b'));
    assert!(stuffed.contains("\r\n..single\r\n"));
    assert!(stuffed.contains("\r\n...double\r\n"));
    assert!(stuffed.contains("\r\n....triple\r\n"));
    assert!(stuffed.contains("col1\tcol2\r\n"));

    let expected_unstuffed = "Header\n.single\n..double\n...triple\ncol1\tcol2\nstrip[31mctrl";
    assert_eq!(
        unstuff_gopher_text(&stuffed).as_deref(),
        Some(expected_unstuffed)
    );

    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
    assert_eq!(unstuff_gopher_text("only-dot-no-crlf."), None);
}

#[test]
fn registry_lifecycle_and_ipv6_selector_dispatch_are_rfc1436_compliant() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);

    reg.register("zeta", Arc::new(SampleGopherApp));
    reg.register("alpha", Arc::new(SampleGopherApp));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    let root_v6 = reg.dispatch_selector("/", "2001:db8::1", 7070);
    assert!(root_v6.ends_with("\r\n.\r\n"));
    assert!(root_v6.contains("URL:http://[2001:db8::1]:7070/"));
    assert!(root_v6.contains("1alpha\t/apps/alpha\t2001:db8::1\t7070\r\n"));
    assert!(root_v6.contains("1zeta\t/apps/zeta\t2001:db8::1\t7070\r\n"));

    let search = reg.dispatch_selector("/search\tZET", "127.0.0.1", 7070);
    assert!(search.contains("1zeta\t/apps/zeta\t127.0.0.1\t7070\r\n"));
    assert!(!search.contains("1alpha\t/apps/alpha\t"));

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.len(), 1);
    let gone = reg.dispatch_selector("/apps/alpha", "127.0.0.1", 7070);
    assert!(gone.starts_with("3Unknown selector:"));
    assert!(gone.ends_with("\r\n.\r\n"));
}

#[test]
fn semantic_and_plaintext_gopher_views_lower_to_compat_html() {
    let reg = GopherRegistry::new();
    reg.register("parity", Arc::new(SampleGopherApp));

    let menu = reg.dispatch_selector("/apps/parity\tfoo", "127.0.0.1", 7070);
    assert!(menu.ends_with("\r\n.\r\n"));
    assert!(menu.contains("1Next Item\t/apps/parity/next\t127.0.0.1\t7070\r\n"));

    let plain_menu = render_view_as_gopher("plain\tapp", "line1\tcol\nline2", "127.0.0.1", 7070);
    assert!(plain_menu.starts_with("iplainapp\tfake\t(NULL)\t0\r\n"));
    assert!(plain_menu.ends_with("\r\n.\r\n"));

    let mixed_menu = concat!(
        "iInfo line\tfake\t(NULL)\t0\r\n",
        "0Read Doc\t/doc/1\t127.0.0.1\t7070\r\n",
        "1Submenu\t/apps/parity\t127.0.0.1\t7070\r\n",
        "hExternal\tURL:https://example.com/\t127.0.0.1\t7070\r\n",
        "3Sample Error\tfake\t(NULL)\t0\r\n",
        ".\r\n",
    );
    let html = gopher_menu_to_compat_html("parity", mixed_menu);
    assert!(html.contains("Info line"));
    assert!(html.contains("/compat/gopher/parity/doc/1"));
    assert!(html.contains("https://example.com/"));
    assert!(html.contains("Sample Error"));
    assert!(!html.contains("WebAssembly"));
}
