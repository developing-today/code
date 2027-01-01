//! Additive RFC 1436 Gopher dot-stuffing, selector dispatch, IPv6 host
//! bracketing, and field sanitization contract tests for `id-platform-gopher`
//! (`Refs #18621`).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, render_view_as_gopher,
    unstuff_gopher_text,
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
fn dot_stuff_and_unstuff_round_trip_with_control_byte_filtering() {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("unterminated\r\n"), None);

    let input = ".leading\n..double\nplain line\n\x07bell\tkept";
    let encoded = dot_stuff_gopher_text(input);
    assert_eq!(
        encoded,
        "..leading\r\n...double\r\nplain line\r\nbell\tkept\r\n.\r\n"
    );
    assert_eq!(
        unstuff_gopher_text(&encoded),
        Some(".leading\n..double\nplain line\nbell\tkept".to_owned())
    );
}

#[test]
fn registry_lifecycle_and_sorted_app_ids() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(registry.app_ids().is_empty());
    assert!(!registry.contains("notes"));

    registry.register("notes", Arc::new(EchoDriver));
    registry.register("alpha", Arc::new(EchoDriver));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert!(registry.contains("notes"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "notes".to_owned()]
    );

    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.app_ids(), vec!["notes".to_owned()]);
}

#[test]
fn dispatch_root_menu_brackets_ipv6_hosts_and_declares_non_world_surface() {
    let registry = GopherRegistry::new();
    registry.register("notes", Arc::new(EchoDriver));

    let menu = registry.dispatch_selector("", "::1", 7070);
    assert!(menu.starts_with("iid Gopher Platform\tfake\t(NULL)\t0\r\n"));
    assert!(menu.contains(
        "iStandalone app surface - not a world session: apps here run outside any world, with no world authority, history, or journal.\tfake\t(NULL)\t0\r\n"
    ));
    assert!(menu.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(menu.contains("1notes\t/apps/notes\t::1\t7070\r\n"));
    assert!(menu.ends_with(".\r\n"));
}

#[test]
fn dispatch_apps_search_driver_doc_and_unknown_selector_sanitization() {
    let empty_registry = GopherRegistry::new();
    let empty_apps = empty_registry.dispatch_selector("/apps", "example.org", 70);
    assert!(empty_apps.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(empty_apps.contains("1Root Menu\t/\texample.org\t70\r\n"));
    assert!(empty_apps.ends_with(".\r\n"));

    let registry = GopherRegistry::new();
    registry.register("notes", Arc::new(EchoDriver));

    let search = registry.dispatch_selector("/search\tNoTe", "example.org", 70);
    assert!(search.contains("iSearch results for: NoTe\tfake\t(NULL)\t0\r\n"));
    assert!(search.contains("1notes\t/apps/notes\texample.org\t70\r\n"));
    assert!(search.contains("0Match: NoTe\t/doc/1\texample.org\t70\r\n"));
    assert!(search.ends_with(".\r\n"));

    let app_resp =
        registry.dispatch_selector("/apps/notes/item/42\tfilter=open", "example.org", 70);
    assert!(app_resp.starts_with("inotes\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.contains("iselector=/item/42\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.contains("iquery=filter=open\tfake\t(NULL)\t0\r\n"));
    assert!(app_resp.ends_with(".\r\n"));

    let unknown = registry.dispatch_selector("/apps/missing\x1b[31m", "example.org", 70);
    assert_eq!(
        unknown,
        "3Unknown selector: /apps/missing[31m\tfake\t(NULL)\t0\r\n.\r\n"
    );

    let builtin_doc = registry.dispatch_selector("/doc/1", "example.org", 70);
    assert!(builtin_doc.contains("..leading-dot\r\n"));
    assert!(builtin_doc.ends_with(".\r\n"));
    let decoded = unstuff_gopher_text(&builtin_doc);
    assert!(decoded.is_some_and(|text| text.contains(".leading-dot")));

    let rendered = render_view_as_gopher("demo\tapp", "line1\tcol\n\x07line2", "localhost", 70);
    assert_eq!(
        rendered,
        "idemoapp\tfake\t(NULL)\t0\r\niline1col\tfake\t(NULL)\t0\r\niline2\tfake\t(NULL)\t0\r\n.\r\n"
    );
}
