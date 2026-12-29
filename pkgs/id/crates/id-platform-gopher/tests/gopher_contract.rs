#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, gopher_menu_to_compat_html,
    render_view_as_gopher,
};

struct EchoGopherApp;

impl GopherAppDriver for EchoGopherApp {
    fn handle_selector(&self, selector: &str, _query: Option<&str>) -> String {
        format!("sel={selector}")
    }
}

#[test]
fn gopher_dot_stuffing_dispatch_and_rendering() {
    let stuffed = dot_stuff_gopher_text(
        "hello
.leading
world",
    );
    assert!(stuffed.contains("..leading"));

    let reg = GopherRegistry::new();
    reg.register("demo", Arc::new(EchoGopherApp));
    let menu = reg.dispatch_selector("/demo/about\r\n", "localhost", 70);
    assert!(menu.contains("sel=/about"));

    let rendered = render_view_as_gopher("demo", "line one", "localhost", 70);
    assert!(rendered.contains("line one"));
    let html = gopher_menu_to_compat_html("demo", &rendered);
    assert!(html.contains("line one"));
}
