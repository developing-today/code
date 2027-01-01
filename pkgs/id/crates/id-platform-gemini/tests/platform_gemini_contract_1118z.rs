//! ABI.md drift-audit note (2027-01-01): pure Rust host-side contract test.
//! Verifies `id_platform_gemini::{GeminiAppDriver, GeminiRegistry, GeminiResponse,
//! gemtext_to_compat_html, render_view_as_gemtext}` wire formatting and `/apps/<id>/`
//! dispatch only; defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1
//! symbols, or `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Gemini platform wire formatting, registry dispatch, and compat HTML contract tests.
#![allow(missing_docs)]

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path} query={q}"),
            None => format!("path={path}"),
        }
    }
}

#[test]
fn gemini_response_wire_bytes_enforce_meta_ceiling_and_body_rules() {
    let ok = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\nInjected: bad".to_owned(),
        body: "# Hello\n=> /next Next\n".to_owned(),
    };
    let wire = String::from_utf8_lossy(&ok.to_wire_bytes()).into_owned();
    assert!(wire.starts_with("20 text/geminiInjected: bad\r\n"));
    assert!(wire.ends_with("# Hello\n=> /next Next\n"));

    let redirect = GeminiResponse {
        status: 30,
        meta: "gemini://example.test/target".to_owned(),
        body: "body must be omitted on non-2x".to_owned(),
    };
    let redirect_wire = String::from_utf8_lossy(&redirect.to_wire_bytes()).into_owned();
    assert_eq!(redirect_wire, "30 gemini://example.test/target\r\n");

    let long_meta = GeminiResponse {
        status: 59,
        meta: "x".repeat(2048),
        body: String::new(),
    };
    let long_wire = long_meta.to_wire_bytes();
    // "59 " (3) + <=1024 meta + "\r\n" (2)
    assert!(long_wire.len() <= 3 + 1024 + 2);
}

#[test]
fn registry_dispatches_registered_app_and_rejects_bad_urls() {
    let registry = GeminiRegistry::new();
    registry.register("echo", Arc::new(EchoDriver));

    // Apps are mounted under /apps/<id>/ on current main (the root listing
    // links there); the old /app/<id> prefix no longer routes.
    let resp = registry.dispatch_request("gemini://localhost/apps/echo/items?filter=open");
    assert_eq!(resp.status, 20);
    assert!(resp.meta.starts_with("text/gemini"));
    assert!(resp.body.contains("path=/items"));
    assert!(resp.body.contains("query=filter=open"));

    let bad = registry.dispatch_request("http://not-gemini.example/");
    assert_eq!(bad.status, 59);
}

#[test]
fn gemtext_rendering_and_compat_html_preserve_headings_and_links() {
    let gemtext = render_view_as_gemtext("demo", "Line one\nLine two");
    assert!(gemtext.contains("Line one"));
    assert!(gemtext.contains("Line two"));

    let html = gemtext_to_compat_html("demo", "# Title\n=> /about About Demo\nPlain line\n");
    assert!(html.contains("Title"));
    assert!(html.contains("/about"));
    assert!(html.contains("About Demo"));
}
