//! Metadata head rendering, anonymous spectator access policy, and HTML
//! platform state invariants for [`id_platform_html`].

use std::sync::Arc;

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};
use id_platform_html::{HtmlAppDriver, HtmlPlatformState, render_view_to_html};

struct StaticHtmlDriver;

impl HtmlAppDriver for StaticHtmlDriver {
    // Runtime adjudication (lane C r2): the trait's current surface is
    // view + handle_input (handle_request was replaced on main); the
    // driver is a registry filler and returns the same fixed view.
    fn view(&self) -> String {
        "Hello from Roc HTML".to_owned()
    }

    fn handle_input(&self, _input: &str) -> String {
        "Hello from Roc HTML".to_owned()
    }
}

#[test]
fn site_metadata_validates_title_and_urls_and_escapes_head_markup() {
    let blank = SiteMetadata {
        title: "   ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(blank.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");

    for bad_url in [
        "javascript:alert(1)",
        "data:text/html,<b>x</b>",
        "//evil.example/feed.xml",
        "ftp://files.example/atom.xml",
    ] {
        let bad = SiteMetadata {
            title: "Docs".to_owned(),
            canonical_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(
            bad.render_head(),
            Err(MetadataError::BadUrl),
            "expected BadUrl for `{bad_url}`"
        );
    }

    let meta = SiteMetadata {
        title: "A & B <Live>".to_owned(),
        description: Some("Quote \"safe\" & clean".to_owned()),
        canonical_url: Some("https://example.test/docs?a=1&b=2".to_owned()),
        og_type: None,
        og_image_url: Some("/assets/og.png".to_owned()),
        atom_feed_url: Some("/feed.xml".to_owned()),
    };
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let rendered = meta.render_head();
    assert!(rendered.is_ok());
    if let Ok(head) = rendered {
        assert!(head.contains("<title>A &amp; B &lt;Live&gt;</title>"));
        assert!(head.contains("content=\"Quote &quot;safe&quot; &amp; clean\""));
        assert!(
            head.contains(
                "<link rel=\"canonical\" href=\"https://example.test/docs?a=1&amp;b=2\">"
            )
        );
        assert!(head.contains("<meta property=\"og:type\" content=\"website\">"));
        assert!(head.contains("<meta property=\"og:image\" content=\"/assets/og.png\">"));
        assert!(head.contains("type=\"application/atom+xml\""));
    }
}

#[test]
fn anonymous_access_defaults_closed_and_enforces_spectator_read_ceiling() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert!(!default_policy.allows_read_route("/native/weather"));
    assert_eq!(
        default_policy.authorize("/native/weather", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );

    let spectator =
        AnonymousAccess::spectator(["/native/weather".to_owned(), "/native/status".to_owned()]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/native/weather"));
    assert!(!spectator.allows_read_route("/native/admin"));

    assert_eq!(
        spectator.authorize("/native/weather", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        spectator.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
}

#[test]
fn html_platform_state_registry_and_view_rendering_work_deterministically() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.unregister("notes"));

    state.register("zeta", Arc::new(StaticHtmlDriver));
    state.register("alpha", Arc::new(StaticHtmlDriver));
    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("alpha"));
    assert_eq!(state.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);

    assert!(state.unregister("alpha"));
    assert!(!state.contains("alpha"));
    assert_eq!(state.app_ids(), vec!["zeta".to_owned()]);

    let html = render_view_to_html("zeta", "Welcome <script>x</script>", "/apps/zeta/action");
    assert!(html.contains("Welcome"));
    assert!(!html.contains("<script>x</script>"));
}
