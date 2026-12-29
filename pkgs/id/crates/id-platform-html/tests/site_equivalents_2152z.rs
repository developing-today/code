//! Additive security and policy regression tests for `id_platform_html::site_equivalents` (Refs #21555).

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn metadata_rejects_empty_and_whitespace_only_titles() {
    let empty = SiteMetadata::default();
    assert_eq!(empty.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert!(!empty.has_atom_feed());
    assert_eq!(empty.effective_og_type(), "website");

    let spaces = SiteMetadata {
        title: "   \t\n  ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(spaces.render_head(), Err(MetadataError::EmptyTitle));
}

#[test]
fn metadata_escapes_html_and_rejects_disallowed_url_schemes() {
    let safe = SiteMetadata {
        title: "Docs & <Notes> \"v1\" 'edge'".to_owned(),
        description: Some("1 < 2 & \"quoted\"".to_owned()),
        canonical_url: Some("https://example.org/docs?a=1&b=2".to_owned()),
        og_type: Some("article\"<script>".to_owned()),
        og_image_url: Some("http://cdn.example.org/card.png".to_owned()),
        atom_feed_url: Some("/feed.atom".to_owned()),
    };
    assert!(safe.has_atom_feed());
    assert_eq!(safe.effective_og_type(), "article\"<script>");

    let rendered = safe.render_head();
    assert!(rendered.is_ok());
    if let Ok(head) = rendered {
        assert!(
            head.contains("<title>Docs &amp; &lt;Notes&gt; &quot;v1&quot; &#39;edge&#39;</title>")
        );
        assert!(head.contains("content=\"1 &lt; 2 &amp; &quot;quoted&quot;\""));
        assert!(head.contains("href=\"https://example.org/docs?a=1&amp;b=2\""));
        assert!(head.contains("content=\"article&quot;&lt;script&gt;\""));
        assert!(head.contains("href=\"/feed.atom\""));
        assert!(!head.contains("<script>"));
    }

    for bad_url in [
        "javascript:alert(1)",
        "data:text/html,<svg>",
        "//evil.example.org/phish",
        "relative/path.png",
        "ftp://files.example.org/a",
    ] {
        let bad_canonical = SiteMetadata {
            title: "Site".to_owned(),
            canonical_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_canonical.render_head(), Err(MetadataError::BadUrl));

        let bad_image = SiteMetadata {
            title: "Site".to_owned(),
            og_image_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_image.render_head(), Err(MetadataError::BadUrl));

        let bad_atom = SiteMetadata {
            title: "Site".to_owned(),
            atom_feed_url: Some(bad_url.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(bad_atom.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
}

#[test]
fn anonymous_access_is_fail_closed_and_enforces_read_only_spectator_ceiling() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert!(!default_policy.allows_read_route("/public/home"));
    assert_eq!(
        default_policy.authorize("/public/home", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        default_policy.authorize("/public/home", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );

    let spectator = AnonymousAccess::spectator([
        "/public/home".to_owned(),
        "/public/status".to_owned(),
        "/public/home".to_owned(),
    ]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/public/home"));
    assert!(!spectator.allows_read_route("/admin"));

    assert_eq!(
        spectator.authorize("/public/home", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/public/status", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/public/home", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        spectator.authorize("/admin", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        spectator.authorize("/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );

    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
