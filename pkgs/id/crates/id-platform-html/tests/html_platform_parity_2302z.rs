//! Cross-platform parity tests for `id-platform-html` SiteMetadata head rendering,
//! AnonymousAccess spectator policy enforcement, and HTML5 view escaping.

use id_platform_html::render_view_to_html;
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_renders_escaped_head_and_rejects_empty_title_or_unsafe_urls() {
    let meta = SiteMetadata {
        title: "Roc <Core> & Framework".to_owned(),
        description: Some("Shared \"pure\" apps".to_owned()),
        canonical_url: Some("https://example.org/roc".to_owned()),
        og_type: None,
        og_image_url: Some("https://example.org/og.png".to_owned()),
        atom_feed_url: Some("/roc/feed.atom".to_owned()),
    };
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head();
    assert!(head.is_ok());
    if let Ok(rendered) = head {
        assert!(rendered.contains("<title>Roc &lt;Core&gt; &amp; Framework</title>"));
        assert!(rendered.contains("og:type\" content=\"website\""));
        assert!(rendered.contains("rel=\"canonical\" href=\"https://example.org/roc\""));
        assert!(rendered.contains("type=\"application/atom+xml\""));
    }

    let empty_title = SiteMetadata {
        title: "   ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(empty_title.render_head(), Err(MetadataError::EmptyTitle));

    let bad_url = SiteMetadata {
        title: "Valid".to_owned(),
        canonical_url: Some("javascript:alert(1)".to_owned()),
        ..SiteMetadata::default()
    };
    assert_eq!(bad_url.render_head(), Err(MetadataError::BadUrl));
}

#[test]
fn anonymous_access_defaults_closed_and_enforces_read_only_spectator_routes() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/public"));
    assert_eq!(
        closed.authorize("/public", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let spectator =
        AnonymousAccess::spectator(["/native/weather".to_owned(), "/native/status".to_owned()]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/native/weather"));
    assert!(!spectator.allows_read_route("/native/private"));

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
        spectator.authorize("/native/private", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}

#[test]
fn render_view_to_html_escapes_script_tags_and_preserves_action_route() {
    let html = render_view_to_html(
        "roc-parity-2302z",
        "Hello <script>alert(1)</script> & world",
        "/roc-parity-2302z/act",
    );
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("/roc-parity-2302z/act"));
}
