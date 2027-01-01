//! RFC 1436 wire codec, registry dispatch, and web-compat HTML lowering tests
//! for `id_platform_gopher` (Refs #18621).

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
            None => format!("selector={selector}\nquery=<none>"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_and_control_sanitization() {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
    assert_eq!(unstuff_gopher_text("plain"), None);

    let input = "alpha\n.\n..double\n\tindented\nnormal.dot\n\x1b[31mred\x07";
    let encoded = dot_stuff_gopher_text(input);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..\r\n"));
    assert!(encoded.contains("\r\n...double\r\n"));
    assert!(!encoded.contains('\x1b'));
    assert!(!encoded.contains('\x07'));

    let decoded = unstuff_gopher_text(&encoded);
    assert_eq!(
        decoded.as_deref(),
        Some("alpha\n.\n..double\n\tindented\nnormal.dot\n[31mred")
    );
}

#[test]
fn registry_lifecycle_ordering_and_debug_format() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("zeta"));
    assert!(reg.app_ids().is_empty());

    reg.register("zeta", Arc::new(EchoDriver));
    reg.register("alpha", Arc::new(EchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert!(reg.contains("zeta"));
    assert_eq!(
        reg.app_ids(),
        vec![String::from("alpha"), String::from("zeta")]
    );

    let dbg_str = format!("{reg:?}");
    assert!(dbg_str.contains("GopherRegistry"));
    assert!(dbg_str.contains('2'));

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.app_ids(), vec![String::from("zeta")]);
}

#[test]
fn dispatch_selector_builtin_routes_ipv6_and_search() {
    let reg = GopherRegistry::new();
    reg.register("weather-app", Arc::new(EchoDriver));
    reg.register("notes", Arc::new(EchoDriver));

    // Root menu with IPv6 host brackets the Web Gateway URL and includes surface notice.
    let root = reg.dispatch_selector("", "::1", 7070);
    assert!(root.ends_with(".\r\n"));
    assert!(root.contains("iid Gopher Platform\tfake\t(NULL)\t0\r\n"));
    assert!(root.contains("Standalone app surface - not a world session"));
    assert!(root.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(root.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(root.contains("1weather-app\t/apps/weather-app\t::1\t7070\r\n"));

    // /apps directory lists registered apps and Root Menu link.
    let apps = reg.dispatch_selector("/apps\r\n", "gopher.local", 70);
    assert!(apps.contains("iRegistered Apps\tfake\t(NULL)\t0\r\n"));
    assert!(apps.contains("1notes\t/apps/notes\tgopher.local\t70\r\n"));
    assert!(apps.contains("1Root Menu\t/\tgopher.local\t70\r\n"));
    assert!(apps.ends_with(".\r\n"));

    // /doc/1 returns RFC 1436 dot-stuffed plain text document.
    let doc = reg.dispatch_selector("/doc/1", "gopher.local", 70);
    assert!(doc.ends_with(".\r\n"));
    assert!(doc.contains("..leading-dot\r\n"));

    // /search with case-insensitive query filters apps and preserves Match line.
    let hit = reg.dispatch_selector("/search\tWEATHER", "gopher.local", 70);
    assert!(hit.contains("iSearch results for: WEATHER\tfake\t(NULL)\t0\r\n"));
    assert!(hit.contains("1weather-app\t/apps/weather-app\tgopher.local\t70\r\n"));
    assert!(!hit.contains("1notes\t/apps/notes"));
    assert!(hit.contains("0Match: WEATHER\t/doc/1\tgopher.local\t70\r\n"));

    // /search with whitespace-only query falls back to prompt menu.
    let blank_search = reg.dispatch_selector("/search\t   ", "gopher.local", 70);
    assert!(blank_search.contains("7Search Apps\t/search\tgopher.local\t70\r\n"));
}

#[test]
fn dispatch_selector_forwards_subselector_query_and_sanitizes_unknown() {
    let reg = GopherRegistry::new();
    reg.register("echo", Arc::new(EchoDriver));

    let resp = reg.dispatch_selector("/apps/echo/room/42\thello", "localhost", 70);
    assert!(resp.contains("iecho\tfake\t(NULL)\t0\r\n"));
    assert!(resp.contains("iselector=/room/42\tfake\t(NULL)\t0\r\n"));
    assert!(resp.contains("iquery=hello\tfake\t(NULL)\t0\r\n"));
    assert!(resp.ends_with(".\r\n"));

    let unknown = reg.dispatch_selector("/apps/missing\x1b[2J", "localhost", 70);
    assert!(unknown.starts_with("3Unknown selector: /apps/missing[2J\tfake\t(NULL)\t0\r\n"));
    assert!(unknown.ends_with(".\r\n"));
    assert!(!unknown.contains('\x1b'));
}

#[test]
fn render_view_and_compat_html_lower_all_gopher_item_types() {
    let plain = render_view_as_gopher("demo", "line one\nline\ttwo", "localhost", 70);
    assert!(plain.contains("idemo\tfake\t(NULL)\t0\r\n"));
    assert!(plain.contains("iline one\tfake\t(NULL)\t0\r\n"));
    assert!(plain.contains("ilinetwo\tfake\t(NULL)\t0\r\n"));
    assert!(plain.ends_with(".\r\n"));

    let menu = concat!(
        "iWelcome Banner\tfake\t(NULL)\t0\r\n",
        "0Readme\t/doc/1\tlocalhost\t70\r\n",
        "1Submenu\t/sub\tlocalhost\t70\r\n",
        "7Query\t/search\tlocalhost\t70\r\n",
        "hExternal Site\tURL:https://example.org/\tlocalhost\t70\r\n",
        "3Not Found\tfake\t(NULL)\t0\r\n",
        ".\r\n",
    );
    let html = gopher_menu_to_compat_html("demo", menu);
    assert!(html.contains("Welcome Banner"));
    assert!(html.contains("/compat/gopher/demo/doc/1"));
    assert!(html.contains("/compat/gopher/demo/sub"));
    assert!(html.contains("/compat/gopher/demo/search"));
    assert!(html.contains("https://example.org/"));
    assert!(html.contains("Not Found"));
}
