//! Cross-platform Gemini (`roc-gemini`) protocol dispatch, wire framing, and
//! HTML compat gateway parity tests (Refs #18845, Refs #18621).

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

struct EchoGeminiApp;

impl GeminiAppDriver for EchoGeminiApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path}\nquery={q}"),
            None => format!("path={path}"),
        }
    }
}

#[test]
fn wire_bytes_strip_controls_truncate_meta_at_1024_and_gate_body_to_2x() {
    let oversize_meta = format!("text/gemini\r\n{}", "é".repeat(600));
    let ok_resp = GeminiResponse {
        status: 20,
        meta: oversize_meta,
        body: "# Hello\n".to_owned(),
    };
    let wire = String::from_utf8_lossy(&ok_resp.to_wire_bytes()).into_owned();
    let Some((header, body)) = wire.split_once("\r\n") else {
        assert!(wire.contains("\r\n"));
        return;
    };
    assert!(header.starts_with("20 text/gemini"));
    let meta_part = header.trim_start_matches("20 ");
    assert!(meta_part.len() <= 1024);
    assert!(!meta_part.chars().any(char::is_control));
    assert_eq!(body, "# Hello\n");

    for non_2x in [10u16, 11, 30, 40, 51, 59, 60] {
        let resp = GeminiResponse {
            status: non_2x,
            meta: "notice\r\ninjected".to_owned(),
            body: "must-not-appear".to_owned(),
        };
        let encoded = String::from_utf8_lossy(&resp.to_wire_bytes()).into_owned();
        assert_eq!(encoded, format!("{non_2x} noticeinjected\r\n"));
    }
}

#[test]
fn dispatch_request_enforces_gemini_url_guardrails_and_builtin_routes() {
    let registry = GeminiRegistry::new();

    for bad_url in [
        "",
        "http://example.org/",
        "gemini://user@example.org/",
        "gemini:///missing-host",
        "gemini://example.org/path#frag",
        "gemini://example.org/with space",
        &format!("gemini://example.org/{}", "a".repeat(1020)),
    ] {
        let resp = registry.dispatch_request(bad_url);
        assert_eq!(resp.status, 59, "expected 59 for {bad_url:?}");
        assert!(resp.body.is_empty());
    }

    let root = registry.dispatch_request("gemini://localhost/\r\n");
    assert_eq!(root.status, 20);
    assert_eq!(root.meta, "text/gemini");
    assert!(root.body.contains("# id Gemini Platform"));
    assert!(
        root.body
            .contains("Standalone app surface - not a world session")
    );

    let input_prompt = registry.dispatch_request("gemini://localhost/input");
    assert_eq!(input_prompt.status, 10);
    let input_filled = registry.dispatch_request("gemini://localhost/input?hello");
    assert_eq!(input_filled.status, 20);
    assert!(input_filled.body.contains("Query: hello"));

    let secret_prompt = registry.dispatch_request("gemini://localhost/secret");
    assert_eq!(secret_prompt.status, 11);
    let secret_filled = registry.dispatch_request("gemini://localhost/secret?top-secret");
    assert_eq!(secret_filled.status, 20);
    assert!(secret_filled.body.contains("redacted"));
    assert!(!secret_filled.body.contains("top-secret"));

    assert_eq!(
        registry
            .dispatch_request("gemini://localhost/redirect")
            .status,
        30
    );
    assert_eq!(
        registry.dispatch_request("gemini://localhost/loop").status,
        30
    );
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
fn registry_app_dispatch_gemtext_sanitization_and_compat_html_parity() {
    let registry = GeminiRegistry::new();
    registry.register("notes", Arc::new(EchoGeminiApp));

    let root = registry.dispatch_request("gemini://localhost/");
    assert!(root.body.contains("=> /apps/notes notes"));

    let app_resp = registry.dispatch_request("gemini://localhost/apps/notes/view?tag=roc");
    assert_eq!(app_resp.status, 20);
    assert!(app_resp.body.contains("# notes"));
    assert!(app_resp.body.contains("path=/view"));
    assert!(app_resp.body.contains("query=tag=roc"));

    let input_fallback = registry.dispatch_request("gemini://localhost/apps/notes/input/title");
    assert_eq!(input_fallback.status, 10);
    assert!(input_fallback.meta.contains("/input/title"));

    let missing_app = registry.dispatch_request("gemini://localhost/apps/unknown/home");
    assert_eq!(missing_app.status, 51);

    let sanitized = render_view_as_gemtext("demo\x07", "line1\u{2028}ok\nline2\x1b[31m");
    assert!(!sanitized.contains('\x07'));
    assert!(!sanitized.contains('\u{2028}'));
    assert!(!sanitized.contains('\x1b'));
    assert!(sanitized.starts_with("# demo\n\n"));

    let gemtext = concat!(
        "# Title\n",
        "## Section\n",
        "### Sub\n",
        "=> /page Relative Page\n",
        "=> https://example.org External\n",
        "* Bullet item\n",
        "> Quote line\n",
        "Body paragraph\n",
    );
    let html = gemtext_to_compat_html("notes", gemtext);
    assert!(html.contains("/compat/gemini/notes/page"));
    assert!(html.contains("https://example.org"));
    assert!(html.contains("Relative Page"));
    assert!(html.contains("Bullet item"));
    assert!(html.contains("Quote line"));
}
