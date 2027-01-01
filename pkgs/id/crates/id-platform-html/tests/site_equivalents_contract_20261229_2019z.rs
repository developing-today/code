//! Contract tests for `id-platform-html` website-equivalents policy & HTML5
//! fallback rendering (Refs #21555).

use std::error::Error;

use id_platform_html::render_view_to_html;
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};

#[test]
fn render_head_escapes_all_five_html_special_chars_across_fields() -> Result<(), Box<dyn Error>> {
    let meta = SiteMetadata {
        title: "A & B <C> \"D\" 'E'".to_owned(),
        description: Some("1 < 2 & 3 > 0 \"ok\" 'fine'".to_owned()),
        canonical_url: Some("https://example.org/app?a=1&b=2".to_owned()),
        og_type: Some("article\"<x>".to_owned()),
        og_image_url: Some("https://example.org/img?x=1&y=2".to_owned()),
        atom_feed_url: Some("/feed.atom?v=1&fmt=xml".to_owned()),
    };

    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article\"<x>");

    let head = meta.render_head()?;
    assert!(head.contains("<title>A &amp; B &lt;C&gt; &quot;D&quot; &#39;E&#39;</title>"));
    assert!(head.contains(
        "name=\"description\" content=\"1 &lt; 2 &amp; 3 &gt; 0 &quot;ok&quot; &#39;fine&#39;\""
    ));
    assert!(head.contains(
        "property=\"og:description\" content=\"1 &lt; 2 &amp; 3 &gt; 0 &quot;ok&quot; &#39;fine&#39;\""
    ));
    assert!(head.contains("rel=\"canonical\" href=\"https://example.org/app?a=1&amp;b=2\""));
    assert!(head.contains("property=\"og:type\" content=\"article&quot;&lt;x&gt;\""));
    assert!(head.contains("property=\"og:image\" content=\"https://example.org/img?x=1&amp;y=2\""));
    assert!(head.contains("href=\"/feed.atom?v=1&amp;fmt=xml\""));
    assert!(!head.contains("<C>"));
    assert!(!head.contains("<x>"));
    Ok(())
}

#[test]
fn render_head_omits_optional_tags_and_defaults_og_type() -> Result<(), Box<dyn Error>> {
    let meta = SiteMetadata {
        title: "Minimal Site".to_owned(),
        ..SiteMetadata::default()
    };

    assert!(!meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head()?;
    assert!(head.contains("<title>Minimal Site</title>"));
    assert!(head.contains("property=\"og:title\" content=\"Minimal Site\""));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(!head.contains("name=\"description\""));
    assert!(!head.contains("rel=\"canonical\""));
    assert!(!head.contains("property=\"og:image\""));
    assert!(!head.contains("application/atom+xml"));
    Ok(())
}

#[test]
fn render_head_rejects_empty_title_and_disallowed_urls_in_every_url_field() {
    let empty_title = SiteMetadata {
        title: " \t\n ".to_owned(),
        ..SiteMetadata::default()
    };
    let err = empty_title.render_head();
    assert_eq!(err, Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert!(!format!("{}", MetadataError::EmptyTitle).is_empty());

    let bad_urls = [
        "",
        "javascript:alert(1)",
        "data:text/html,<script>",
        "ftp://example.org/file",
        "//evil.example/protocol-relative",
        "relative/path.html",
    ];

    for bad in bad_urls {
        let mut m1 = SiteMetadata {
            title: "T".to_owned(),
            ..SiteMetadata::default()
        };
        m1.canonical_url = Some(bad.to_owned());
        assert_eq!(m1.render_head(), Err(MetadataError::BadUrl));

        let mut m2 = SiteMetadata {
            title: "T".to_owned(),
            ..SiteMetadata::default()
        };
        m2.og_image_url = Some(bad.to_owned());
        assert_eq!(m2.render_head(), Err(MetadataError::BadUrl));

        let mut m3 = SiteMetadata {
            title: "T".to_owned(),
            ..SiteMetadata::default()
        };
        m3.atom_feed_url = Some(bad.to_owned());
        assert_eq!(m3.render_head(), Err(MetadataError::BadUrl));
    }

    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert!(!format!("{}", MetadataError::BadUrl).is_empty());
}

#[test]
fn render_head_accepts_http_https_and_root_relative_urls() -> Result<(), Box<dyn Error>> {
    let meta = SiteMetadata {
        title: "Valid URLs".to_owned(),
        canonical_url: Some("http://localhost:8080/home".to_owned()),
        og_image_url: Some("/assets/card.png".to_owned()),
        atom_feed_url: Some("https://example.org/atom.xml".to_owned()),
        ..SiteMetadata::default()
    };
    let head = meta.render_head()?;
    assert!(head.contains("http://localhost:8080/home"));
    assert!(head.contains("/assets/card.png"));
    assert!(head.contains("https://example.org/atom.xml"));
    Ok(())
}

#[test]
fn anonymous_access_enforces_fail_closed_precedence_and_deduplicates_routes() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/public"));
    assert_eq!(
        closed.authorize("/public", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        closed.authorize("/public", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );

    let policy = AnonymousAccess::spectator([
        "/public".to_owned(),
        "/public".to_owned(),
        "/status".to_owned(),
    ]);
    assert!(policy.is_enabled());
    assert_eq!(policy.route_count(), 2);
    assert!(policy.allows_read_route("/public"));
    assert!(policy.allows_read_route("/status"));
    assert!(!policy.allows_read_route("/private"));

    // Write check precedes route membership check.
    assert_eq!(
        policy.authorize("/undeclared", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        policy.authorize("/public", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        policy.authorize("/undeclared", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(policy.authorize("/public", GuestAction::Read), Ok(()));

    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
    assert!(!format!("{}", AnonymousError::NotEnabled).is_empty());
    assert!(!format!("{}", AnonymousError::ExceedsCeiling).is_empty());
    assert!(!format!("{}", AnonymousError::RouteNotDeclared).is_empty());
}

#[test]
fn render_view_to_html_escapes_plain_text_fallback_and_embeds_action_route() {
    let html = render_view_to_html(
        "demo-app",
        "hello <script>alert(1)</script>",
        "/apps/demo/act",
    );
    assert!(html.contains("demo-app"));
    assert!(html.contains("/apps/demo/act"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
}
