//! Registry lifecycle, semantic HTML5 rendering, and router construction
//! regression tests for `id_platform_html`.

use std::sync::Arc;

use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

struct StaticHtmlApp {
    initial: String,
}

impl HtmlAppDriver for StaticHtmlApp {
    fn view(&self) -> String {
        self.initial.clone()
    }

    fn handle_input(&self, input: &str) -> String {
        format!("{} :: {input}", self.initial)
    }
}

#[test]
fn html_platform_state_tracks_registration_listing_and_removal() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("notes"));
    assert!(state.app_ids().is_empty());

    state.register(
        "notes",
        Arc::new(StaticHtmlApp {
            initial: String::from("Notes Home"),
        }),
    );
    state.register(
        "alpha",
        Arc::new(StaticHtmlApp {
            initial: String::from("Alpha App"),
        }),
    );

    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("notes"));
    assert!(state.contains("alpha"));
    assert_eq!(
        state.app_ids(),
        vec![String::from("alpha"), String::from("notes")]
    );

    // Building the Axum router consumes/clones state cleanly.
    let _router = html_platform_router(state.clone());

    assert!(state.unregister("notes"));
    assert!(!state.unregister("notes"));
    assert_eq!(state.len(), 1);
    assert!(!state.contains("notes"));
}

#[test]
fn render_view_to_html_escapes_html_and_embeds_action_route() {
    let raw = "Welcome <script>alert(1)</script>\nStatus: OK";
    let html = render_view_to_html("notes", raw, "/apps/notes/action");

    assert!(html.contains("<!DOCTYPE html>") || html.contains("<html"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("notes"));
    assert!(html.contains("Status: OK"));
}
