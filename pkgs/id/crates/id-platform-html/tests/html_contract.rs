#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

struct GreetingDriver;

impl HtmlAppDriver for GreetingDriver {
    fn view(&self) -> String {
        "Hello HTML".to_owned()
    }

    fn handle_input(&self, input: &str) -> String {
        format!("echo:{input}")
    }
}

#[test]
fn html_platform_renders_plain_view_and_builds_router() {
    let html = render_view_to_html("demo", "Hello <world>", "/demo/action");
    assert!(html.contains("Hello &lt;world&gt;"));

    let state = HtmlPlatformState::new();
    state.register("demo", Arc::new(GreetingDriver));
    assert!(!format!("{state:?}").is_empty());

    let _router = html_platform_router(state);
}
