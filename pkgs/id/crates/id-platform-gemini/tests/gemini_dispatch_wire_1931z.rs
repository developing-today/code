//! Wire framing and request dispatch parity integration tests for the
//! `id-platform-gemini` (`roc-gemini`) platform server.
//!
//! Refs #18845, #25105.

use std::sync::Arc;

use id_platform_gemini::{GeminiAppDriver, GeminiRegistry, GeminiResponse, render_view_as_gemtext};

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
fn wire_bytes_strips_control_chars_and_truncates_meta_on_utf8_boundary() -> Result<(), String> {
    let injected = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\nX-Injected: 1\x00".to_owned(),
        body: "hello".to_owned(),
    };
    let wire = String::from_utf8(injected.to_wire_bytes())
        .map_err(|err| format!("invalid utf-8: {err}"))?;
    assert_eq!(wire, "20 text/geminiX-Injected: 1\r\nhello");

    let long_utf8 = GeminiResponse {
        status: 20,
        meta: "é".repeat(600),
        body: String::new(),
    };
    let bytes = long_utf8.to_wire_bytes();
    let text = String::from_utf8(bytes).map_err(|err| format!("invalid utf-8: {err}"))?;
    let meta = text
        .strip_prefix("20 ")
        .and_then(|s| s.strip_suffix("\r\n"))
        .ok_or_else(|| "missing status/crlf framing".to_owned())?;
    assert_eq!(meta.len(), 1024);
    assert_eq!(meta.chars().count(), 512);
    Ok(())
}

#[test]
fn wire_bytes_includes_body_only_for_2x_statuses() {
    for status in [10u16, 11, 30, 40, 51, 59, 60] {
        let resp = GeminiResponse {
            status,
            meta: "meta".to_owned(),
            body: "should-not-appear".to_owned(),
        };
        assert_eq!(
            resp.to_wire_bytes(),
            format!("{status} meta\r\n").into_bytes()
        );
    }

    for status in [20u16, 29] {
        let resp = GeminiResponse {
            status,
            meta: "text/gemini".to_owned(),
            body: "# Body\n".to_owned(),
        };
        assert_eq!(
            resp.to_wire_bytes(),
            format!("{status} text/gemini\r\n# Body\n").into_bytes()
        );
    }
}

#[test]
fn dispatch_rejects_malformed_urls_with_status_59() {
    let registry = GeminiRegistry::new();
    let oversize = format!("gemini://localhost/{}", "a".repeat(1024));
    for bad in [
        "",
        "\r\n",
        oversize.as_str(),
        "gemini://localhost/has space",
        "gemini://localhost/has\ttab",
        "gemini://localhost/page#frag",
        "https://localhost/",
        "gemini://user@localhost/",
        "gemini:///missing-host",
    ] {
        let resp = registry.dispatch_request(bad);
        assert_eq!(resp.status, 59, "expected 59 for {bad:?}, got {resp:?}");
        assert!(resp.body.is_empty());
    }
}

#[test]
fn dispatch_root_lists_registered_apps_in_sorted_order() -> Result<(), String> {
    let registry = GeminiRegistry::new();
    registry.register("zeta", Arc::new(EchoDriver));
    registry.register("alpha", Arc::new(EchoDriver));

    let resp = registry.dispatch_request("gemini://localhost/\r\n");
    assert_eq!(resp.status, 20);
    assert_eq!(resp.meta, "text/gemini");
    let alpha_pos = resp
        .body
        .find("=> /apps/alpha alpha")
        .ok_or_else(|| "missing alpha link".to_owned())?;
    let zeta_pos = resp
        .body
        .find("=> /apps/zeta zeta")
        .ok_or_else(|| "missing zeta link".to_owned())?;
    assert!(alpha_pos < zeta_pos);
    Ok(())
}

#[test]
fn dispatch_builtin_status_routes_cover_1x_through_6x() {
    let registry = GeminiRegistry::new();

    let input_prompt = registry.dispatch_request("gemini://localhost/input");
    assert_eq!(input_prompt.status, 10);
    assert!(input_prompt.body.is_empty());

    let input_answer = registry.dispatch_request("gemini://localhost/input?hello");
    assert_eq!(input_answer.status, 20);
    assert!(input_answer.body.contains("Query: hello"));

    let secret_prompt = registry.dispatch_request("gemini://localhost/secret");
    assert_eq!(secret_prompt.status, 11);

    let secret_answer = registry.dispatch_request("gemini://localhost/secret?topsecret");
    assert_eq!(secret_answer.status, 20);
    assert!(secret_answer.body.contains("redacted"));
    assert!(!secret_answer.body.contains("topsecret"));

    let redirect = registry.dispatch_request("gemini://example.test/redirect");
    assert_eq!(redirect.status, 30);
    assert_eq!(redirect.meta, "gemini://example.test/");

    let loop_resp = registry.dispatch_request("gemini://example.test/loop");
    assert_eq!(loop_resp.status, 30);
    assert_eq!(loop_resp.meta, "gemini://example.test/loop");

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
fn dispatch_routes_registered_app_subpaths_and_queries() {
    let registry = GeminiRegistry::new();
    registry.register("echo", Arc::new(EchoDriver));

    let full = registry.dispatch_request("gemini://localhost/apps/echo/items/42?filter=open");
    assert_eq!(full.status, 20);
    assert_eq!(full.meta, "text/gemini");
    assert!(full.body.contains("# echo"));
    assert!(full.body.contains("path=/items/42 query=filter=open"));

    let shorthand = registry.dispatch_request("gemini://localhost/echo/ping");
    assert_eq!(shorthand.status, 20);
    assert!(shorthand.body.contains("path=/ping"));
}

#[test]
fn dispatch_input_subpath_without_query_prompts_with_status_10() {
    let registry = GeminiRegistry::new();
    registry.register("echo", Arc::new(EchoDriver));

    let prompt = registry.dispatch_request("gemini://localhost/apps/echo/input/name");
    assert_eq!(prompt.status, 10);
    assert_eq!(prompt.meta, "Input for /input/name");
    assert!(prompt.body.is_empty());

    let submitted = registry.dispatch_request("gemini://localhost/apps/echo/input/name?alice");
    assert_eq!(submitted.status, 20);
    assert!(submitted.body.contains("path=/input/name query=alice"));
}

#[test]
fn dispatch_unknown_app_returns_51_and_render_view_sanitizes_control_chars() {
    let registry = GeminiRegistry::new();
    let missing = registry.dispatch_request("gemini://localhost/apps/does-not-exist");
    assert_eq!(missing.status, 51);
    assert_eq!(missing.meta, "Not Found: does-not-exist");
    assert!(missing.body.is_empty());

    let rendered = render_view_as_gemtext("app\x07name", "line1\x00ok\nline2\u{2028}clean");
    assert_eq!(rendered, "# appname\n\nline1ok\nline2clean\n");
}
