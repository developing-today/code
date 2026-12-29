//! Integration tests for `id-platform-gemini` wire formatting and app registry parity.

use std::sync::Arc;

use id_platform_gemini::{GeminiAppDriver, GeminiRegistry, GeminiResponse};

struct EchoGeminiApp;

impl GeminiAppDriver for EchoGeminiApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path} query={q}"),
            None => format!("path={path}"),
        }
    }
}

#[test]
fn gemini_response_wire_bytes_sanitizes_meta_enforces_1024_cap_and_omits_non_2x_body() {
    let ok_resp = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\nInjected: bad".to_owned(),
        body: "# Hello\n".to_owned(),
    };
    let wire = String::from_utf8_lossy(&ok_resp.to_wire_bytes()).into_owned();
    assert!(wire.starts_with("20 text/geminiInjected: bad\r\n"));
    assert!(wire.ends_with("# Hello\n"));

    // Non-2x status must never transmit a body.
    let err_resp = GeminiResponse {
        status: 51,
        meta: "Not Found".to_owned(),
        body: "secret body should be omitted".to_owned(),
    };
    assert_eq!(err_resp.to_wire_bytes(), b"51 Not Found\r\n");

    // Meta exceeding 1024 bytes is truncated cleanly on a valid UTF-8 boundary.
    let long_meta = "a".repeat(2048);
    let capped = GeminiResponse {
        status: 10,
        meta: long_meta,
        body: String::new(),
    };
    let bytes = capped.to_wire_bytes();
    // "10 " (3 bytes) + 1024 meta bytes + "\r\n" (2 bytes) = 1029 bytes.
    assert_eq!(bytes.len(), 1029);
    assert!(bytes.ends_with(b"\r\n"));
}

#[test]
fn gemini_registry_dispatches_root_and_registered_app() {
    let registry = GeminiRegistry::new();
    assert!(format!("{registry:?}").contains("app_count: 0"));

    registry.register("echo", Arc::new(EchoGeminiApp));
    assert!(format!("{registry:?}").contains("app_count: 1"));

    let root = registry.dispatch_request("gemini://example.test/");
    assert_eq!(root.status, 20);
    assert!(root.meta.starts_with("text/gemini"));
    assert!(root.body.contains("echo"));

    let missing = registry.dispatch_request("gemini://example.test/app/does-not-exist");
    assert_eq!(missing.status, 51);
}
