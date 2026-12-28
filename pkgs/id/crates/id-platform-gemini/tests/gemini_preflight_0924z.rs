#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive integration tests for `id_platform_gemini` protocol dispatch,
//! wire framing, curator outline extraction, and preflight platform declaration.

use std::sync::Arc;

use id_caps::creation_cap::{CreationCap, CreationLedger};
use id_platform_gemini::curator::{
    CuratorDeclaration, LINK_KIND, MAX_LINKS_PER_PAGE, PAGE_KIND, file_capture, outline,
};
use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

struct EchoQueryDriver;

impl GeminiAppDriver for EchoQueryDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("# Echo\npath={path}\nquery={q}\n"),
            None => format!("# Echo\npath={path}\nquery=none\n"),
        }
    }
}

#[test]
fn registry_dispatches_path_and_query_and_rejects_unknown_app() {
    let reg = GeminiRegistry::new();
    reg.register("echo", Arc::new(EchoQueryDriver));

    let with_query = reg.dispatch_request("gemini://localhost/echo/search?roc\r\n");
    assert_eq!(with_query.status, 20);
    assert!(with_query.body.contains("path=/search"));
    assert!(with_query.body.contains("query=roc"));

    let no_query = reg.dispatch_request("gemini://localhost/echo/index\r\n");
    assert_eq!(no_query.status, 20);
    assert!(no_query.body.contains("path=/index"));
    assert!(no_query.body.contains("query=none"));

    let missing = reg.dispatch_request("gemini://localhost/nonexistent/home\r\n");
    assert_ne!(missing.status, 20);
}

#[test]
fn response_wire_bytes_and_compat_html_preserve_headings_and_links() {
    let resp = GeminiResponse {
        status: 20,
        meta: "text/gemini; charset=utf-8".to_owned(),
        body: "# Capsule\n=> /about About\n".to_owned(),
    };
    let wire = resp.to_wire_bytes();
    assert!(wire.starts_with(b"20 text/gemini; charset=utf-8\r\n"));
    assert!(wire.ends_with(b"=> /about About\n"));

    let gem = render_view_as_gemtext("echo", "hello-roc");
    assert!(gem.contains("hello-roc"));

    let html = gemtext_to_compat_html("echo", "# Capsule\n=> /about About\nPlain line\n");
    assert!(html.contains("Capsule"));
    assert!(html.contains("/about"));
    assert!(html.contains("Plain line"));
}

#[test]
fn curator_outline_caps_links_and_handles_missing_title() {
    let mut doc = String::new();
    for i in 0..(MAX_LINKS_PER_PAGE + 20) {
        doc.push_str(&format!("=> gemini://example.com/{i} Link {i}\n"));
    }
    let parsed = outline(&doc);
    assert_eq!(parsed.title, None);
    // On current main outline() itself is uncapped; the per-page cap is
    // enforced when a capture is filed (curator.rs file_capture takes the
    // first MAX_LINKS_PER_PAGE links and reports the rest as unfiled).
    assert_eq!(parsed.links.len(), MAX_LINKS_PER_PAGE + 20);

    let quota = (MAX_LINKS_PER_PAGE + 20) as u64;
    let declaration = CuratorDeclaration::from_app_toml(&format!(
        "[app]\nid = \"gemini-viewer\"\n\n[curator]\nnamespace = \"gemini/captures\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = {quota}\n"
    ))
    .unwrap()
    .unwrap();
    let cap = CreationCap::issue(declaration.grant(2_000, 1)).unwrap();
    let mut ledger = CreationLedger::new();
    let filing = file_capture(
        &mut ledger,
        &cap,
        "gemini://example.com/",
        doc.as_bytes(),
        1_000,
    )
    .unwrap();
    assert_eq!(filing.links.len(), MAX_LINKS_PER_PAGE);
    assert_eq!(filing.unfiled_links, 20);

    let absent = CuratorDeclaration::from_app_toml("[app]\nid = \"no-curator\"\n").unwrap();
    assert!(absent.is_none());
}
