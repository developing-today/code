//! Cross-platform parity tests for `id-platform-gemini` Gemtext lowering,
//! web-compat HTML gateway rendering, and TLS identity generation.

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, build_tls_acceptor,
    gemtext_to_compat_html, generate_self_signed_tls, render_view_as_gemtext,
};

struct QueryEchoDriver;

impl GeminiAppDriver for QueryEchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# Echo\npath={path}\nquery={q}"),
            None => format!("# Echo\npath={path}"),
        }
    }
}

#[test]
fn render_view_as_gemtext_and_compat_html_preserve_headings_links_and_quotes() {
    let gemtext = render_view_as_gemtext("roc-notes", "First line\nSecond line");
    assert!(gemtext.starts_with("# roc-notes\n"));
    assert!(gemtext.contains("First line"));
    assert!(gemtext.contains("Second line"));

    let sample = concat!(
        "# Main Title\n",
        "## Section Two\n",
        "### Subsection Three\n",
        "=> /sub/page Relative Link\n",
        "=> https://example.org/docs External Docs\n",
        "* Bullet item\n",
        "> Quoted note\n",
        "Plain paragraph\n"
    );
    let html = gemtext_to_compat_html("roc-notes", sample);
    assert!(html.contains("Main Title"));
    assert!(html.contains("Section Two"));
    assert!(html.contains("Subsection Three"));
    assert!(html.contains("/compat/gemini/roc-notes/sub/page"));
    assert!(html.contains("https://example.org/docs"));
    assert!(html.contains("Bullet item"));
    assert!(html.contains("Quoted note"));
    assert!(html.contains("Plain paragraph"));
}

#[test]
fn gemini_registry_routes_queries_and_sanitizes_response_headers() {
    let registry = GeminiRegistry::new();
    registry.register("echo", Arc::new(QueryEchoDriver));

    let resp = registry.dispatch_request("gemini://example.test/apps/echo/status?mode=fast");
    assert_eq!(resp.status, 20);
    assert!(resp.meta.starts_with("text/gemini"));
    assert!(resp.body.contains("mode=fast"));

    let redirect = GeminiResponse {
        status: 31,
        meta: "gemini://example.test/new\r\nBad: hdr".to_owned(),
        body: "must not be sent".to_owned(),
    };
    let wire = String::from_utf8_lossy(&redirect.to_wire_bytes()).into_owned();
    assert_eq!(wire, "31 gemini://example.test/newBad: hdr\r\n");
}

#[test]
fn self_signed_tls_identity_builds_acceptor_cleanly() {
    let identity = generate_self_signed_tls(vec!["localhost".to_owned()]);
    assert!(identity.is_ok());
    if let Ok(id) = identity {
        assert!(!id.cert_der.is_empty());
        assert!(!id.sha256_fingerprint.is_empty());
        assert!(build_tls_acceptor(&id).is_ok());
    }
}
