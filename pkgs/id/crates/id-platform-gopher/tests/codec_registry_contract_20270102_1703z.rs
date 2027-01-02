//! Contract tests for `id_platform_gopher` RFC 1436 dot-stuffing and
//! `GopherRegistry` selector dispatch (#18621).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("{selector}?{q}"),
            None => selector.to_owned(),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_leading_dots_tabs_and_empty_text() {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));

    let original = "hello\n.leading\n..double\n\tindented\nplain";
    let encoded = dot_stuff_gopher_text(original);
    assert_eq!(
        encoded,
        "hello\r\n..leading\r\n...double\r\n\tindented\r\nplain\r\n.\r\n"
    );
    assert_eq!(unstuff_gopher_text(&encoded), Some(original.to_owned()));

    let with_ctrl = "ok\u{7}\u{1b}[31mred\tkept";
    let sanitized = dot_stuff_gopher_text(with_ctrl);
    assert!(!sanitized.contains('\u{7}'));
    assert!(!sanitized.contains('\u{1b}'));
    assert_eq!(
        unstuff_gopher_text(&sanitized),
        Some("ok[31mred\tkept".to_owned())
    );

    assert_eq!(unstuff_gopher_text("no-terminator\r\n"), None);
    assert_eq!(unstuff_gopher_text("missing-crlf\n.\r\n"), None);
}

#[test]
fn registry_lifecycle_tracks_sorted_app_ids_and_membership() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("weather"));
    assert!(reg.app_ids().is_empty());

    reg.register("zeta", Arc::new(EchoDriver));
    reg.register("alpha", Arc::new(EchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert!(reg.contains("zeta"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn dispatch_selector_emits_non_world_surface_declaration_ipv6_and_search() {
    let reg = GopherRegistry::new();
    reg.register("weather", Arc::new(EchoDriver));
    reg.register("notes", Arc::new(EchoDriver));

    let root = reg.dispatch_selector("", "::1", 7070);
    assert!(root.ends_with(".\r\n"));
    assert!(root.contains("not a world session"));
    assert!(root.contains("URL:http://[::1]:7070/"));
    assert!(root.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(root.contains("1weather\t/apps/weather\t::1\t7070\r\n"));

    let apps_menu = reg.dispatch_selector("/apps\r\n", "example.org\tbad\n", 70);
    assert!(apps_menu.ends_with(".\r\n"));
    assert!(apps_menu.contains("1weather\t/apps/weather\texample.orgbad\t70\r\n"));

    let doc = reg.dispatch_selector("/doc/1", "localhost", 70);
    let unstuffed = unstuff_gopher_text(&doc);
    assert!(
        unstuffed
            .as_deref()
            .is_some_and(|s| s.contains(".leading-dot"))
    );

    let search = reg.dispatch_selector("/search\tWEA", "localhost", 70);
    assert!(search.contains("iSearch results for: WEA\t"));
    assert!(search.contains("1weather\t/apps/weather\tlocalhost\t70\r\n"));
    assert!(!search.contains("1notes\t/apps/notes\t"));
}
