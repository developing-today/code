//! RFC 1436 dot-stuffing, GopherRegistry lifecycle, and selector dispatch
//! parity integration tests for `id-platform-gopher` (`roc-gopher`).
//!
//! Refs #18621, #25105.

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, render_view_as_gopher,
    unstuff_gopher_text,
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
fn dot_stuff_and_unstuff_roundtrip_leading_dots_and_empty_text() -> Result<(), String> {
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing-terminator\r\n"), None);

    let input = "alpha\n.leading-dot\n..double-dot\ncol1\tcol2\nomega";
    let encoded = dot_stuff_gopher_text(input);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading-dot\r\n"));
    assert!(encoded.contains("\r\n...double-dot\r\n"));

    let decoded = unstuff_gopher_text(&encoded)
        .ok_or_else(|| "expected dot-stuffed document to decode".to_owned())?;
    assert_eq!(decoded, input);
    Ok(())
}

#[test]
fn dot_stuff_strips_non_tab_control_bytes() {
    let encoded = dot_stuff_gopher_text("ok\x07bell\x1besc\tkeep-tab");
    assert_eq!(encoded, "okbellesc\tkeep-tab\r\n.\r\n");
}

#[test]
fn registry_lifecycle_tracks_sorted_ids_and_unregister() {
    let registry = GopherRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("alpha"));

    registry.register("zeta", Arc::new(EchoGopherApp));
    registry.register("alpha", Arc::new(EchoGopherApp));
    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 2);
    assert!(registry.contains("alpha"));
    assert_eq!(
        registry.app_ids(),
        vec!["alpha".to_owned(), "zeta".to_owned()]
    );

    assert!(registry.unregister("alpha"));
    assert!(!registry.unregister("alpha"));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn dispatch_root_menu_brackets_ipv6_host_and_lists_apps_in_order() -> Result<(), String> {
    let registry = GopherRegistry::new();
    registry.register("beta", Arc::new(EchoGopherApp));
    registry.register("alpha", Arc::new(EchoGopherApp));

    let menu = registry.dispatch_selector("/\r\n", "::1", 7070);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    let alpha_idx = menu
        .find("1alpha\t/apps/alpha\t::1\t7070\r\n")
        .ok_or_else(|| "missing alpha entry".to_owned())?;
    let beta_idx = menu
        .find("1beta\t/apps/beta\t::1\t7070\r\n")
        .ok_or_else(|| "missing beta entry".to_owned())?;
    assert!(alpha_idx < beta_idx);
    Ok(())
}

#[test]
fn dispatch_apps_directory_reports_empty_and_populated_states() {
    let registry = GopherRegistry::new();
    let empty_menu = registry.dispatch_selector("/apps", "localhost", 70);
    assert!(empty_menu.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(empty_menu.ends_with(".\r\n"));

    registry.register("notes", Arc::new(EchoGopherApp));
    let populated = registry.dispatch_selector("/apps", "localhost", 70);
    assert!(populated.contains("1notes\t/apps/notes\tlocalhost\t70\r\n"));
    assert!(!populated.contains("iNo apps registered"));
}

#[test]
fn dispatch_builtin_doc_1_roundtrips_through_unstuff() -> Result<(), String> {
    let registry = GopherRegistry::new();
    let doc = registry.dispatch_selector("/doc/1", "localhost", 70);
    let plain = unstuff_gopher_text(&doc)
        .ok_or_else(|| "expected /doc/1 to be valid dot-stuffed text".to_owned())?;
    assert!(plain.contains(".leading-dot"));
    assert!(plain.contains("End of document."));
    Ok(())
}

#[test]
fn dispatch_search_filters_case_insensitively_with_tab_query() {
    let registry = GopherRegistry::new();
    registry.register("CalendarApp", Arc::new(EchoGopherApp));
    registry.register("NotesApp", Arc::new(EchoGopherApp));

    let prompt = registry.dispatch_selector("/search", "localhost", 70);
    assert!(prompt.contains("7Search Apps\t/search\tlocalhost\t70\r\n"));

    let results = registry.dispatch_selector("/search\tcal", "localhost", 70);
    assert!(results.contains("iSearch results for: cal\tfake\t(NULL)\t0\r\n"));
    assert!(results.contains("1CalendarApp\t/apps/CalendarApp\tlocalhost\t70\r\n"));
    assert!(!results.contains("1NotesApp\t/apps/NotesApp"));
}

#[test]
fn dispatch_routes_app_selectors_and_returns_type_3_for_unknown() {
    let registry = GopherRegistry::new();
    registry.register("echo", Arc::new(EchoGopherApp));

    let full = registry.dispatch_selector("/apps/echo/items/7\tfindme", "localhost", 70);
    assert!(full.contains("iecho\tfake\t(NULL)\t0\r\n"));
    assert!(full.contains("iselector=/items/7\tfake\t(NULL)\t0\r\n"));
    assert!(full.contains("iquery=findme\tfake\t(NULL)\t0\r\n"));
    assert!(full.ends_with(".\r\n"));

    let unknown = registry.dispatch_selector("/apps/missing", "localhost", 70);
    assert_eq!(
        unknown,
        "3Unknown selector: /apps/missing\tfake\t(NULL)\t0\r\n.\r\n"
    );

    let rendered = render_view_as_gopher("demo\tname", "line\t1\nline\x002", "localhost", 70);
    assert_eq!(
        rendered,
        "idemoname\tfake\t(NULL)\t0\r\niline1\tfake\t(NULL)\t0\r\niline2\tfake\t(NULL)\t0\r\n.\r\n"
    );
}
