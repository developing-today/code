//! Additive integration tests for `id-platform-gemini` protocol status-class
//! dispatch, URL validation, input prompt routing, and compat HTML lowering.

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html,
    render_view_as_gemtext,
};

struct MirrorGeminiApp;

impl GeminiAppDriver for MirrorGeminiApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("mirror path={path} query={q}"),
            None => format!("mirror path={path}"),
        }
    }
}

#[test]
fn malformed_gemini_requests_return_status_59() {
    let registry = GeminiRegistry::new();

    for bad in [
        "",
        "http://example.test/",
        "gemini://",
        "gemini://user@example.test/",
        "gemini://example.test/#frag",
        "gemini://example.test/with space",
        "gemini://example.test/ctrl\x07path",
    ] {
        let resp = registry.dispatch_request(bad);
        assert_eq!(resp.status, 59, "expected 59 for malformed URL `{bad}`");
        assert!(resp.body.is_empty());
    }

    let oversize = format!("gemini://example.test/{}", "x".repeat(1024));
    let over_resp = registry.dispatch_request(&oversize);
    assert_eq!(over_resp.status, 59);
    assert!(over_resp.body.is_empty());
}

#[test]
fn builtin_status_class_routes_cover_1x_through_6x() {
    let registry = GeminiRegistry::new();

    let input_prompt = registry.dispatch_request("gemini://capsule.test/input");
    assert_eq!(input_prompt.status, 10);
    assert!(input_prompt.body.is_empty());

    let input_filled = registry.dispatch_request("gemini://capsule.test/input?hello");
    assert_eq!(input_filled.status, 20);
    assert_eq!(input_filled.meta, "text/gemini");
    assert!(input_filled.body.contains("Query: hello"));

    let secret_prompt = registry.dispatch_request("gemini://capsule.test/secret");
    assert_eq!(secret_prompt.status, 11);

    let secret_filled = registry.dispatch_request("gemini://capsule.test/secret?topsecret");
    assert_eq!(secret_filled.status, 20);
    assert!(!secret_filled.body.contains("topsecret"));
    assert!(secret_filled.body.contains("redacted"));

    let redirect = registry.dispatch_request("gemini://capsule.test/redirect");
    assert_eq!(redirect.status, 30);
    assert_eq!(redirect.meta, "gemini://capsule.test/");

    let loop_resp = registry.dispatch_request("gemini://capsule.test/loop");
    assert_eq!(loop_resp.status, 30);
    assert_eq!(loop_resp.meta, "gemini://capsule.test/loop");

    assert_eq!(
        registry
            .dispatch_request("gemini://capsule.test/temp-fail")
            .status,
        40
    );
    assert_eq!(
        registry
            .dispatch_request("gemini://capsule.test/missing")
            .status,
        51
    );
    assert_eq!(
        registry
            .dispatch_request("gemini://capsule.test/cert-required")
            .status,
        60
    );
}

#[test]
fn app_input_prompt_fallback_and_gemtext_compat_html_lowering() {
    let registry = GeminiRegistry::new();
    registry.register("mirror", Arc::new(MirrorGeminiApp));

    // App input route without query triggers status 10 prompt fallback.
    let prompt = registry.dispatch_request("gemini://capsule.test/apps/mirror/input/name");
    assert_eq!(prompt.status, 10);
    assert!(prompt.meta.contains("/input/name"));

    // Supplying a query dispatches to the registered driver and renders Gemtext.
    let submitted =
        registry.dispatch_request("gemini://capsule.test/apps/mirror/input/name?roc");
    assert_eq!(submitted.status, 20);
    assert!(submitted.body.contains("mirror path=/input/name query=roc"));

    let gemtext = render_view_as_gemtext("mirror", "Line 1\nLine 2");
    assert!(gemtext.starts_with("# mirror\n\n"));

    let compat_html = gemtext_to_compat_html(
        "mirror",
        "# Title\n## Section\n=> /sub Open Sub\n=> https://example.org External\n",
    );
    assert!(compat_html.contains("Title"));
    assert!(compat_html.contains("Section"));
    assert!(compat_html.contains("/compat/gemini/mirror/sub"));
    assert!(compat_html.contains("https://example.org"));

    let wire = GeminiResponse {
        status: 30,
        meta: "gemini://capsule.test/".to_owned(),
        body: "ignored".to_owned(),
    }
    .to_wire_bytes();
    assert_eq!(wire, b"30 gemini://capsule.test/\r\n");
}
