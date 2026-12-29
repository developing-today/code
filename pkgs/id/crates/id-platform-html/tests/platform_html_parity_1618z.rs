//! Multi-app registry isolation, replacement semantics, and HTML5 attribute/body
//! escaping parity tests for `id-platform-html` (Refs #5855, Refs #5781).

use std::sync::Arc;

use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

struct LabelDriver(&'static str);

impl HtmlAppDriver for LabelDriver {
    fn view(&self) -> String {
        self.0.to_owned()
    }

    fn handle_input(&self, input: &str) -> String {
        format!("{}:{input}", self.0)
    }
}

#[test]
fn html_platform_state_supports_multi_app_registration_replacement_and_removal() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());

    state.register("alpha", Arc::new(LabelDriver("v1")));
    state.register("beta", Arc::new(LabelDriver("v1")));
    assert_eq!(state.len(), 2);
    assert!(state.contains("alpha"));
    assert!(state.contains("beta"));

    // Re-registering an existing app_id replaces it without increasing count.
    state.register("alpha", Arc::new(LabelDriver("v2")));
    assert_eq!(state.len(), 2);

    let mut ids = state.app_ids();
    ids.sort();
    assert_eq!(ids, vec!["alpha".to_owned(), "beta".to_owned()]);

    assert!(state.unregister("alpha"));
    assert!(!state.contains("alpha"));
    assert!(state.contains("beta"));
    assert_eq!(state.len(), 1);

    let _router = html_platform_router(state);
}

#[test]
fn render_view_to_html_escapes_body_and_preserves_action_route() {
    let raw = "Title <img src=x onerror=alert(1)> & \"quote\"";
    let html = render_view_to_html("roc-core-1618z", raw, "/roc-core-1618z/act");
    assert!(html.contains("&lt;img"));
    assert!(html.contains("&amp;"));
    assert!(!html.contains("<img src=x onerror=alert(1)>"));
    assert!(html.contains("/roc-core-1618z/act"));
}
