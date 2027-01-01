//! Additive integration tests for `id_platform_gopher` RFC 1436 dot-stuffing,
//! registry lifecycle, and IPv6/selector dispatch parity (Refs #5850, #5855).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct EchoDriver {
    label: String,
}

impl GopherAppDriver for EchoDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("{}:selector={selector}:query={q}", self.label),
            None => format!("{}:selector={selector}", self.label),
        }
    }
}

#[test]
fn dot_stuff_and_unstuff_preserve_leading_dots_tabs_and_strip_controls() {
    let sample = "title\n.leading\n..double\n\tindented\nplain\x1b[31mtext\x07";
    let encoded = dot_stuff_gopher_text(sample);

    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading\r\n"));
    assert!(encoded.contains("\r\n...double\r\n"));
    assert!(encoded.contains("\r\n\tindented\r\n"));
    assert!(!encoded.contains('\x1b'));
    assert!(!encoded.contains('\x07'));

    let decoded = unstuff_gopher_text(&encoded);
    assert_eq!(
        decoded.as_deref(),
        Some("title\n.leading\n..double\n\tindented\nplain[31mtext")
    );

    // Empty document encodes to bare terminator and decodes to empty string.
    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n").as_deref(), Some(""));

    // Missing RFC 1436 terminator is rejected.
    assert_eq!(unstuff_gopher_text("no terminator\r\n"), None);
    assert_eq!(unstuff_gopher_text("bad\n.\n"), None);
}

#[test]
fn gopher_registry_lifecycle_and_root_menu_ipv6_sanitization() {
    let reg = GopherRegistry::new();
    assert!(reg.is_empty());
    assert_eq!(reg.len(), 0);
    assert!(!reg.contains("notes"));
    assert!(reg.app_ids().is_empty());

    reg.register(
        "zeta",
        Arc::new(EchoDriver {
            label: "zeta".to_owned(),
        }),
    );
    reg.register(
        "alpha",
        Arc::new(EchoDriver {
            label: "alpha".to_owned(),
        }),
    );
    assert!(!reg.is_empty());
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert_eq!(reg.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    // Root menu brackets bare IPv6 hosts in the Web Gateway URL and lists sorted apps.
    let root = reg.dispatch_selector("/", "::1", 7070);
    assert!(root.ends_with(".\r\n"));
    assert!(root.contains("hWeb Gateway\tURL:http://[::1]:7070/\t::1\t7070\r\n"));
    assert!(root.contains("1alpha\t/apps/alpha\t::1\t7070\r\n"));
    assert!(root.contains("1zeta\t/apps/zeta\t::1\t7070\r\n"));

    // Built-in /doc/1 is dot-stuffed and round-trips cleanly.
    let doc1 = reg.dispatch_selector("/doc/1", "127.0.0.1", 70);
    assert!(doc1.ends_with("\r\n.\r\n"));
    let doc1_plain = unstuff_gopher_text(&doc1);
    assert!(doc1_plain.as_deref().is_some_and(|text| {
        text.contains(".leading-dot") && text.contains("End of document.")
    }));

    // Unregister updates registry state and /apps menu reflects empty state.
    assert!(reg.unregister("alpha"));
    assert!(!reg.unregister("alpha"));
    assert!(reg.unregister("zeta"));
    assert!(reg.is_empty());

    let apps_empty = reg.dispatch_selector("/apps", "localhost", 70);
    assert!(apps_empty.contains("iNo apps registered\tfake\t(NULL)\t0\r\n"));
    assert!(apps_empty.ends_with(".\r\n"));
}
