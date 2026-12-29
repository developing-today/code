//! RFC 1436 dot-stuffing, registry lifecycle, and type-7 query parity tests for `id_platform_gopher`.

#![allow(missing_docs)]

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct QueryEchoDriver;

impl GopherAppDriver for QueryEchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector};query={q}"),
            None => format!("selector={selector};query=none"),
        }
    }
}

#[test]
fn gopher_dot_stuff_and_unstuff_round_trip_preserves_leading_dots_and_tabs() {
    let empty = dot_stuff_gopher_text("");
    assert_eq!(empty, ".\r\n");
    assert_eq!(unstuff_gopher_text(&empty).as_deref(), Some(""));

    let sample = "title\n.leading\n..double\tcol2\nplain";
    let encoded = dot_stuff_gopher_text(sample);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("..leading\r\n"));
    assert!(encoded.contains("...double\tcol2\r\n"));
    assert_eq!(unstuff_gopher_text(&encoded).as_deref(), Some(sample));

    // Control characters other than tab are stripped during dot-stuffing.
    let with_ctrl = "ok\x07\x1bline";
    let cleaned = dot_stuff_gopher_text(with_ctrl);
    assert_eq!(unstuff_gopher_text(&cleaned).as_deref(), Some("okline"));

    // Missing RFC 1436 terminator returns None.
    assert!(unstuff_gopher_text("unterminated\r\n").is_none());
}

#[test]
fn gopher_registry_lifecycle_sorted_ids_and_type7_query_dispatch() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("notes"));

    reg.register("zeta", Arc::new(QueryEchoDriver));
    reg.register("alpha", Arc::new(QueryEchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    // Type-7 tab-separated query is split and forwarded cleanly.
    let resp = reg.dispatch_selector("/alpha/search\troc parity\r\n", "gopher.local", 70);
    assert!(resp.contains("selector=/search;query=roc parity"));
    assert!(resp.ends_with(".\r\n"));

    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert_eq!(reg.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn gopher_render_view_and_compat_html_preserve_content_with_terminator() {
    let menu = render_view_as_gopher("demo", "Welcome to id-gopher", "example.org", 70);
    assert!(menu.contains("Welcome to id-gopher"));
    assert!(menu.ends_with(".\r\n"));

    let html = gopher_menu_to_compat_html("demo", &menu);
    assert!(html.contains("Welcome to id-gopher"));
}
