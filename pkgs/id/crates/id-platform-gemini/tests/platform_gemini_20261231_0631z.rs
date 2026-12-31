#![forbid(unsafe_code)]
//! Integration contract tests for `id_platform_gemini` wire framing, routing,
//! and Gemtext-to-HTML compatibility parity.
//!
//! Refs #18845

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path}\nquery={q}"),
            None => format!("path={path}"),
        }
    }
}

#[test]
fn gemini_response_wire_bytes_strips_controls_caps_meta_and_guards_body() {
    let ok = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\nInjected".to_owned(),
        body: "# Hello\n".to_owned(),
    };
    let ok_wire = String::from_utf8_lossy(&ok.to_wire_bytes()).into_owned();
    assert_eq!(ok_wire, "20 text/geminiInjected\r\n# Hello\n");

    let non_2x = GeminiResponse {
        status: 51,
        meta: "Not Found".to_owned(),
        body: "must not be sent".to_owned(),
    };
    let non_2x_wire = String::from_utf8_lossy(&non_2x.to_wire_bytes()).into_owned();
    assert_eq!(non_2x_wire, "51 Not Found\r\n");

    let huge_meta = "é".repeat(700);
    let capped = GeminiResponse {
        status: 10,
        meta: huge_meta,
        body: String::new(),
    };
    let wire = capped.to_wire_bytes();
    assert!(wire.starts_with(b"10 "));
    assert!(wire.ends_with(b"\r\n"));
    let meta_bytes = &wire[3..wire.len() - 2];
    assert!(meta_bytes.len() <= 1024);
    assert!(std::str::from_utf8(meta_bytes).is_ok());
}

#[test]
fn dispatch_request_rejects_malformed_urls_with_status_59() {
    let registry = GeminiRegistry::new();
    let oversize = format!("gemini://localhost/{}", "a".repeat(1024));
    let invalid_requests = [
        "",
        "\r\n",
        oversize.as_str(),
        "gemini://localhost/has space",
        "gemini://localhost/tab\there",
        "gemini://localhost/page#frag",
        "https://localhost/",
        "gemini://user@localhost/",
        "gemini:///missing-host",
    ];

    for raw in invalid_requests {
        let resp = registry.dispatch_request(raw);
        assert_eq!(resp.status, 59, "expected 59 for {raw:?}");
        assert!(resp.body.is_empty());
    }
}

#[test]
fn dispatch_request_handles_builtin_routes_and_root_index() {
    let registry = GeminiRegistry::new();
    registry.register("demo", Arc::new(EchoDriver));

    let root = registry.dispatch_request("gemini://localhost/\r\n");
    assert_eq!(root.status, 20);
    assert_eq!(root.meta, "text/gemini");
    assert!(root.body.contains("# id Gemini Platform"));
    assert!(root.body.contains("=> /apps/demo demo"));

    let input_prompt = registry.dispatch_request("gemini://localhost/input");
    assert_eq!(input_prompt.status, 10);
    let input_done = registry.dispatch_request("gemini://localhost/input?hello");
    assert_eq!(input_done.status, 20);
    assert!(input_done.body.contains("Query: hello"));

    let secret_prompt = registry.dispatch_request("gemini://localhost/secret");
    assert_eq!(secret_prompt.status, 11);
    let secret_done = registry.dispatch_request("gemini://localhost/secret?topsecret");
    assert_eq!(secret_done.status, 20);
    assert!(!secret_done.body.contains("topsecret"));
    assert!(secret_done.body.contains("redacted"));

    let redirect = registry.dispatch_request("gemini://localhost/redirect");
    assert_eq!(redirect.status, 30);
    assert_eq!(redirect.meta, "gemini://localhost/");

    let loop_resp = registry.dispatch_request("gemini://localhost/loop");
    assert_eq!(loop_resp.status, 30);
    assert_eq!(loop_resp.meta, "gemini://localhost/loop");

    assert_eq!(
        registry
            .dispatch_request("gemini://localhost/temp-fail")
            .status,
        40
    );
    assert_eq!(
        registry
            .dispatch_request("gemini://localhost/missing")
            .status,
        51
    );
    assert_eq!(
        registry
            .dispatch_request("gemini://localhost/cert-required")
            .status,
        60
    );
}

#[test]
fn dispatch_request_routes_registered_driver_and_missing_apps() {
    let registry = GeminiRegistry::new();
    registry.register("demo", Arc::new(EchoDriver));

    let app_resp = registry.dispatch_request("gemini://localhost/apps/demo/items?page=2");
    assert_eq!(app_resp.status, 20);
    assert_eq!(app_resp.meta, "text/gemini");
    assert!(app_resp.body.contains("# demo"));
    assert!(app_resp.body.contains("path=/items"));
    assert!(app_resp.body.contains("query=page=2"));

    let prompt_resp = registry.dispatch_request("gemini://localhost/apps/demo/input/search");
    assert_eq!(prompt_resp.status, 10);
    assert!(prompt_resp.meta.contains("/input/search"));

    let missing_app = registry.dispatch_request("gemini://localhost/apps/unknown");
    assert_eq!(missing_app.status, 51);
    assert!(missing_app.meta.contains("Not Found: unknown"));
}

#[test]
fn render_view_as_gemtext_and_compat_html_preserve_structure() {
    let gemtext = render_view_as_gemtext("demo", "line one\nline\x07 two");
    assert_eq!(gemtext, "# demo\n\nline one\nline two\n");

    let html = gemtext_to_compat_html(
        "demo",
        "# Capsule Title\n## Section\n=> /next Next Page\n=> https://example.com External\n",
    );
    assert!(html.contains("Capsule Title"));
    assert!(html.contains("Section"));
    assert!(html.contains("/compat/gemini/demo/next"));
    assert!(html.contains("https://example.com"));
}
