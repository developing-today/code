//! Integration tests for `id_platform_html::site_equivalents` (#21555):
//! HTML escaping of declarative SEO/OpenGraph/Atom metadata, URL-scheme
//! sanitization, and fail-closed `AnonymousAccess` spectator enforcement.

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_escapes_html_and_defaults_og_type_to_website() -> Result<(), MetadataError> {
    let meta = SiteMetadata {
        title: r#"Roc <App> & "Friends""#.to_owned(),
        description: Some("Fast 'zero-WASM' <sites>".to_owned()),
        canonical_url: Some("https://example.org/app?a=1&b=2".to_owned()),
        og_type: None,
        og_image_url: Some("/assets/card.png".to_owned()),
        atom_feed_url: Some("/feed.atom".to_owned()),
    };

    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head()?;
    assert!(head.contains("<title>Roc &lt;App&gt; &amp; &quot;Friends&quot;</title>"));
    assert!(head.contains("Fast &#39;zero-WASM&#39; &lt;sites&gt;"));
    assert!(head.contains("href=\"https://example.org/app?a=1&amp;b=2\""));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(head.contains("property=\"og:image\" content=\"/assets/card.png\""));
    assert!(head.contains("type=\"application/atom+xml\""));
    Ok(())
}

#[test]
fn site_metadata_rejects_empty_title_and_unsafe_url_schemes() {
    let blank = SiteMetadata {
        title: "   ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(blank.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");

    for bad_url in [
        "javascript:alert(1)",
        "data:text/html,hi",
        "//evil.example/path",
        "relative/path.png",
        "ftp://example.org/file",
    ] {
        let m1 = SiteMetadata {
            title: "Ok".to_owned(),
            canonical_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m1.render_head(), Err(MetadataError::BadUrl));

        let m2 = SiteMetadata {
            title: "Ok".to_owned(),
            og_image_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m2.render_head(), Err(MetadataError::BadUrl));

        let m3 = SiteMetadata {
            title: "Ok".to_owned(),
            atom_feed_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m3.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
}

#[test]
fn anonymous_access_fails_closed_by_default_and_enforces_read_only_spectator_routes() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert!(!default_policy.allows_read_route("/native/demo"));
    assert_eq!(
        default_policy.authorize("/native/demo", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let spectator =
        AnonymousAccess::spectator(["/native/demo".to_owned(), "/native/docs".to_owned()]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/native/demo"));
    assert!(!spectator.allows_read_route("/native/admin"));

    assert_eq!(
        spectator.authorize("/native/demo", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/native/demo", GuestAction::Write),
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
