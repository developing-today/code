//! RFC 1436 root/apps/doc selector menus, IPv6 gateway formatting, multi-app
//! isolation, and dot-stuffing edge-case parity tests for `id-platform-gopher`
//! (Refs #5781, #3447).

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher, unstuff_gopher_text,
};

struct TaggedGopherApp {
    tag: &'static str,
}

impl GopherAppDriver for TaggedGopherApp {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("{}:sel={selector};q={q}", self.tag),
            None => format!("{}:sel={selector}", self.tag),
        }
    }
}

#[test]
fn gopher_root_apps_and_builtin_doc_emit_rfc1436_menus() {
    let reg = GopherRegistry::new();
    let empty_apps = reg.dispatch_selector("/apps\r\n", "localhost", 70);
    assert!(empty_apps.contains("No apps registered"));
    assert!(empty_apps.ends_with(".\r\n"));

    reg.register("alpha", Arc::new(TaggedGopherApp { tag: "A" }));
    let root_ipv6 = reg.dispatch_selector("/\r\n", "::1", 7070);
    assert!(root_ipv6.contains("Standalone app surface"));
    assert!(root_ipv6.contains("URL:http://[::1]:7070/"));
    assert!(root_ipv6.contains("1alpha\t/apps/alpha\t::1\t7070\r\n"));
    assert!(root_ipv6.ends_with(".\r\n"));

    let apps_menu = reg.dispatch_selector("/apps", "localhost", 70);
    assert!(apps_menu.contains("1alpha\t/apps/alpha\tlocalhost\t70\r\n"));
    assert!(apps_menu.ends_with(".\r\n"));

    let doc_menu = reg.dispatch_selector("/doc/1\r\n", "localhost", 70);
    assert!(doc_menu.ends_with(".\r\n"));
    assert!(unstuff_gopher_text(&doc_menu).is_some());
}

#[test]
fn gopher_multi_app_selector_dispatch_isolation_and_unregister() {
    let reg = GopherRegistry::new();
    reg.register("alpha", Arc::new(TaggedGopherApp { tag: "A" }));
    reg.register("beta", Arc::new(TaggedGopherApp { tag: "B" }));
    assert_eq!(reg.len(), 2);
    assert!(reg.contains("alpha"));
    assert!(reg.contains("beta"));

    let alpha_resp = reg.dispatch_selector("/alpha/status\tfilter=open\r\n", "localhost", 70);
    assert!(alpha_resp.contains("A:sel=/status"));
    assert!(alpha_resp.contains("q=filter=open"));

    let beta_resp = reg.dispatch_selector("/beta/home\r\n", "localhost", 70);
    assert!(beta_resp.contains("B:sel=/home"));

    assert!(reg.unregister("alpha"));
    assert!(!reg.contains("alpha"));
    assert!(reg.contains("beta"));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.app_ids(), vec!["beta".to_owned()]);
}

#[test]
fn gopher_dot_stuffing_edge_cases_and_compat_html_parity() {
    let edge = ".\n..\nnormal line\n.trailing";
    let stuffed = dot_stuff_gopher_text(edge);
    assert!(stuffed.ends_with(".\r\n"));
    assert_eq!(unstuff_gopher_text(&stuffed).as_deref(), Some(edge));

    let empty_stuffed = dot_stuff_gopher_text("");
    assert!(empty_stuffed.ends_with(".\r\n"));
    assert_eq!(unstuff_gopher_text(&empty_stuffed).as_deref(), Some(""));

    let menu = render_view_as_gopher("beta", "Cross-platform Roc parity", "localhost", 70);
    let html = gopher_menu_to_compat_html("beta", &menu);
    assert!(html.contains("Cross-platform Roc parity"));
}
