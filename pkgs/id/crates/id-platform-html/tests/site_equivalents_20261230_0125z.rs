//! Contract and security-boundary tests for `id_platform_html::site_equivalents`
//! and `render_view_to_html` fallback behavior (Refs #21555).

use id_platform_html::render_view_to_html;
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

fn base_metadata() -> SiteMetadata {
    SiteMetadata {
        title: String::from("Roc Weather"),
        description: Some(String::from("Live station telemetry")),
        canonical_url: Some(String::from("https://weather.example.org/")),
        og_type: None,
        og_image_url: Some(String::from("https://weather.example.org/card.png")),
        atom_feed_url: Some(String::from("/feed.atom")),
    }
}

#[test]
fn minimal_metadata_omits_optional_tags_and_defaults_og_type() {
    let meta = SiteMetadata {
        title: String::from("Minimal Site"),
        ..SiteMetadata::default()
    };
    assert!(!meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head();
    assert!(head.is_ok());
    if let Ok(html) = head {
        assert!(html.contains("<title>Minimal Site</title>"));
        assert!(html.contains("<meta property=\"og:title\" content=\"Minimal Site\">"));
        assert!(html.contains("<meta property=\"og:type\" content=\"website\">"));
        assert!(!html.contains("name=\"description\""));
        assert!(!html.contains("og:description"));
        assert!(!html.contains("rel=\"canonical\""));
        assert!(!html.contains("og:image"));
        assert!(!html.contains("application/atom+xml"));
    }
}

#[test]
fn all_metadata_fields_escape_html_metacharacters() {
    let meta = SiteMetadata {
        title: String::from("A & B <'quoted'> \"Title\""),
        description: Some(String::from("desc <script>&'\"</script>")),
        canonical_url: Some(String::from("https://example.org/?a=1&b=2")),
        og_type: Some(String::from("article\" onload=\"x")),
        og_image_url: Some(String::from("http://example.org/img?x=1&y='2'")),
        atom_feed_url: Some(String::from("/feeds/main?fmt=atom&v=1")),
    };
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article\" onload=\"x");

    let head = meta.render_head();
    assert!(head.is_ok());
    if let Ok(html) = head {
        assert!(
            html.contains("<title>A &amp; B &lt;&#39;quoted&#39;&gt; &quot;Title&quot;</title>")
        );
        assert!(html.contains("desc &lt;script&gt;&amp;&#39;&quot;&lt;/script&gt;"));
        assert!(html.contains("href=\"https://example.org/?a=1&amp;b=2\""));
        assert!(html.contains("content=\"article&quot; onload=&quot;x\""));
        assert!(html.contains("content=\"http://example.org/img?x=1&amp;y=&#39;2&#39;\""));
        assert!(html.contains("href=\"/feeds/main?fmt=atom&amp;v=1\""));
        assert!(!html.contains("<script>"));
    }
}

#[test]
fn empty_and_whitespace_titles_fail_with_empty_title_error() {
    for title in ["", "   ", "\t\r\n"] {
        let mut meta = base_metadata();
        meta.title = String::from(title);
        let err = meta.render_head();
        assert_eq!(err, Err(MetadataError::EmptyTitle));
        if let Err(e) = err {
            assert_eq!(e.class(), "empty_title");
            assert!(!e.to_string().is_empty());
        }
    }
}

#[test]
fn disallowed_urls_rejected_across_every_url_field() {
    let bad_urls = [
        "",
        " ",
        "javascript:alert(1)",
        "JAVASCRIPT:alert(1)",
        "data:text/html,<svg>",
        "vbscript:msgbox(1)",
        "file:///etc/passwd",
        "//cdn.example.org/a.png",
        "relative/path.atom",
        " https://example.org/leading-space",
    ];

    for bad in bad_urls {
        let mut m1 = base_metadata();
        m1.canonical_url = Some(String::from(bad));
        assert_eq!(m1.render_head(), Err(MetadataError::BadUrl));

        let mut m2 = base_metadata();
        m2.og_image_url = Some(String::from(bad));
        assert_eq!(m2.render_head(), Err(MetadataError::BadUrl));

        let mut m3 = base_metadata();
        m3.atom_feed_url = Some(String::from(bad));
        assert_eq!(m3.render_head(), Err(MetadataError::BadUrl));
    }

    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert!(!MetadataError::BadUrl.to_string().is_empty());
}

#[test]
fn root_relative_and_http_https_urls_are_accepted() {
    let meta = SiteMetadata {
        title: String::from("Valid URLs"),
        description: None,
        canonical_url: Some(String::from("/")),
        og_type: Some(String::from("profile")),
        og_image_url: Some(String::from("http://assets.example.org/logo.png")),
        atom_feed_url: Some(String::from("https://example.org/atom.xml")),
    };
    assert!(meta.render_head().is_ok());
}

#[test]
fn anonymous_access_enforces_refusal_precedence_and_exact_route_match() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/public"));
    // NotEnabled takes precedence over ExceedsCeiling and RouteNotDeclared.
    assert_eq!(
        closed.authorize("/public", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert!(!AnonymousError::NotEnabled.to_string().is_empty());

    let spectator = AnonymousAccess::spectator([
        String::from("/public"),
        String::from("/public"),
        String::from("/status"),
    ]);
    assert!(spectator.is_enabled());
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/public"));
    assert!(spectator.allows_read_route("/status"));
    assert!(!spectator.allows_read_route("/public/"));
    assert!(!spectator.allows_read_route("/public/sub"));

    assert_eq!(spectator.authorize("/public", GuestAction::Read), Ok(()));
    assert_eq!(spectator.authorize("/status", GuestAction::Read), Ok(()));

    // ExceedsCeiling takes precedence over RouteNotDeclared when enabled.
    assert_eq!(
        spectator.authorize("/undeclared", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert!(!AnonymousError::ExceedsCeiling.to_string().is_empty());

    assert_eq!(
        spectator.authorize("/public/sub", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
    assert!(!AnonymousError::RouteNotDeclared.to_string().is_empty());
}

#[test]
fn render_view_to_html_handles_plain_text_fallback_safely() {
    let html = render_view_to_html("notes", "hello <world> & friends", "/apps/notes");
    assert!(html.contains("<!DOCTYPE html>") || html.contains("<html"));
    assert!(html.contains("notes"));
    assert!(html.contains("hello &lt;world&gt; &amp; friends"));
    assert!(!html.contains("<world>"));
}
