//! Integration tests for `id-platform-html` site equivalents and HTML view rendering.
//!
//! Refs #21555.

use id_platform_html::render_view_to_html;
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

fn sample_metadata() -> SiteMetadata {
    SiteMetadata {
        title: "Core Platform Docs".to_owned(),
        description: Some("Unified HTML host surface for id apps".to_owned()),
        canonical_url: Some("https://id.developing.today/docs".to_owned()),
        og_type: None,
        og_image_url: Some("https://id.developing.today/og-card.png".to_owned()),
        atom_feed_url: Some("/docs/feed.atom".to_owned()),
    }
}

#[test]
fn site_metadata_renders_expected_head_tags_and_defaults() {
    let meta = sample_metadata();
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let rendered = meta.render_head();
    assert!(rendered.is_ok(), "valid metadata should render");
    if let Ok(head) = rendered {
        assert!(head.contains("<title>Core Platform Docs</title>"));
        assert!(head.contains(
            "<meta name=\"description\" content=\"Unified HTML host surface for id apps\">"
        ));
        assert!(head.contains(
            "<meta property=\"og:description\" content=\"Unified HTML host surface for id apps\">"
        ));
        assert!(
            head.contains("<link rel=\"canonical\" href=\"https://id.developing.today/docs\">")
        );
        assert!(head.contains("<meta property=\"og:title\" content=\"Core Platform Docs\">"));
        assert!(head.contains("<meta property=\"og:type\" content=\"website\">"));
        assert!(head.contains(
            "<meta property=\"og:image\" content=\"https://id.developing.today/og-card.png\">"
        ));
        assert!(head.contains(
            "<link rel=\"alternate\" type=\"application/atom+xml\" title=\"Core Platform Docs\" href=\"/docs/feed.atom\">"
        ));
    }
}

#[test]
fn site_metadata_escapes_html_special_characters() {
    let meta = SiteMetadata {
        title: "R&D <Alpha> \"v1\"".to_owned(),
        description: Some("Fast & <safe> \"host\"".to_owned()),
        canonical_url: Some("https://example.org/search?a=1&b=2".to_owned()),
        og_type: Some("article".to_owned()),
        og_image_url: None,
        atom_feed_url: None,
    };
    assert!(!meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article");

    let rendered = meta.render_head();
    assert!(rendered.is_ok(), "escaped metadata should render");
    if let Ok(head) = rendered {
        assert!(head.contains("<title>R&amp;D &lt;Alpha&gt; &quot;v1&quot;</title>"));
        assert!(head.contains("content=\"Fast &amp; &lt;safe&gt; &quot;host&quot;\""));
        assert!(head.contains("href=\"https://example.org/search?a=1&amp;b=2\""));
        assert!(head.contains("<meta property=\"og:type\" content=\"article\">"));
        assert!(!head.contains("og:image"));
        assert!(!head.contains("application/atom+xml"));
    }
}

#[test]
fn site_metadata_rejects_empty_title_and_unsafe_urls() {
    let empty_title = SiteMetadata {
        title: "   ".to_owned(),
        description: None,
        canonical_url: None,
        og_type: None,
        og_image_url: None,
        atom_feed_url: None,
    };
    assert_eq!(empty_title.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert!(!MetadataError::EmptyTitle.to_string().is_empty());

    let bad_urls = [
        "javascript:alert(1)",
        "data:text/html,hello",
        "//evil.example/payload",
        "ftp://example.org/file",
        "relative/without/leading/slash",
    ];
    for bad in bad_urls {
        let mut meta = sample_metadata();
        meta.canonical_url = Some(bad.to_owned());
        assert_eq!(meta.render_head(), Err(MetadataError::BadUrl));

        let mut meta_img = sample_metadata();
        meta_img.og_image_url = Some(bad.to_owned());
        assert_eq!(meta_img.render_head(), Err(MetadataError::BadUrl));

        let mut meta_atom = sample_metadata();
        meta_atom.atom_feed_url = Some(bad.to_owned());
        assert_eq!(meta_atom.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert!(!MetadataError::BadUrl.to_string().is_empty());
}

#[test]
fn anonymous_access_defaults_fail_closed_and_enforces_spectator_ceiling() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/native/weather"));
    assert_eq!(
        closed.authorize("/native/weather", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        closed.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );

    let open = AnonymousAccess::spectator([
        "/native/weather".to_owned(),
        "/native/status".to_owned(),
        "/native/weather".to_owned(),
    ]);
    assert!(open.is_enabled());
    assert_eq!(open.route_count(), 2);
    assert!(open.allows_read_route("/native/weather"));
    assert!(open.allows_read_route("/native/status"));
    assert!(!open.allows_read_route("/native/admin"));

    assert_eq!(open.authorize("/native/weather", GuestAction::Read), Ok(()));
    assert_eq!(
        open.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        open.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        open.authorize("/native/admin", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );

    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
    assert!(!AnonymousError::NotEnabled.to_string().is_empty());
    assert!(!AnonymousError::ExceedsCeiling.to_string().is_empty());
    assert!(!AnonymousError::RouteNotDeclared.to_string().is_empty());
}

#[test]
fn render_view_to_html_is_deterministic_and_neutralizes_raw_script_tags() {
    let payload = "<script>alert(1)</script>";
    let first = render_view_to_html("core-app", payload, "/actions/core");
    let second = render_view_to_html("core-app", payload, "/actions/core");
    assert_eq!(first, second);
    assert!(!first.is_empty());
    assert!(!first.contains("<script>alert(1)</script>"));
}
