//! Integration tests for `id_platform_gemini::preflight` route dispatch,
//! parity card rendering, and fail-closed path/query validation.

use std::collections::BTreeMap;
use std::sync::Arc;

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::conformance_kit::run_core_conformance_kit;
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
use id_platform_gemini::{GeminiAppDriver, GeminiRegistry};

struct StaticDriver;

impl GeminiAppDriver for StaticDriver {
    fn handle_path(&self, _path: &str, _query: Option<&str>) -> String {
        "static capsule".to_owned()
    }
}

fn build_manifest(world_id: &str) -> Result<WorldPreflightManifest, String> {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("Ui"),
        optional: vec![],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "Line", "RocJson", "RocText", "layout.self"]);
    let spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "gemini-compact-links".to_owned(),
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
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| err.to_string())
}

#[test]
fn gemini_platform_declaration_passes_validation_and_conformance() -> Result<(), String> {
    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    validate_platform_declaration(&decl, None).map_err(|err| format!("{err:?}"))?;
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(report.all_passed(), "conformance kit failed: {report:?}");
    Ok(())
}

#[test]
fn default_and_scoped_preflight_routes_serve_gemtext_and_canonical_json() -> Result<(), String> {
    let reg = GeminiRegistry::new();
    let default_manifest = build_manifest("default-world")?;
    let app_manifest = build_manifest("chess-world")?;

    reg.set_default_preflight(default_manifest)
        .map_err(|err| err.to_string())?;
    reg.register_with_preflight("chess", Arc::new(StaticDriver), app_manifest)
        .map_err(|err| err.to_string())?;

    let root = reg.dispatch_request("gemini://localhost/\r\n");
    assert_eq!(root.status, 20);
    assert!(root.body.contains("=> /.id-preflight "));

    let default_card = reg.dispatch_request("gemini://localhost/.id-preflight\r\n");
    assert_eq!(default_card.status, 20);
    assert_eq!(default_card.meta, "text/gemini");
    assert!(
        default_card
            .body
            .contains("# Pre-Connect Parity Card: default-world")
    );
    assert!(default_card.body.contains("=> /.id-preflight.json "));

    let default_json = reg.dispatch_request("gemini://localhost/.id-preflight.json\r\n");
    assert_eq!(default_json.status, 20);
    assert_eq!(default_json.meta, PREFLIGHT_MEDIA_TYPE);
    assert!(default_json.body.contains("default-world"));

    let query_card = reg.dispatch_request("gemini://localhost/.id-preflight?world=chess\r\n");
    assert_eq!(query_card.status, 20);
    assert!(
        query_card
            .body
            .contains("# Pre-Connect Parity Card: chess-world")
    );
    assert!(
        query_card
            .body
            .contains("=> /.id-preflight.json?world=chess ")
    );

    let scoped_card = reg.dispatch_request("gemini://localhost/chess/.id-preflight\r\n");
    assert_eq!(scoped_card.status, 20);
    assert!(scoped_card.body.contains("=> /chess/.id-preflight.json "));

    let app_json = reg.dispatch_request("gemini://localhost/apps/chess/.id-preflight.json\r\n");
    assert_eq!(app_json.status, 20);
    assert_eq!(app_json.meta, PREFLIGHT_MEDIA_TYPE);
    assert!(app_json.body.contains("chess-world"));
    Ok(())
}

#[test]
fn preflight_routes_fail_closed_on_malformed_paths_queries_and_missing_targets() {
    let reg = GeminiRegistry::new();

    for bad_url in [
        "gemini://localhost//.id-preflight\r\n",
        "gemini://localhost/..//.id-preflight\r\n",
        "gemini://localhost/chess/.id-preflight/\r\n",
        "gemini://localhost/chess/.id-preflight?world=chess\r\n",
        "gemini://localhost/apps/chess/.id-preflight?app=chess\r\n",
        "gemini://localhost/.id-preflight?badkey=chess\r\n",
        "gemini://localhost/.id-preflight?world=BAD_UPPER\r\n",
        "gemini://localhost/.id-preflight?world=a&app=b\r\n",
        "gemini://localhost/apps/.id-preflight\r\n",
        "gemini://localhost/a/b/c/.id-preflight\r\n",
        "gemini://localhost/%2e%2e/.id-preflight\r\n",
    ] {
        let resp = reg.dispatch_request(bad_url);
        assert_eq!(resp.status, 59, "expected 59 for {bad_url:?}");
        assert!(resp.body.is_empty());
    }

    for missing_url in [
        "gemini://localhost/.id-preflight\r\n",
        "gemini://localhost/.id-preflight.json\r\n",
        "gemini://localhost/unregistered/.id-preflight\r\n",
        "gemini://localhost/apps/unregistered/.id-preflight.json\r\n",
    ] {
        let resp = reg.dispatch_request(missing_url);
        assert_eq!(resp.status, 51, "expected 51 for {missing_url:?}");
        assert!(resp.body.is_empty());
    }
}

#[test]
fn register_preflight_rejects_invalid_target_ids_and_parity_card_sanitizes_link()
-> Result<(), String> {
    let reg = GeminiRegistry::new();
    let manifest = build_manifest("sanitize-world")?;

    for bad_id in ["", ".", "..", "Upper", "with/slash", "has space"] {
        assert!(
            reg.register_preflight(bad_id, manifest.clone()).is_err(),
            "expected invalid target id rejection for {bad_id:?}"
        );
    }

    let decl = gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
    let card =
        render_gemini_parity_card(&manifest, &decl, "/apps/demo/.id-preflight.json\r\n evil");
    assert!(!card.contains('\r'));
    assert!(
        card.contains(
            "=> /apps/demo/.id-preflight.jsonevil Raw canonical preflight manifest (JSON)"
        )
    );
    Ok(())
}
