//! HTML platform state, semantic HTML5 rendering, and site_equivalents contract tests.
#![allow(missing_docs)]

use std::sync::Arc;

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};
use id_platform_html::{HtmlAppDriver, HtmlPlatformState, render_view_to_html};

struct StaticHtmlDriver;

impl HtmlAppDriver for StaticHtmlDriver {
    fn view(&self) -> String {
        "Hello from Roc HTML".to_owned()
    }

    fn handle_input(&self, _input: &str) -> String {
        "Updated".to_owned()
    }
}

#[test]
fn html_platform_state_manages_registered_apps() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);

    state.register("home", Arc::new(StaticHtmlDriver));
    assert!(!state.is_empty());
    assert_eq!(state.len(), 1);
    assert!(state.contains("home"));
    assert_eq!(state.app_ids(), vec!["home".to_owned()]);

    assert!(state.unregister("home"));
    assert!(!state.unregister("home"));
    assert!(state.is_empty());
}

#[test]
fn render_view_to_html_escapes_plain_text_into_valid_document() {
    let html = render_view_to_html("notes", "Check <script>alert(1)</script>", "/app/notes/act");
    assert!(html.contains("<!DOCTYPE html>") || html.contains("<html"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn site_metadata_validates_title_and_urls_and_escapes_head()
-> Result<(), Box<dyn std::error::Error>> {
    let empty_title = SiteMetadata {
        title: "   ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(empty_title.render_head(), Err(MetadataError::EmptyTitle));

    let bad_scheme = SiteMetadata {
        title: "Demo".to_owned(),
        canonical_url: Some("javascript:alert(1)".to_owned()),
        ..SiteMetadata::default()
    };
    assert_eq!(bad_scheme.render_head(), Err(MetadataError::BadUrl));

    let valid = SiteMetadata {
        title: "Docs & Notes".to_owned(),
        description: Some("Pure Roc <HTML5>".to_owned()),
        canonical_url: Some("https://example.test/docs".to_owned()),
        og_type: None,
        og_image_url: Some("/static/card.png".to_owned()),
        atom_feed_url: Some("/feed.atom".to_owned()),
    };
    assert!(valid.has_atom_feed());
    assert_eq!(valid.effective_og_type(), "website");

    let head = valid.render_head()?;
    assert!(head.contains("<title>Docs &amp; Notes</title>"));
    assert!(head.contains("application/atom+xml"));
    assert!(head.contains("https://example.test/docs"));
    Ok(())
}

#[test]
fn anonymous_access_fails_closed_for_disabled_and_write_actions() {
    let disabled = AnonymousAccess::default();
    assert!(!disabled.is_enabled());
    assert_eq!(disabled.route_count(), 0);
    assert_eq!(
        disabled.authorize("/", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );

    let spectator = AnonymousAccess::spectator(["/".to_owned(), "/docs".to_owned()]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/docs"));
    assert!(!spectator.allows_read_route("/admin"));
    assert_eq!(spectator.authorize("/docs", GuestAction::Read), Ok(()));
    assert!(spectator.authorize("/docs", GuestAction::Write).is_err());
    assert!(spectator.authorize("/admin", GuestAction::Read).is_err());
}
