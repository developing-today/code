//! Wire framing, L1Pure platform declaration, pre-flight metadata routing, and
//! compat-HTML lowering invariants for [`id_platform_gemini`].

use std::collections::BTreeMap;
use std::sync::Arc;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::{
    BuiltinSurface, PREFLIGHT_MEDIA_TYPE, WorldPreflightManifest, default_surface_identity,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_platform_gemini::preflight::{gemini_platform_declaration, render_gemini_parity_card};
use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, GeminiResponse, gemtext_to_compat_html, render_view_as_gemtext,
};

struct EchoDriver;

impl GeminiAppDriver for EchoDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        match query {
            Some(q) => format!("path={path} query={q}"),
            None => format!("path={path}"),
        }
    }
}

fn build_manifest(world_id: &str) -> Result<WorldPreflightManifest, String> {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: Vec::new(),
    };
    let ceiling = CapOfferSet::from_names(["Ui", "Line", "RocJson", "RocText", "layout.self"]);
    let spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "gemini-compact-menu".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Compact Gemtext menu".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard semantic/1 menu".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        }],
    };
    WorldPreflightManifest::build(
        world_id,
        "release:demo@1.0.0",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned(), "roc-world".to_owned()],
        &doc,
        &ceiling,
        Some(spec),
        Vec::new(),
        None,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("{err:?}"))
}

#[test]
fn gemini_response_wire_bytes_enforce_body_rules_and_meta_ceiling() {
    let ok = GeminiResponse {
        status: 20,
        meta: "text/gemini; charset=utf-8".to_owned(),
        body: "# Hello\n".to_owned(),
    };
    assert_eq!(
        ok.to_wire_bytes(),
        b"20 text/gemini; charset=utf-8\r\n# Hello\n".to_vec()
    );

    // Non-2x responses must omit body even if populated in the struct.
    let redirect = GeminiResponse {
        status: 30,
        meta: "gemini://example.test/next\r\nInjected".to_owned(),
        body: "should-not-appear".to_owned(),
    };
    let wire = String::from_utf8_lossy(&redirect.to_wire_bytes()).into_owned();
    assert!(wire.starts_with("30 gemini://example.test/next"));
    assert!(wire.ends_with("\r\n"));
    assert!(!wire.contains("should-not-appear"));
    assert!(!wire[..wire.len() - 2].contains('\r'));
    assert!(!wire[..wire.len() - 2].contains('\n'));

    // Meta longer than 1024 bytes is truncated on a valid UTF-8 boundary.
    let long_meta = "é".repeat(700);
    let oversized = GeminiResponse {
        status: 10,
        meta: long_meta,
        body: String::new(),
    };
    let bytes = oversized.to_wire_bytes();
    assert!(std::str::from_utf8(&bytes).is_ok());
    // "10 " (3 bytes) + <= 1024 meta bytes + "\r\n" (2 bytes) = <= 1029 bytes.
    assert!(bytes.len() <= 1029);
}

#[test]
fn dispatch_request_rejects_malformed_urls_with_status_59() {
    let registry = GeminiRegistry::new();

    for bad in [
        "",
        "   ",
        "gemini://example.test/has space",
        "gemini://example.test/has#fragment",
        "gemini://example.test/has\x07bell",
    ] {
        let resp = registry.dispatch_request(bad);
        assert_eq!(resp.status, 59, "expected 59 for malformed URL `{bad}`");
        assert!(resp.body.is_empty());
    }

    let oversize_url = format!("gemini://example.test/{}", "a".repeat(1025));
    let resp = registry.dispatch_request(&oversize_url);
    assert_eq!(resp.status, 59);
}

#[test]
fn gemini_platform_declaration_validates_and_renders_parity_card() {
    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    assert_eq!(decl.platform, "roc-gemini");
    assert!(validate_platform_declaration(&decl, None).is_ok());
    assert!(decl.offered_capabilities.iter().any(|c| c == "Ui"));
    assert!(decl.offered_capabilities.iter().any(|c| c == "layout.self"));

    let built = build_manifest("world-alpha");
    assert!(built.is_ok());
    if let Ok(manifest) = built {
        let card = render_gemini_parity_card(&manifest, &decl, "/.id-preflight.json");
        assert!(card.contains("# Pre-Connect Parity Card: world-alpha"));
        assert!(card.contains("* Platform: roc-gemini"));
        assert!(card.contains("=> /.id-preflight.json Raw canonical preflight manifest (JSON)"));
    }
}

#[test]
fn preflight_registration_and_routing_enforce_ids_paths_and_media_types() {
    let registry = GeminiRegistry::new();
    let built = build_manifest("world-alpha");
    assert!(built.is_ok());
    let Ok(manifest) = built else {
        return;
    };

    // Invalid target IDs fail closed.
    for bad_id in ["", ".", "..", "UpperCase", "bad/slash", "bad space"] {
        assert!(
            registry
                .register_preflight(bad_id, manifest.clone())
                .is_err()
        );
    }

    assert!(registry.set_default_preflight(manifest.clone()).is_ok());
    assert!(
        registry
            .register_with_preflight("demo-app", Arc::new(EchoDriver), manifest)
            .is_ok()
    );

    // Default preflight card (Gemtext) and canonical JSON endpoints.
    let card_resp = registry.dispatch_request("gemini://example.test/.id-preflight\r\n");
    assert_eq!(card_resp.status, 20);
    assert!(card_resp.meta.starts_with("text/gemini"));
    assert!(card_resp.body.contains("world-alpha"));

    let json_resp = registry.dispatch_request("gemini://example.test/.id-preflight.json\r\n");
    assert_eq!(json_resp.status, 20);
    assert_eq!(json_resp.meta, PREFLIGHT_MEDIA_TYPE);
    assert!(json_resp.body.contains("\"world_id\":\"world-alpha\""));

    // Query-addressed target preflight.
    let app_json =
        registry.dispatch_request("gemini://example.test/.id-preflight.json?app=demo-app\r\n");
    assert_eq!(app_json.status, 20);
    assert_eq!(app_json.meta, PREFLIGHT_MEDIA_TYPE);

    // Missing target returns 51 Not Found.
    let missing =
        registry.dispatch_request("gemini://example.test/.id-preflight.json?app=unknown-app\r\n");
    assert_eq!(missing.status, 51);

    // Traversal and bad query encodings fail closed with 59 Bad Request.
    for probe in [
        "gemini://example.test/..%2f.id-preflight",
        "gemini://example.test//.id-preflight",
        "gemini://example.test/.id-preflight?badkey=demo-app",
        "gemini://example.test/.id-preflight?app=BadUpper",
    ] {
        let resp = registry.dispatch_request(probe);
        assert_eq!(resp.status, 59, "expected 59 for preflight probe `{probe}`");
    }
}

#[test]
fn gemtext_and_compat_html_lowering_preserve_headings_and_links() {
    let gemtext = render_view_as_gemtext("demo-app", "Welcome\nSecond line");
    assert!(gemtext.contains("Welcome"));

    let html = gemtext_to_compat_html(
        "demo-app",
        "# Title\n=> /next Next Page\n> Quoted line\n* Bullet item\n",
    );
    assert!(html.contains("Title"));
    assert!(html.contains("Next Page"));
    assert!(html.contains("Quoted line"));
    assert!(html.contains("Bullet item"));
}
