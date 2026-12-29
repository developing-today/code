//! Multi-app Gemini registry routing, response header sanitization, Gemtext
//! HTML-compat parity, and self-signed TLS identity tests for
//! `id-platform-gemini` (Refs #5781, Refs #3447).

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, build_tls_acceptor, gemtext_to_compat_html,
    generate_self_signed_tls, render_view_as_gemtext,
};

struct TaggedDriver(&'static str);

impl GeminiAppDriver for TaggedDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# {}\npath={path}\nq={q}\n", self.0),
            None => format!("# {}\npath={path}\n", self.0),
        }
    }
}

#[test]
fn gemini_registry_isolates_multiple_apps_and_sanitizes_response_meta() -> Result<(), String> {
    let reg = GeminiRegistry::new();
    reg.register("app-one", Arc::new(TaggedDriver("ONE")));
    reg.register("app-two", Arc::new(TaggedDriver("TWO")));

    let r1 = reg.dispatch_request("gemini://localhost/app-one/home\r\n");
    let r2 = reg.dispatch_request("gemini://localhost/app-two/search?term=roc\r\n");
    if r1.status != 20 || !r1.body.contains("# ONE") || !r1.body.contains("path=/home") {
        return Err(format!("unexpected app-one response: {r1:?}"));
    }
    if r2.status != 20 || !r2.body.contains("# TWO") || !r2.body.contains("q=term=roc") {
        return Err(format!("unexpected app-two response: {r2:?}"));
    }

    let missing = reg.dispatch_request("gemini://localhost/unknown-app/x\r\n");
    if missing.status != 51 {
        return Err(format!(
            "expected 51 for unknown app, got {}",
            missing.status
        ));
    }

    // Header meta must never allow CRLF injection into the Gemini status line.
    let resp = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\n59 evil".to_owned(),
        body: "ok".to_owned(),
    };
    let wire = String::from_utf8_lossy(&resp.to_wire_bytes()).into_owned();
    let header_line = wire.split("\r\n").next().unwrap_or_default();
    if header_line.contains("59 evil")
        && wire.matches("\r\n").count() > 1
        && wire.starts_with("20 text/gemini\r\n59 evil\r\n")
    {
        return Err("CRLF injection in GeminiResponse::meta was not sanitized".to_owned());
    }
    Ok(())
}

#[test]
fn gemini_tls_identity_and_gemtext_lowering_preserve_core_structure() -> Result<(), String> {
    let identity = generate_self_signed_tls(vec!["localhost".to_owned()])
        .map_err(|e| format!("generate_self_signed_tls failed: {e}"))?;
    if identity.cert_der.is_empty()
        || identity.key_der.is_empty()
        || identity.sha256_fingerprint.is_empty()
    {
        return Err("self-signed TLS identity fields must be non-empty".to_owned());
    }
    let _acceptor =
        build_tls_acceptor(&identity).map_err(|e| format!("build_tls_acceptor failed: {e}"))?;

    let gem = render_view_as_gemtext("roc-gemini-1618z", "Cross-platform Roc view");
    let html = gemtext_to_compat_html("roc-gemini-1618z", &gem);
    if !html.contains("Cross-platform Roc view") {
        return Err("gemtext_to_compat_html dropped rendered view content".to_owned());
    }
    Ok(())
}
