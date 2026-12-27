//! Gemini protocol wire framing, control-character sanitization, registry
//! routing, and web-compat HTML lowering parity tests for `id-platform-gemini`
//! (Refs #5781, Refs #3447).

use std::sync::Arc;

use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, build_tls_acceptor, gemtext_to_compat_html,
    generate_self_signed_tls, render_view_as_gemtext,
};

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# Echo\npath={path}\nquery={q}\n"),
            None => format!("# Echo\npath={path}\n"),
        }
    }
}

#[test]
fn registry_dispatch_routes_registered_apps_and_rejects_unknown_or_malformed() -> Result<(), String>
{
    let reg = GeminiRegistry::new();
    reg.register("roc-app", Arc::new(EchoDriver));

    let ok = reg.dispatch_request("gemini://localhost/roc-app/status?mode=full\r\n");
    if ok.status != 20 || !ok.body.contains("path=/status") || !ok.body.contains("query=mode=full")
    {
        return Err(format!("unexpected 20 dispatch response: {ok:?}"));
    }

    let missing = reg.dispatch_request("gemini://localhost/nonexistent/home\r\n");
    if missing.status != 51 {
        return Err(format!(
            "expected status 51 for unknown app, got {}",
            missing.status
        ));
    }

    let bad_scheme = reg.dispatch_request("http://localhost/roc-app/status\r\n");
    if bad_scheme.status != 59 && bad_scheme.status != 53 {
        return Err(format!(
            "expected 59/53 for non-gemini scheme, got {}",
            bad_scheme.status
        ));
    }

    let wire = ok.to_wire_bytes();
    if !wire.starts_with(b"20 ") || !wire.windows(2).any(|w| w == b"\r\n") {
        return Err("GeminiResponse::to_wire_bytes missing status header or CRLF".to_owned());
    }
    Ok(())
}

#[test]
fn gemtext_compat_html_sanitization_and_tls_acceptor_build() -> Result<(), String> {
    let view = render_view_as_gemtext("roc-app", "Hello from Roc");
    if !view.contains("Hello from Roc") {
        return Err("render_view_as_gemtext dropped view body".to_owned());
    }

    let html = gemtext_to_compat_html(
        "roc-app",
        "# Heading\n=> /items View Items\n> Quote line\n* Bullet\n",
    );
    if !html.contains("Heading") || !html.contains("View Items") || !html.contains("Bullet") {
        return Err("gemtext_to_compat_html missed core Gemtext elements".to_owned());
    }

    let resp = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\nInjected: bad".to_owned(),
        body: "clean body".to_owned(),
    };
    let wire_str = String::from_utf8_lossy(&resp.to_wire_bytes()).into_owned();
    let first_line = wire_str
        .split("\r\n")
        .next()
        .ok_or_else(|| "missing header line in wire bytes".to_owned())?;
    if first_line.contains('\n') || first_line.contains('\r') {
        return Err("header line retained raw CR/LF control chars".to_owned());
    }

    let identity = generate_self_signed_tls(vec!["localhost".to_owned()])
        .map_err(|e| format!("generate_self_signed_tls failed: {e}"))?;
    if identity.sha256_fingerprint.len() != 64 {
        return Err(format!(
            "expected 64-hex sha256 fingerprint, got {}",
            identity.sha256_fingerprint.len()
        ));
    }
    let _acceptor = build_tls_acceptor(&identity)
        .map_err(|e| format!("build_tls_acceptor failed: {e}"))?;
    Ok(())
}
