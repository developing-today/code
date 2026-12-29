//! Contract tests for `atlas_core::c8_profile`.

use atlas_core::c8_profile::{
    C8_PROFILE_SCHEMA_VERSION, C8Link, C8Page, LinkKind, PageKind, UrlParts, sanitize_url,
};

#[test]
fn url_parts_and_page_from_url() {
    assert_eq!(C8_PROFILE_SCHEMA_VERSION, 1);

    let parts = UrlParts::parse("https://example.com/reports/index.html").expect("valid URL");
    assert!(parts.is_html());
    assert!(!parts.is_video());
    assert_eq!(parts.media_type(), Some("text/html"));

    assert!(UrlParts::parse("not-a-url").is_none());

    let page = C8Page::from_url(PageKind::Report, "https://example.com/reports/index.html")
        .expect("page from valid URL");
    assert_eq!(page.kind, PageKind::Report);
    assert_eq!(page.media_type.as_deref(), Some("text/html"));

    let sanitized = sanitize_url("https://example.com/a/b").expect("sanitize valid URL");
    assert!(sanitized.starts_with("https://example.com"));
}

#[test]
fn c8_link_explicit_and_inferred_roundtrip() {
    let explicit = C8Link::explicit(LinkKind::MentionsIssue, "developing-today/code#10192");
    let inferred = C8Link::inferred(LinkKind::RelatedError, "sha256:abcd", 0.75);
    assert_ne!(explicit, inferred);

    let json = serde_json::to_string(&explicit).expect("serialize");
    let decoded: C8Link = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, explicit);
}
