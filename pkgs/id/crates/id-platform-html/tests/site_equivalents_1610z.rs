//! Integration tests for website-equivalents metadata emission and
//! fail-closed public-anonymous spectator access (#21555).

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn site_metadata_helpers_escaping_and_url_allowlist() -> Result<(), String> {
    let minimal = SiteMetadata {
        title: "Docs & Notes <v1>".to_owned(),
        ..SiteMetadata::default()
    };
    assert!(!minimal.has_atom_feed());
    assert_eq!(minimal.effective_og_type(), "website");

    let head = minimal.render_head().map_err(|err| err.to_string())?;
    assert!(head.contains("<title>Docs &amp; Notes &lt;v1&gt;</title>"));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(!head.contains("application/atom+xml"));

    let full = SiteMetadata {
        title: "Field Log".to_owned(),
        description: Some("Daily 'status' & \"notes\"".to_owned()),
        canonical_url: Some("https://id.example.org/log".to_owned()),
        og_type: Some("article".to_owned()),
        og_image_url: Some("/assets/card.png".to_owned()),
        atom_feed_url: Some("/log/atom.xml".to_owned()),
    };
    assert!(full.has_atom_feed());
    assert_eq!(full.effective_og_type(), "article");
    let full_head = full.render_head().map_err(|err| err.to_string())?;
    assert!(full_head.contains("&#39;status&#39; &amp; &quot;notes&quot;"));
    assert!(full_head.contains("property=\"og:type\" content=\"article\""));
    assert!(full_head.contains("href=\"/log/atom.xml\""));

    // Blank title and non-allowlisted URLs fail closed.
    let blank_title = SiteMetadata {
        title: "   ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(blank_title.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");

    for bad_url in [
        "javascript:alert(1)",
        "//cdn.example.org/pic.png",
        "relative/path.xml",
    ] {
        let mut with_bad_atom = full.clone();
        with_bad_atom.atom_feed_url = Some(bad_url.to_owned());
        assert_eq!(with_bad_atom.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    Ok(())
}

#[test]
fn anonymous_access_defaults_closed_and_enforces_spectator_ceiling() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/public/home"));
    assert_eq!(
        closed.authorize("/public/home", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let spectator = AnonymousAccess::spectator([
        "/public/home".to_owned(),
        "/public/feed.atom".to_owned(),
    ]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/public/home"));
    assert!(!spectator.allows_read_route("/admin/settings"));

    assert_eq!(
        spectator.authorize("/public/home", GuestAction::Read),
        Ok(())
    );
    assert_eq!(
        spectator.authorize("/public/home", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        spectator.authorize("/admin/settings", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
