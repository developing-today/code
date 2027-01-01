//! Integration tests for `id-platform-gopher`: RFC 1436 §3.6 dot-stuffing
//! roundtrips, control-byte sanitization, `GopherRegistry` lifecycle,
//! root surface declaration, IPv6 host bracketing, and `gopher_menu_to_compat_html`
//! (`Refs #18621`, `Refs #25105`).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct EchoDriver;

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("selector={selector} query={q}"),
            None => format!("selector={selector}"),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_roundtrip_preserves_leading_dots_and_tabs() {
    let input = "alpha\n.leading\n..double\n\tindented\nomega";
    let stuffed = dot_stuff_gopher_text(input);
    assert!(stuffed.ends_with("\r\n.\r\n"));
    assert!(stuffed.contains("\r\n..leading\r\n"));
    assert!(stuffed.contains("\r\n...double\r\n"));
    assert!(stuffed.contains("\r\n\tindented\r\n"));

    let restored = unstuff_gopher_text(&stuffed);
    assert_eq!(restored.as_deref(), Some(input));

    // Empty input encodes as standalone terminator and decodes to empty string.
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));

    // Missing required terminating sentinel fails closed with None.
    assert_eq!(unstuff_gopher_text("hello\r\n"), None);
    assert_eq!(unstuff_gopher_text("hello\n.\n"), None);
}

#[test]
fn dot_stuff_strips_non_tab_control_bytes_including_escape() {
    let dirty = "safe\x1b[31mred\x07\tkeep-tab\nnext\x00line";
    let stuffed = dot_stuff_gopher_text(dirty);
    assert!(!stuffed.contains('\x1b'));
    assert!(!stuffed.contains('\x07'));
    assert!(!stuffed.contains('\x00'));
    assert!(stuffed.contains('\t'));
    assert_eq!(
        unstuff_gopher_text(&stuffed).as_deref(),
        Some("safe[31mred\tkeep-tab\nnextline")
    );
}

#[test]
fn registry_lifecycle_and_root_menu_surface_declaration_with_ipv6_bracketing() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("chess"));

    reg.register("zeta", Arc::new(EchoDriver));
    reg.register("alpha", Arc::new(EchoDriver));
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    // Root selector emits #18621 standalone surface declaration and brackets bare IPv6 host in URL.
    let menu = reg.dispatch_selector("", "::1", 7070);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("Standalone app surface - not a world session"));
    assert!(menu.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(menu.contains("1alpha\t/apps/alpha\t::1\t7070\r\n"));
    assert!(menu.contains("1zeta\t/apps/zeta\t::1\t7070\r\n"));

    // Unregister removes existing app and returns false for absent app.
    assert!(reg.unregister("zeta"));
    assert!(!reg.unregister("zeta"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned()]);
}

#[test]
fn render_view_and_compat_html_produce_terminated_menu_and_html_markup() {
    let menu = render_view_as_gopher("demo", "Hello Gopher\nLine two", "localhost", 70);
    assert!(menu.ends_with(".\r\n"));
    assert!(menu.contains("Hello Gopher"));

    let html = gopher_menu_to_compat_html("demo", &menu);
    assert!(html.contains("<html") || html.contains("<!DOCTYPE html") || html.contains("<body"));
    assert!(html.contains("Hello Gopher"));
}
