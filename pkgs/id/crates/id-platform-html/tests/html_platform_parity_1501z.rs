//! Site metadata head rendering, anonymous spectator access ceiling, HTML5
//! escaping, and multi-app platform state parity tests for `id-platform-html`
//! (Refs #5781, #3447).

use std::error::Error;
use std::sync::Arc;

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, SiteMetadata,
};
use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};

struct TaggedHtmlDriver {
    label: &'static str,
}

impl HtmlAppDriver for TaggedHtmlDriver {
    fn view(&self) -> String {
        format!("view:{}", self.label)
    }

    fn handle_input(&self, input: &str) -> String {
        format!("{}:{input}", self.label)
    }
}

#[test]
fn site_metadata_head_rendering_and_atom_feed_flags() -> Result<(), Box<dyn Error>> {
    let meta = SiteMetadata {
        title: "Roc Super App".to_owned(),
        description: Some("Unified cross-platform HTML5 surface".to_owned()),
        canonical_url: Some("https://example.org/roc-super".to_owned()),
        og_type: None,
        og_image_url: None,
        atom_feed_url: Some("https://example.org/roc-super/feed.xml".to_owned()),
    };

    assert!(meta.has_atom_feed());
    assert!(!meta.effective_og_type().is_empty());

    let head = meta.render_head()?;
    assert!(head.contains("Roc Super App"));
    assert!(head.contains("https://example.org/roc-super"));
    assert!(head.contains("https://example.org/roc-super/feed.xml"));

    Ok(())
}

#[test]
fn anonymous_access_enforces_default_closed_and_spectator_read_ceiling() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/native/weather"));

    let closed_read = closed.authorize("/native/weather", GuestAction::Read);
    assert_eq!(closed_read, Err(AnonymousError::NotEnabled));
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let spectator =
        AnonymousAccess::spectator(["/native/weather".to_owned(), "/docs/guide".to_owned()]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/native/weather"));
    assert!(!spectator.allows_read_route("/admin"));

    assert_eq!(
        spectator.authorize("/native/weather", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");

    assert_eq!(
        spectator.authorize("/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}

#[test]
fn html_escaping_and_multi_app_state_isolation() {
    let rendered = render_view_to_html(
        "roc-html",
        "Check <b>bold</b> & \"quoted\" text",
        "/roc-html/action",
    );
    assert!(rendered.contains("&lt;b&gt;bold&lt;/b&gt;"));
    assert!(rendered.contains("&amp;"));
    assert!(!rendered.contains("<b>bold</b>"));
    assert!(rendered.contains("/roc-html/action"));

    let state = HtmlPlatformState::new();
    state.register("one", Arc::new(TaggedHtmlDriver { label: "1" }));
    state.register("two", Arc::new(TaggedHtmlDriver { label: "2" }));
    assert_eq!(state.len(), 2);
    assert!(state.contains("one"));
    assert!(state.contains("two"));

    assert!(state.unregister("one"));
    assert!(!state.contains("one"));
    assert_eq!(state.len(), 1);
    assert_eq!(state.app_ids(), vec!["two".to_owned()]);

    let _router = html_platform_router(state);
}
