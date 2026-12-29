//! Roc HTML platform state registry lifecycle, XSS-safe view rendering,
//! and router construction parity tests for `id-platform-html`
//! (Refs #5851, Refs #5855).

use std::sync::Arc;

use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

#[derive(Debug)]
struct ParityDriver {
    label: String,
}

impl HtmlAppDriver for ParityDriver {
    fn view(&self) -> String {
        format!("View for {}", self.label)
    }

    fn handle_input(&self, input: &str) -> String {
        format!("{}:{input}", self.label)
    }
}

#[test]
fn html_platform_state_supports_multi_app_register_list_and_unregister() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("super-app"));

    state.register(
        "super-app",
        Arc::new(ParityDriver {
            label: "super".to_owned(),
        }),
    );
    state.register(
        "notes-app",
        Arc::new(ParityDriver {
            label: "notes".to_owned(),
        }),
    );

    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("super-app"));
    assert!(state.contains("notes-app"));

    let mut ids = state.app_ids();
    ids.sort();
    assert_eq!(ids, vec!["notes-app".to_owned(), "super-app".to_owned()]);

    assert!(state.unregister("notes-app"));
    assert!(!state.unregister("notes-app"));
    assert_eq!(state.len(), 1);
    assert!(!state.contains("notes-app"));

    let _router = html_platform_router(state);
}

#[test]
fn render_view_to_html_escapes_html_metacharacters_and_embeds_action_route() {
    let html = render_view_to_html(
        "super-app",
        "Check <script>alert(\"xss\")</script> & 'quotes'",
        "/apps/super-app/input",
    );

    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&amp;"));
    assert!(!html.contains("<script>alert("));
    assert!(html.contains("/apps/super-app/input"));
}
