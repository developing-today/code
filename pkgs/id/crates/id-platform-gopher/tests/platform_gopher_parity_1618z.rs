//! RFC 1436 dot-stuffing edge cases, multi-app Gopher registry isolation, and
//! web-compat HTML parity tests for `id-platform-gopher` (Refs #5855, Refs #5781).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct PrefixDriver(&'static str);

impl GopherAppDriver for PrefixDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("{}|{selector}|{q}", self.0),
            None => format!("{}|{selector}", self.0),
        }
    }
}

#[test]
fn dot_stuffing_handles_standalone_dot_empty_lines_and_multiple_dots() {
    let cases = [
        "",
        ".",
        "..",
        "line1\n.\nline2\n..nested",
        ".leading\nmiddle\n.trailing",
    ];
    for text in cases {
        let stuffed = dot_stuff_gopher_text(text);
        let unstuffed = unstuff_gopher_text(&stuffed);
        assert_eq!(unstuffed.as_deref(), Some(text));
    }

    // A trailing newline is a line terminator, not an extra empty line:
    // stuffing iterates str::lines, so it does not round-trip.
    let stuffed = dot_stuff_gopher_text("line1\n.\nline2\n..nested\n");
    assert_eq!(
        unstuff_gopher_text(&stuffed).as_deref(),
        Some("line1\n.\nline2\n..nested")
    );
}

#[test]
fn gopher_registry_multi_app_routing_replacement_and_html_compat() {
    let reg = GopherRegistry::new();
    reg.register("docs", Arc::new(PrefixDriver("DOCS")));
    reg.register("notes", Arc::new(PrefixDriver("NOTES")));
    assert_eq!(reg.len(), 2);

    // Replacing an existing app_id preserves len and updates the handler.
    reg.register("docs", Arc::new(PrefixDriver("DOCS-V2")));
    assert_eq!(reg.len(), 2);

    let out = reg.dispatch_selector("/docs/guide\troc\r\n", "localhost", 70);
    assert!(out.contains("DOCS-V2|/guide|roc"));

    let menu = render_view_as_gopher("notes", "Unified Roc Gopher View", "localhost", 70);
    let html = gopher_menu_to_compat_html("notes", &menu);
    assert!(html.contains("Unified Roc Gopher View"));

    assert!(reg.unregister("docs"));
    assert!(!reg.contains("docs"));
    assert_eq!(reg.len(), 1);
}
