//! Additive contract tests for `id_platform_html::site_equivalents` (Refs #21555).

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_helpers_and_full_head_emission() -> Result<(), MetadataError> {
    let mut meta = SiteMetadata {
        title: "Roc & HTML <App>".to_owned(),
        description: Some("Quote \"test\" & 'single'".to_owned()),
        canonical_url: Some("https://example.org/app".to_owned()),
        og_type: None,
        og_image_url: Some("http://cdn.example.org/card.png".to_owned()),
        atom_feed_url: None,
    };
    assert!(!meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    meta.og_type = Some("article".to_owned());
    meta.atom_feed_url = Some("/app/feed.atom".to_owned());
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article");

    let head = meta.render_head()?;
    assert!(head.contains("<title>Roc &amp; HTML &lt;App&gt;</title>"));
    assert!(head.contains("content=\"Quote &quot;test&quot; &amp; &#39;single&#39;\""));
    assert!(head.contains("<link rel=\"canonical\" href=\"https://example.org/app\">"));
    assert!(head.contains("<meta property=\"og:type\" content=\"article\">"));
    assert!(
        head.contains("<meta property=\"og:image\" content=\"http://cdn.example.org/card.png\">")
    );
    assert!(head.contains("type=\"application/atom+xml\""));
    assert!(head.contains("href=\"/app/feed.atom\""));
    Ok(())
}

#[test]
fn site_metadata_rejects_empty_title_and_disallowed_urls_across_all_url_fields() {
    let empty = SiteMetadata {
        title: " \t\n ".to_owned(),
        ..SiteMetadata::default()
    };
    let err = empty.render_head().err();
    assert_eq!(err, Some(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert!(!MetadataError::EmptyTitle.to_string().is_empty());

    let bad_urls = [
        "javascript:alert(1)",
        "data:text/html,hi",
        "//scheme-relative.example/path",
        "relative/no-leading-slash",
        "mailto:user@example.org",
    ];
    for bad in bad_urls {
        let m_canon = SiteMetadata {
            title: "Ok".to_owned(),
            canonical_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_canon.render_head().err(), Some(MetadataError::BadUrl));

        let m_img = SiteMetadata {
            title: "Ok".to_owned(),
            og_image_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_img.render_head().err(), Some(MetadataError::BadUrl));

        let m_atom = SiteMetadata {
            title: "Ok".to_owned(),
            atom_feed_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_atom.render_head().err(), Some(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert!(!MetadataError::BadUrl.to_string().is_empty());
}

#[test]
fn anonymous_access_is_fail_closed_and_enforces_precedence() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/native/status"));
    // NotEnabled takes precedence over Write and undeclared route checks.
    assert_eq!(
        closed.authorize("/native/status", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        closed.authorize("/native/status", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert!(!AnonymousError::NotEnabled.to_string().is_empty());

    // Spectator deduplicates routes and permits only declared reads.
    let policy = AnonymousAccess::spectator([
        "/native/status".to_owned(),
        "/native/status".to_owned(),
        "/native/feed".to_owned(),
    ]);
    assert!(policy.is_enabled());
    assert_eq!(policy.route_count(), 2);
    assert!(policy.allows_read_route("/native/status"));
    assert!(policy.allows_read_route("/native/feed"));
    assert!(!policy.allows_read_route("/native/admin"));

    assert_eq!(
        policy.authorize("/native/status", GuestAction::Read),
        Ok(())
    );
    assert_eq!(policy.authorize("/native/feed", GuestAction::Read), Ok(()));

    // Write is refused with ExceedsCeiling even on undeclared routes.
    assert_eq!(
        policy.authorize("/native/status", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        policy.authorize("/native/admin", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert!(!AnonymousError::ExceedsCeiling.to_string().is_empty());

    // Undeclared reads are refused with RouteNotDeclared.
    assert_eq!(
        policy.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
    assert!(!AnonymousError::RouteNotDeclared.to_string().is_empty());
}
