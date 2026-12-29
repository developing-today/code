//! Semantic HTML5 escaping, platform state lifecycle, and Axum router
//! construction parity tests for `id-platform-html` (Refs #5855).

use std::sync::Arc;

use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

struct ParityHtmlDriver;

impl HtmlAppDriver for ParityHtmlDriver {
    fn view(&self) -> String {
        "Roc HTML Parity".to_owned()
    }

    fn handle_input(&self, input: &str) -> String {
        format!("handled:{input}")
    }
}

#[test]
fn html_render_escapes_special_characters_and_embeds_action_route() {
    let rendered = render_view_to_html(
        "roc-web",
        "Safe <script>alert(1)</script> & \"quotes\"",
        "/roc-web/submit",
    );
    assert!(rendered.contains("&lt;script&gt;"));
    assert!(rendered.contains("&amp;"));
    assert!(!rendered.contains("<script>alert(1)</script>"));
    assert!(rendered.contains("/roc-web/submit"));
}

#[test]
fn html_platform_state_lifecycle_register_list_and_unregister() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("roc-web"));

    state.register("roc-web", Arc::new(ParityHtmlDriver));
    assert!(!state.is_empty());
    assert_eq!(state.len(), 1);
    assert!(state.contains("roc-web"));
    assert_eq!(state.app_ids(), vec!["roc-web".to_owned()]);

    assert!(state.unregister("roc-web"));
    assert!(!state.unregister("roc-web"));
    assert!(state.is_empty());
}

#[test]
fn html_platform_router_constructs_for_registered_apps() {
    let state = HtmlPlatformState::new();
    state.register("roc-web", Arc::new(ParityHtmlDriver));
    let _router = html_platform_router(state);
}
