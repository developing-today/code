//! Cross-platform Gemini protocol parity and response wire-encoding tests.
//!
//! Exercises public `id_platform_gemini` request dispatch, wire framing,
//! meta sanitization/truncation, and Gemtext-to-HTML compatibility lowering.

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html,
    render_view_as_gemtext,
};

struct ProbeApp;

impl GeminiAppDriver for ProbeApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# Probe\nPath: {path}\nQuery: {q}"),
            None => format!("# Probe\nPath: {path}"),
        }
    }
}

#[test]
fn wire_bytes_strip_control_chars_and_omit_body_for_non_2x_statuses() {
    let redirect = GeminiResponse {
        status: 31,
        meta: String::from("gemini://example.test/next\r\nInjected: bad\x1b[31m"),
        body: String::from("should not appear on 31"),
    };
    let wire = redirect.to_wire_bytes();
    let text = String::from_utf8(wire).unwrap_or_default();
    assert!(text.starts_with("31 "));
    assert!(text.ends_with("\r\n"));
    assert!(!text.contains("should not appear on 31"));
    assert!(!text.contains('\x1b'));
    assert!(!text.contains("31 gemini://example.test/next\r\nInjected"));

    let ok = GeminiResponse {
        status: 20,
        meta: String::from("text/gemini; charset=utf-8"),
        body: String::from("# Hello\n=> /about About\n"),
    };
    let ok_text = String::from_utf8(ok.to_wire_bytes()).unwrap_or_default();
    assert!(ok_text.starts_with("20 text/gemini; charset=utf-8\r\n"));
    assert!(ok_text.contains("# Hello"));
}

#[test]
fn wire_bytes_truncate_oversize_utf8_meta_on_char_boundary() {
    let long_meta = "é".repeat(600);
    let resp = GeminiResponse {
        status: 59,
        meta: long_meta,
        body: String::new(),
    };
    let raw = resp.to_wire_bytes();
    let parsed = String::from_utf8(raw);
    assert!(parsed.is_ok());
    let text = parsed.unwrap_or_default();
    let line = text.strip_suffix("\r\n").unwrap_or(&text);
    let meta_part = line.strip_prefix("59 ").unwrap_or("");
    assert!(meta_part.len() <= 1024);
    assert!(!meta_part.is_empty());
}

#[test]
fn dispatch_rejects_malformed_requests_with_status_59() {
    let registry = GeminiRegistry::new();
    let invalid_requests = [
        "",
        "   ",
        "http://example.test/app",
        "gemini:///missing-host",
        "gemini://user@example.test/app",
        "gemini://example.test/app#fragment",
        "gemini://example.test/app with spaces",
    ];
    for req in invalid_requests {
        let resp = registry.dispatch_request(req);
        assert_eq!(resp.status, 59, "expected 59 for invalid request: {req}");
    }

    let oversize = format!("gemini://example.test/{}", "a".repeat(1025));
    let oversize_resp = registry.dispatch_request(&oversize);
    assert_eq!(oversize_resp.status, 59);
}

#[test]
fn registered_driver_dispatches_paths_queries_and_html_compat_lowering() {
    let registry = GeminiRegistry::new();
    registry.register("probe", Arc::new(ProbeApp));

    let resp = registry.dispatch_request("gemini://localhost/probe/status?mode=full");
    assert_eq!(resp.status, 20);
    assert!(resp.meta.starts_with("text/gemini"));
    assert!(resp.body.contains("Path: /status") || resp.body.contains("status"));
    assert!(resp.body.contains("mode=full"));

    let gemtext = render_view_as_gemtext("probe", &resp.body);
    assert!(!gemtext.is_empty());

    let html = gemtext_to_compat_html("probe", &gemtext);
    assert!(html.contains('<'));
    assert!(html.contains("probe") || html.contains("Probe"));
}
