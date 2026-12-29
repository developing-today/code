//! Integration contract tests for `id-platform-gemini` wire framing,
//! `GeminiRegistry` malformed-request rejection (`59`), and Gemtext-to-HTML
//! compatibility rendering (`Refs #5849`, `Refs #5855`).

use id_platform_gemini::{GeminiRegistry, GeminiResponse, gemtext_to_compat_html};

#[test]
fn gemini_response_wire_bytes_enforce_status_body_and_meta_rules() {
    let ok = GeminiResponse {
        status: 20,
        meta: String::from("text/gemini"),
        body: String::from("# Hello Roc\n"),
    };
    assert_eq!(ok.to_wire_bytes(), b"20 text/gemini\r\n# Hello Roc\n");

    let err = GeminiResponse {
        status: 59,
        meta: String::from("Bad\r\nRequest"),
        body: String::from("ignored on non-2x"),
    };
    let wire = err.to_wire_bytes();
    assert!(wire.starts_with(b"59 "));
    assert!(wire.ends_with(b"\r\n"));
    assert!(!wire.windows(b"ignored".len()).any(|w| w == b"ignored"));
}

#[test]
fn registry_rejects_malformed_requests_and_compat_html_renders_gemtext() {
    let registry = GeminiRegistry::new();

    for bad in [
        "",
        "https://example.com/",
        "gemini://example.com/path#fragment",
        "gemini://example.com/with space",
    ] {
        let resp = registry.dispatch_request(bad);
        assert_eq!(resp.status, 59);
        assert!(resp.body.is_empty());
    }

    let html = gemtext_to_compat_html("demo", "# Title\n=> /next Next page\nHello\n");
    assert!(html.contains("Title"));
    assert!(html.contains("/next"));
    assert!(html.contains("Hello"));
}
