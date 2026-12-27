#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_escapes_html_and_rejects_unsafe_urls() {
    let empty = SiteMetadata::default();
    assert_eq!(empty.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");

    let xss_url = SiteMetadata {
        title: "Demo".to_owned(),
        canonical_url: Some("javascript:alert(1)".to_owned()),
        ..SiteMetadata::default()
    };
    assert_eq!(xss_url.render_head(), Err(MetadataError::BadUrl));
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");

    let scheme_rel = SiteMetadata {
        title: "Demo".to_owned(),
        og_image_url: Some("//evil.example/img.png".to_owned()),
        ..SiteMetadata::default()
    };
    assert_eq!(scheme_rel.render_head(), Err(MetadataError::BadUrl));

    let valid = SiteMetadata {
        title: "App <1> & \"Quotes\"".to_owned(),
        description: Some("Safe 'desc' <tag>".to_owned()),
        canonical_url: Some("https://example.org/app".to_owned()),
        og_type: None,
        og_image_url: Some("/static/og.png".to_owned()),
        atom_feed_url: Some("/feed.xml".to_owned()),
    };
    assert!(valid.has_atom_feed());
    assert_eq!(valid.effective_og_type(), "website");

    let head = valid.render_head().unwrap();
    assert!(head.contains("<title>App &lt;1&gt; &amp; &quot;Quotes&quot;</title>"));
    assert!(head.contains("Safe &#39;desc&#39; &lt;tag&gt;"));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(head.contains("type=\"application/atom+xml\""));
}

#[test]
fn anonymous_access_fails_closed_by_default_and_enforces_spectator_ceiling() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert_eq!(
        default_policy.authorize("/native/weather", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let spectator = AnonymousAccess::spectator([
        "/native/weather".to_owned(),
        "/native/status".to_owned(),
    ]);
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
    assert_eq!(
        spectator.authorize("/native/private", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
}
