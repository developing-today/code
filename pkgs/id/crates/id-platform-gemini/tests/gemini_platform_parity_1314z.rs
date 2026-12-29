//! Gemini protocol routing, wire framing, gemtext-to-HTML compatibility, and
//! self-signed TLS acceptor parity tests for `id-platform-gemini` (Refs #5855).

use std::error::Error;
use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, build_tls_acceptor, gemtext_to_compat_html,
    generate_self_signed_tls, render_view_as_gemtext,
};

struct QueryEchoApp;

impl GeminiAppDriver for QueryEchoApp {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path};query={q}"),
            None => format!("path={path};query=none"),
        }
    }
}

#[test]
fn gemini_registry_routes_paths_queries_and_missing_apps() {
    let reg = GeminiRegistry::new();
    reg.register("roc-app", Arc::new(QueryEchoApp));

    let ok_resp = reg.dispatch_request("gemini://localhost/roc-app/notes?tag=core\r\n");
    assert_eq!(ok_resp.status, 20);
    assert!(ok_resp.body.contains("path=/notes"));
    assert!(ok_resp.body.contains("query=tag=core"));

    let wire = ok_resp.to_wire_bytes();
    assert!(wire.starts_with(b"20 "));
    assert!(wire.windows(2).any(|w| w == b"\r\n"));

    let missing = reg.dispatch_request("gemini://localhost/no-such-app/home\r\n");
    assert_ne!(missing.status, 20);

    let custom = GeminiResponse {
        status: 51,
        meta: "Not Found".to_owned(),
        body: String::new(),
    };
    assert_eq!(custom.to_wire_bytes(), b"51 Not Found\r\n");
}

#[test]
fn gemtext_render_and_compat_html_preserve_headings_and_links() {
    let gem = render_view_as_gemtext("roc-app", "Welcome to Gemini");
    assert!(gem.contains("Welcome to Gemini"));

    let html = gemtext_to_compat_html("roc-app", "# Heading\n=> /items Browse Items\nPlain line\n");
    assert!(html.contains("Heading"));
    assert!(html.contains("Browse Items"));
    assert!(html.contains("Plain line"));
}

#[test]
fn self_signed_tls_identity_builds_acceptor_with_valid_sha256_fingerprint()
-> Result<(), Box<dyn Error>> {
    let tls = generate_self_signed_tls(vec!["localhost".to_owned()])?;
    assert!(!tls.cert_der.is_empty());
    assert!(!tls.key_der.is_empty());
    assert_eq!(tls.sha256_fingerprint.len(), 64);
    assert!(
        tls.sha256_fingerprint
            .chars()
            .all(|c| c.is_ascii_hexdigit())
    );

    let _acceptor = build_tls_acceptor(&tls)?;
    Ok(())
}
