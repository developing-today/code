//! Core Roc platform standards tests for `id-platform-gemini` covering wire
//! response framing, multi-app dispatch, and Gemtext-to-HTML compatibility
//! rendering (Refs #5781, #13403).

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html,
    render_view_as_gemtext,
};

struct RoutingGeminiApp;

impl GeminiAppDriver for RoutingGeminiApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# App\npath={path}\nquery={q}\n"),
            None => format!("# App\npath={path}\n"),
        }
    }
}

#[test]
fn gemini_wire_framing_sanitizes_crlf_and_preserves_utf8_boundaries() {
    let ok = GeminiResponse {
        status: 20,
        meta: "text/gemini; charset=utf-8\r\nEvil: header".to_owned(),
        body: "# Title\n=> /next Next\n".to_owned(),
    };
    let wire = String::from_utf8_lossy(&ok.to_wire_bytes()).into_owned();
    assert!(wire.starts_with("20 text/gemini; charset=utf-8Evil: header\r\n"));
    assert!(wire.ends_with("# Title\n=> /next Next\n"));

    // Multi-byte UTF-8 meta exceeding 1024 bytes must never split a char boundary.
    let multi_byte_meta = "é".repeat(700); // 1400 bytes
    let capped = GeminiResponse {
        status: 10,
        meta: multi_byte_meta,
        body: "ignored-on-10".to_owned(),
    };
    let bytes = capped.to_wire_bytes();
    assert!(bytes.len() <= 3 + 1024 + 2);
    assert!(bytes.ends_with(b"\r\n"));
    assert!(std::str::from_utf8(&bytes).is_ok());

    // Redirect (3x) and error (5x) statuses omit bodies cleanly.
    for status in [30_u16, 31, 40, 51, 59] {
        let resp = GeminiResponse {
            status,
            meta: "status-meta".to_owned(),
            body: "must-not-appear".to_owned(),
        };
        let expected = format!("{status} status-meta\r\n");
        assert_eq!(resp.to_wire_bytes(), expected.as_bytes());
    }
}

#[test]
fn gemini_registry_and_gemtext_compat_html_preserve_cross_platform_structure() {
    let registry = GeminiRegistry::new();
    registry.register("notes", Arc::new(RoutingGeminiApp));
    registry.register("arcade", Arc::new(RoutingGeminiApp));

    let root = registry.dispatch_request("gemini://example.test/");
    assert_eq!(root.status, 20);
    assert!(root.body.contains("notes"));
    assert!(root.body.contains("arcade"));

    let missing = registry.dispatch_request("gemini://example.test/app/unknown");
    assert_eq!(missing.status, 51);

    let gemtext = render_view_as_gemtext("notes", "# Notes\nHello world");
    assert!(gemtext.contains("Notes"));
    assert!(gemtext.contains("Hello world"));

    let html = gemtext_to_compat_html("notes", "# Notes\n=> /app/notes/new New note\nBody text\n");
    assert!(html.contains("Notes"));
    assert!(html.contains("New note"));
    assert!(html.contains("Body text"));
}
