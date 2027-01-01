//! Cross-platform Roc Gemini protocol parity tests for `id-platform-gemini`
//! (#18621, #18845, #25105).

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

#[derive(Debug)]
struct SampleRocCapsule;

impl GeminiAppDriver for SampleRocCapsule {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        let q = query.unwrap_or("");
        format!(
            r#"{{"kind":"semantic","version":1,"title":"Parity Capsule","root":{{"kind":"page","attrs":{{"title":"Route {path}"}},"children":[{{"kind":"text","text":"Query={q}"}},{{"kind":"field","attrs":{{"name":"token","label":"Enter Token","kind":"secret"}}}},{{"kind":"field","attrs":{{"name":"note","label":"Enter Note","kind":"text"}}}}]}},"actions":[]}}"#
        )
    }
}

#[test]
fn wire_bytes_enforces_meta_ceiling_utf8_boundary_and_omits_non_2x_body() {
    // 3-byte UTF-8 char repeated 400 times = 1200 bytes > 1024-byte ceiling.
    let long_meta = "\u{2603}".repeat(400);
    let resp = GeminiResponse {
        status: 59,
        meta: format!("bad\r\n{long_meta}\x07"),
        body: "should not appear on 5x".to_owned(),
    };
    let wire = resp.to_wire_bytes();
    let text = String::from_utf8(wire);
    assert!(text.is_ok(), "truncated wire bytes must remain valid UTF-8");
    if let Ok(text) = text {
        assert!(text.starts_with("59 "));
        assert!(text.ends_with("\r\n"));
        assert!(!text.contains("should not appear"));
        let header = text.trim_end_matches("\r\n");
        let meta = header.strip_prefix("59 ").unwrap_or("");
        assert!(
            meta.len() <= 1024,
            "meta exceeded 1024 bytes: {}",
            meta.len()
        );
        assert!(!meta.chars().any(char::is_control));
    }

    let ok_resp = GeminiResponse {
        status: 20,
        meta: "text/gemini".to_owned(),
        body: "# Hello\n".to_owned(),
    };
    assert_eq!(ok_resp.to_wire_bytes(), b"20 text/gemini\r\n# Hello\n");
}

#[test]
fn dispatch_request_rejects_malformed_urls_and_handles_builtin_status_classes() {
    let reg = GeminiRegistry::new();

    for bad in [
        "",
        "http://localhost/",
        "gemini://localhost/has space",
        "gemini://localhost/has#fragment",
        "gemini://user@localhost/",
        "gemini:///missing-host",
        &format!("gemini://localhost/{}", "a".repeat(1025)),
    ] {
        let resp = reg.dispatch_request(bad);
        assert_eq!(resp.status, 59, "expected 59 for malformed URL {bad:?}");
        assert!(resp.body.is_empty());
    }

    let input_prompt = reg.dispatch_request("gemini://localhost/input\r\n");
    assert_eq!(input_prompt.status, 10);

    let input_echo = reg.dispatch_request("gemini://localhost/input?hello\r\n");
    assert_eq!(input_echo.status, 20);
    assert!(input_echo.body.contains("Query: hello"));

    let secret_prompt = reg.dispatch_request("gemini://localhost/secret\r\n");
    assert_eq!(secret_prompt.status, 11);

    let secret_redacted = reg.dispatch_request("gemini://localhost/secret?topsecret\r\n");
    assert_eq!(secret_redacted.status, 20);
    assert!(!secret_redacted.body.contains("topsecret"));
    assert!(secret_redacted.body.contains("redacted"));

    assert_eq!(
        reg.dispatch_request("gemini://localhost/redirect").status,
        30
    );
    assert_eq!(
        reg.dispatch_request("gemini://localhost/temp-fail").status,
        40
    );
    assert_eq!(
        reg.dispatch_request("gemini://localhost/missing").status,
        51
    );
    assert_eq!(
        reg.dispatch_request("gemini://localhost/cert-required")
            .status,
        60
    );
}

#[test]
fn semantic_and_plaintext_views_lower_to_gemtext_and_compat_html() {
    let reg = GeminiRegistry::new();
    reg.register("parity", Arc::new(SampleRocCapsule));

    let view = reg.dispatch_request("gemini://localhost/apps/parity\r\n");
    assert_eq!(view.status, 20);
    assert_eq!(view.meta, "text/gemini");
    assert!(view.body.contains("# Parity Capsule"));

    let secret_field = reg.dispatch_request("gemini://localhost/apps/parity/input/token\r\n");
    assert_eq!(secret_field.status, 11);
    assert_eq!(secret_field.meta, "Enter Token");

    let text_field = reg.dispatch_request("gemini://localhost/apps/parity/input/note\r\n");
    assert_eq!(text_field.status, 10);
    assert_eq!(text_field.meta, "Enter Note");

    let plain = render_view_as_gemtext("plain\x07app", "line1\u{2028}clean\nline2\x07ok");
    assert!(plain.starts_with("# plainapp\n\n"));
    assert!(!plain.contains('\x07'));
    assert!(!plain.contains('\u{2028}'));

    let sample_gemtext = concat!(
        "# Title\n",
        "## Section\n",
        "### Detail\n",
        "=> /next Next Page\n",
        "=> https://example.com External\n",
        "* Bullet item\n",
        "> Block quote\n",
        "Plain paragraph.\n",
    );
    let html = gemtext_to_compat_html("parity", sample_gemtext);
    assert!(html.contains("Title"));
    assert!(html.contains("Next Page"));
    assert!(html.contains("/compat/gemini/parity/next"));
    assert!(html.contains("https://example.com"));
    assert!(html.contains("Bullet item"));
    assert!(!html.contains("WebAssembly"));
}
