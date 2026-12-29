//! Regression tests for declarative SEO/OpenGraph/Atom metadata escaping and
//! fail-closed public-anonymous spectator ceilings in `id-platform-html` (#21555).

use std::error::Error;

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_escapes_html_and_emits_expected_head_tags() -> Result<(), Box<dyn Error>> {
    let meta = SiteMetadata {
        title: "Docs & <Guides> \"v1\" 'beta'".to_owned(),
        description: Some("A <script>alert(1)</script> safe summary".to_owned()),
        canonical_url: Some("https://example.org/docs/guide".to_owned()),
        og_type: None,
        og_image_url: Some("/static/og.png".to_owned()),
        atom_feed_url: Some("http://example.org/feed.atom".to_owned()),
    };

    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head()?;
    assert!(head.contains("<title>Docs &amp; &lt;Guides&gt; &quot;v1&quot; &#39;beta&#39;</title>"));
    assert!(head.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!head.contains("<script>"));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(head.contains("property=\"og:image\" content=\"/static/og.png\""));
    assert!(head.contains("application/atom+xml"));
    assert!(head.contains("https://example.org/docs/guide"));
    Ok(())
}

#[test]
fn site_metadata_rejects_empty_title_and_disallowed_url_schemes() {
    let blank_title = SiteMetadata {
        title: "   \t\n".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(blank_title.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");

    for bad_url in [
        "javascript:alert(1)",
        "data:text/html,<h1>x</h1>",
        "//evil.example/hijack",
        "relative/path.png",
        "ftp://example.org/file",
    ] {
        let bad_canonical = SiteMetadata {
            title: "Safe".to_owned(),
            canonical_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_canonical.render_head(), Err(MetadataError::BadUrl));

        let bad_image = SiteMetadata {
            title: "Safe".to_owned(),
            og_image_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_image.render_head(), Err(MetadataError::BadUrl));

        let bad_atom = SiteMetadata {
            title: "Safe".to_owned(),
            atom_feed_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_atom.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
}

#[test]
fn anonymous_access_fails_closed_by_default_and_enforces_spectator_ceiling() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert!(!default_policy.allows_read_route("/native/weather"));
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
    assert!(!spectator.allows_read_route("/native/admin"));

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
        spectator.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
