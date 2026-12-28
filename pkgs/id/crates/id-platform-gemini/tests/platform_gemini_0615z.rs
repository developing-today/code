//! Integration tests for id-platform-gemini wire formatting and registry basics (Refs #18845).

use std::error::Error;
use std::sync::Arc;

use id_platform_gemini::{GeminiAppDriver, GeminiRegistry, GeminiResponse};

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, _query: Option<&str>) -> String {
        format!("# Echo\n{path}\n")
    }
}

#[test]
fn gemini_response_wire_format_enforces_meta_cap_and_strips_control_chars()
-> Result<(), Box<dyn Error>> {
    let ok = GeminiResponse {
        status: 20,
        meta: "text/gemini\r\n; charset=utf-8\x00".to_owned(),
        body: "# Hello\n".to_owned(),
    };
    let wire = String::from_utf8(ok.to_wire_bytes())?;
    assert_eq!(wire, "20 text/gemini; charset=utf-8\r\n# Hello\n");

    let redirect = GeminiResponse {
        status: 30,
        meta: "gemini://example.test/next".to_owned(),
        body: "must not be emitted on 3x".to_owned(),
    };
    let redirect_wire = String::from_utf8(redirect.to_wire_bytes())?;
    assert_eq!(redirect_wire, "30 gemini://example.test/next\r\n");

    let overlong_meta = "é".repeat(600);
    assert!(overlong_meta.len() > 1024);
    let capped = GeminiResponse {
        status: 10,
        meta: overlong_meta,
        body: String::new(),
    };
    let capped_wire = String::from_utf8(capped.to_wire_bytes())?;
    let Some(meta_line) = capped_wire
        .strip_prefix("10 ")
        .and_then(|s| s.strip_suffix("\r\n"))
    else {
        return Err("missing expected 10 <meta>\r\n framing".into());
    };
    assert_eq!(meta_line.len(), 1024);
    Ok(())
}

#[test]
fn gemini_registry_tracks_registered_drivers_and_debug_summary() {
    let registry = GeminiRegistry::new();
    let empty_debug = format!("{registry:?}");
    assert!(empty_debug.contains("app_count: 0"));
    assert!(empty_debug.contains("preflight_count: 0"));
    assert!(empty_debug.contains("has_default_preflight: false"));

    registry.register("echo", Arc::new(EchoDriver));
    let populated_debug = format!("{registry:?}");
    assert!(populated_debug.contains("app_count: 1"));
}
