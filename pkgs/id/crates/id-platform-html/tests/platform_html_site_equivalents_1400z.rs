//! Integration tests for `id_platform_html::site_equivalents` (#21555).

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn render_head_escapes_all_fields_and_supports_root_relative_and_http_urls() -> Result<(), String> {
    let meta = SiteMetadata {
        title: "Docs & Guides <v1> \"Alpha\" 'Beta'".to_owned(),
        description: Some("Fast <zero-wasm> & 'pure'".to_owned()),
        canonical_url: Some("http://localhost:8080/docs?a=1&b=2".to_owned()),
        og_type: Some("article".to_owned()),
        og_image_url: Some("/static/og.png".to_owned()),
        atom_feed_url: Some("https://example.org/atom.xml".to_owned()),
    };

    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article");

    let head = meta.render_head().map_err(|err| err.to_string())?;
    assert!(
        head.contains(
            "<title>Docs &amp; Guides &lt;v1&gt; &quot;Alpha&quot; &#39;Beta&#39;</title>"
        )
    );
    assert!(head.contains("content=\"Fast &lt;zero-wasm&gt; &amp; &#39;pure&#39;\""));
    assert!(head.contains("rel=\"canonical\" href=\"http://localhost:8080/docs?a=1&amp;b=2\""));
    assert!(head.contains("property=\"og:type\" content=\"article\""));
    assert!(head.contains("property=\"og:image\" content=\"/static/og.png\""));
    assert!(head.contains("href=\"https://example.org/atom.xml\""));
    Ok(())
}

#[test]
fn render_head_rejects_empty_title_and_disallowed_urls_in_every_url_field() {
    let empty_title = SiteMetadata {
        title: " \t\n ".to_owned(),
        ..SiteMetadata::default()
    };
    let err = empty_title.render_head().err();
    assert_eq!(err, Some(MetadataError::EmptyTitle));
    assert_eq!(err.map(|e| e.class()), Some("empty_title"));

    let bad_urls = [
        "javascript:alert(1)",
        "data:image/svg+xml,<svg/>",
        "//cdn.example.org/img.png",
        "relative/path.xml",
        "vbscript:msgbox(1)",
    ];
    for bad in bad_urls {
        let m_canon = SiteMetadata {
            title: "Site".to_owned(),
            canonical_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_canon.render_head(), Err(MetadataError::BadUrl));

        let m_img = SiteMetadata {
            title: "Site".to_owned(),
            og_image_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_img.render_head(), Err(MetadataError::BadUrl));

        let m_atom = SiteMetadata {
            title: "Site".to_owned(),
            atom_feed_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_atom.render_head(), Err(MetadataError::BadUrl));
    }
}

#[test]
fn anonymous_access_fails_closed_by_default_and_enforces_read_only_spectator_ceiling() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/"));
    assert_eq!(
        closed.authorize("/", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        closed.authorize("/", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    // Duplicate routes deduplicate cleanly in BTreeSet.
    let spectator = AnonymousAccess::spectator([
        "/native/home".to_owned(),
        "/native/home".to_owned(),
        "/native/feed".to_owned(),
    ]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/native/home"));
    assert!(spectator.allows_read_route("/native/feed"));
    assert!(!spectator.allows_read_route("/native/settings"));

    assert_eq!(
        spectator.authorize("/native/home", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/native/home", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");

    assert_eq!(
        spectator.authorize("/native/settings", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
