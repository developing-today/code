#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html,
    generate_self_signed_tls, render_view_as_gemtext,
};

struct StaticGeminiApp;

impl GeminiAppDriver for StaticGeminiApp {
    fn handle_path(&self, path: &str, _query: Option<&str>) -> String {
        format!("path={path}")
    }
}

#[test]
fn gemini_wire_bytes_registry_and_render_helpers() {
    let resp = GeminiResponse {
        status: 20,
        meta: "text/gemini".to_owned(),
        body: "# Hello
"
        .to_owned(),
    };
    let wire = resp.to_wire_bytes();
    assert!(wire.starts_with(b"20 text/gemini\r\n"));

    let reg = GeminiRegistry::new();
    reg.register("demo", Arc::new(StaticGeminiApp));
    let out = reg.dispatch_request("gemini://localhost/demo/home\r\n");
    assert_eq!(out.status, 20);
    assert!(out.body.contains("path=/home"));

    let gem = render_view_as_gemtext("demo", "plain view");
    assert!(gem.contains("plain view"));
    let html = gemtext_to_compat_html(
        "demo",
        "# Title
=> /next Next
",
    );
    assert!(html.contains("Title"));

    let tls = generate_self_signed_tls(vec!["localhost".to_owned()]).unwrap();
    assert!(!tls.cert_der.is_empty());
    assert!(!tls.key_der.is_empty());
    assert_eq!(tls.sha256_fingerprint.len(), 64);
}
