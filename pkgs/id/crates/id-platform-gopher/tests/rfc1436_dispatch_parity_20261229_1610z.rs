//! RFC 1436 §3.6 dot-stuffing, registry lifecycle, selector dispatch, and
//! compat-HTML lowering invariants for [`id_platform_gopher`].

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoGopherDriver;

impl GopherAppDriver for EchoGopherDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector}\nquery={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_preserve_leading_dots_and_strip_controls() {
    // Empty text encodes to standalone `.\r\n` and round-trips to empty string.
    let empty_encoded = dot_stuff_gopher_text("");
    assert_eq!(empty_encoded, ".\r\n");
    assert_eq!(unstuff_gopher_text(&empty_encoded), Some(String::new()));

    // Leading dots are doubled on the wire; tabs are kept while ESC/BEL controls are stripped.
    let input = "first line\n.leading\n..double\ncol1\tcol2\nwith\x1besc\x07bell";
    let encoded = dot_stuff_gopher_text(input);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading\r\n"));
    assert!(encoded.contains("\r\n...double\r\n"));
    assert!(!encoded.contains('\x1b'));
    assert!(!encoded.contains('\x07'));

    let decoded = unstuff_gopher_text(&encoded);
    assert_eq!(
        decoded.as_deref(),
        Some("first line\n.leading\n..double\ncol1\tcol2\nwithescbell")
    );

    // Missing terminating `.\r\n` returns None.
    assert_eq!(unstuff_gopher_text("no terminator\r\n"), None);
    assert_eq!(unstuff_gopher_text("wrong\n.\n"), None);
}

#[test]
fn registry_crud_and_sorted_app_ids() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("notes"));
    assert!(!registry.unregister("notes"));

    registry.register("zeta", Arc::new(EchoGopherDriver));
    registry.register("alpha", Arc::new(EchoGopherDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );

    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn dispatch_selector_covers_root_ipv6_apps_doc_search_and_unknown() {
    let registry = GopherRegistry::new();

    // Empty /apps directory reports no apps registered.
    let empty_apps = registry.dispatch_selector("/apps\r\n", "gopher.example", 70);
    assert!(empty_apps.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(empty_apps.ends_with(".\r\n"));

    registry.register("weather", Arc::new(EchoGopherDriver));
    registry.register("notes", Arc::new(EchoGopherDriver));

    // Root menu with IPv6 host brackets the URL host and includes the #18621 standalone notice.
    let root_v6 = registry.dispatch_selector("", "::1", 7070);
    assert!(root_v6.contains("Standalone app surface - not a world session"));
    assert!(root_v6.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(root_v6.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(root_v6.contains("1weather\t/apps/weather\t::1\t7070\r\n"));
    assert!(root_v6.ends_with(".\r\n"));

    // Builtin /doc/1 is valid dot-stuffed text preserving leading dots.
    let doc1 = registry.dispatch_selector("/doc/1", "gopher.example", 70);
    let unstuffed = unstuff_gopher_text(&doc1);
    assert!(unstuffed.is_some());
    if let Some(body) = unstuffed {
        assert!(body.contains("id Gopher Platform (RFC 1436)"));
        assert!(body.contains("\n.leading-dot\n"));
    }

    // /search without query shows search prompt; /search\tweath filters case-insensitively.
    let search_prompt = registry.dispatch_selector("/search", "gopher.example", 70);
    assert!(search_prompt.contains("7Search Apps\t/search\tgopher.example\t70\r\n"));

    let search_hits = registry.dispatch_selector("/search\tWEATH\r\n", "gopher.example", 70);
    assert!(search_hits.contains("1weather\t/apps/weather\tgopher.example\t70\r\n"));
    assert!(!search_hits.contains("1notes\t/apps/notes"));

    // Registered app sub-selector forwards sub-path and tab-separated query.
    let app_resp =
        registry.dispatch_selector("/apps/notes/inbox\tfilter=open", "gopher.example", 70);
    assert!(app_resp.contains("iselector=/inbox\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.contains("iquery=filter=open\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.ends_with(".\r\n"));

    // Unknown selector returns RFC 1436 type-3 error item.
    let unknown = registry.dispatch_selector("/does-not-exist", "gopher.example", 70);
    assert!(unknown.starts_with("3Unknown selector: /does-not-exist\tfake\t(NULL)\t0\r\n"));
    assert!(unknown.ends_with(".\r\n"));
}

#[test]
fn render_view_and_compat_html_sanitize_and_lower_menu_items() {
    let menu = render_view_as_gopher("notes", "Line one\twith tab\nLine\x07two", "localhost", 70);
    assert!(menu.starts_with("inotes\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iLine onewith tab\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains("iLinetwo\tfake\t(NULL)\t0\r\n"));
    assert!(menu.ends_with(".\r\n"));

    let sample_menu = concat!(
        "iWelcome to Gopher\tfake\t(NULL)\t0\r\n",
        "1Apps Directory\t/apps\tlocalhost\t70\r\n",
        "0Readme\t/doc/1\tlocalhost\t70\r\n",
        ".\r\n",
    );
    let html = gopher_menu_to_compat_html("notes", sample_menu);
    assert!(html.contains("Welcome to Gopher"));
    assert!(html.contains("Apps Directory"));
    assert!(html.contains("Readme"));
}
