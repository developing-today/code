//! Contract tests for `id_platform_html` lowering and app registry (#21555).

use std::sync::Arc;

use id_platform_html::{HtmlAppDriver, HtmlPlatformState, render_view_to_html};

struct StaticDriver(&'static str);

impl HtmlAppDriver for StaticDriver {
    fn view(&self) -> String {
        String::from(self.0)
    }

    fn handle_input(&self, input: &str) -> String {
        format!("{}:{input}", self.0)
    }
}

#[test]
fn html_platform_state_lifecycle_and_sorted_app_ids() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("zeta"));
    assert!(format!("{state:?}").contains("app_count: 0"));

    state.register("zeta", Arc::new(StaticDriver("z")));
    state.register("alpha", Arc::new(StaticDriver("a")));
    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("alpha"));
    assert!(state.contains("zeta"));
    assert_eq!(
        state.app_ids(),
        vec![String::from("alpha"), String::from("zeta")]
    );
    assert!(format!("{state:?}").contains("app_count: 2"));

    assert!(state.unregister("alpha"));
    assert!(!state.unregister("alpha"));
    assert_eq!(state.len(), 1);
    assert_eq!(state.app_ids(), vec![String::from("zeta")]);
}

#[test]
fn render_view_to_html_escapes_plain_text_and_wires_action_route() {
    let html = render_view_to_html(
        "demo-app",
        "hello <script>alert(1)</script> & friends",
        "/native/demo-app",
    );
    assert!(html.contains("demo-app"));
    assert!(html.contains("/native/demo-app"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&amp; friends"));
}

#[test]
fn render_view_to_html_falls_back_cleanly_on_non_surface_json() {
    let html = render_view_to_html("fallback-app", "{not-valid-surface", "/native/fallback-app");
    assert!(html.contains("fallback-app"));
    assert!(html.contains("{not-valid-surface"));
    assert!(html.contains("/native/fallback-app"));
}
