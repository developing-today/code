//! Contract tests for `id_platform_html::site_equivalents` (#21555).
//!
//! Verifies declarative `<head>` metadata escaping, URL scheme allowlisting,
//! default-closed `AnonymousAccess`, and server-side authorization precedence.

use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

fn valid_metadata() -> SiteMetadata {
    SiteMetadata {
        title: "Field Notes".to_owned(),
        description: Some("Daily logs & readings".to_owned()),
        canonical_url: Some("https://example.org/notes".to_owned()),
        og_type: None,
        og_image_url: Some("http://example.org/card.png".to_owned()),
        atom_feed_url: Some("/notes/feed.atom".to_owned()),
    }
}

#[test]
fn metadata_helpers_escaping_and_error_classes_hold() -> Result<(), MetadataError> {
    let mut meta = valid_metadata();
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    meta.og_type = Some("article".to_owned());
    let head = meta.render_head()?;
    assert!(head.contains("<title>Field Notes</title>"));
    assert!(head.contains("content=\"Daily logs &amp; readings\""));
    assert!(head.contains("property=\"og:type\" content=\"article\""));
    assert!(head.contains("href=\"/notes/feed.atom\""));

    meta.atom_feed_url = None;
    assert!(!meta.has_atom_feed());
    let no_atom = meta.render_head()?;
    assert!(!no_atom.contains("application/atom+xml"));

    meta.title = "O'Brien <\"script\"> & Co".to_owned();
    let escaped = meta.render_head()?;
    assert!(!escaped.contains("<\"script\">"));
    assert!(escaped.contains("O&#39;Brien &lt;&quot;script&quot;&gt; &amp; Co"));

    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    Ok(())
}

#[test]
fn metadata_rejects_blank_title_and_disallowed_url_schemes() {
    let mut blank = valid_metadata();
    blank.title = "   \t\n ".to_owned();
    assert_eq!(blank.render_head(), Err(MetadataError::EmptyTitle));

    let disallowed = [
        "javascript:alert(1)",
        "data:text/html,<h1>x</h1>",
        "vbscript:msgbox(1)",
        "//evil.example/path",
        "relative/path.atom",
        "",
    ];

    for bad in disallowed {
        let mut canonical = valid_metadata();
        canonical.canonical_url = Some(bad.to_owned());
        assert_eq!(canonical.render_head(), Err(MetadataError::BadUrl));

        let mut image = valid_metadata();
        image.og_image_url = Some(bad.to_owned());
        assert_eq!(image.render_head(), Err(MetadataError::BadUrl));

        let mut atom = valid_metadata();
        atom.atom_feed_url = Some(bad.to_owned());
        assert_eq!(atom.render_head(), Err(MetadataError::BadUrl));
    }
}

#[test]
fn anonymous_access_is_fail_closed_and_enforces_precedence() {
    let default_policy = AnonymousAccess::default();
    assert!(!default_policy.is_enabled());
    assert_eq!(default_policy.route_count(), 0);
    assert!(!default_policy.allows_read_route("/"));
    assert_eq!(
        default_policy.authorize("/", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        default_policy.authorize("/", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );

    let spectator = AnonymousAccess::spectator([
        "/native/weather".to_owned(),
        "/native/weather".to_owned(),
        "/native/notes".to_owned(),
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
    assert_eq!(
        spectator.authorize("/native/admin", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        spectator.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );

    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
