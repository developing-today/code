//! Cross-platform HTML5 lowering and site-equivalents parity tests for `id-platform-html`.

use id_platform_html::render_view_to_html;
use id_platform_html::site_equivalents::{AnonymousAccess, GuestAction, SiteMetadata};

#[test]
fn render_view_to_html_lowers_plain_text_with_action_form() {
    let html = render_view_to_html("roc-counter", "count = 42", "/apps/roc-counter/action");
    assert!(html.contains("<!DOCTYPE html>") || html.contains("<html"));
    assert!(html.contains("roc-counter"));
    assert!(html.contains("count = 42"));
    assert!(html.contains("/apps/roc-counter/action"));
}

#[test]
fn site_metadata_renders_escaped_seo_og_and_atom_tags_and_rejects_bad_urls()
-> Result<(), Box<dyn std::error::Error>> {
    let meta = SiteMetadata {
        title: "Roc <Core> & Parity".to_owned(),
        description: Some("Zero-WASM \"semantic\" HTML5 platform".to_owned()),
        canonical_url: Some("https://example.org/roc/parity".to_owned()),
        og_type: None,
        og_image_url: Some("/assets/og-card.png".to_owned()),
        atom_feed_url: Some("https://example.org/feed.atom".to_owned()),
    };
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head()?;
    assert!(head.contains("Roc &lt;Core&gt; &amp; Parity"));
    assert!(head.contains("https://example.org/roc/parity"));
    assert!(head.contains("https://example.org/feed.atom"));
    assert!(head.contains("/assets/og-card.png"));

    // Non-http(s) and non-root-relative URLs must fail closed.
    let bad_canonical = SiteMetadata {
        title: "Bad URL".to_owned(),
        canonical_url: Some("javascript:alert(1)".to_owned()),
        ..SiteMetadata::default()
    };
    assert!(bad_canonical.render_head().is_err());

    let bad_feed = SiteMetadata {
        title: "Bad Feed".to_owned(),
        atom_feed_url: Some("data:text/xml,<feed/>".to_owned()),
        ..SiteMetadata::default()
    };
    assert!(bad_feed.render_head().is_err());
    Ok(())
}

#[test]
fn anonymous_spectator_access_is_fail_closed_and_read_only() {
    let spectator = AnonymousAccess::spectator(["/".to_owned(), "/docs".to_owned()]);
    assert_eq!(spectator.route_count(), 2);
    assert!(spectator.allows_read_route("/"));
    assert!(spectator.allows_read_route("/docs"));
    assert!(!spectator.allows_read_route("/admin"));

    assert!(spectator.authorize("/", GuestAction::Read).is_ok());
    assert!(spectator.authorize("/docs", GuestAction::Read).is_ok());
    // Writes and unlisted routes must be refused.
    assert!(spectator.authorize("/", GuestAction::Write).is_err());
    assert!(spectator.authorize("/admin", GuestAction::Read).is_err());
}
