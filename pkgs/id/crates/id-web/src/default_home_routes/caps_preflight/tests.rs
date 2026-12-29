//! Real `tower::ServiceExt::oneshot` tests for all 5 `caps_preflight` routes
//! mounted on BOTH `default_home::default_home_routes()` AND top-level
//! `create_router(state, WebSecurity::...)`, killing `M-WEB-1..M-WEB-6`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, PinnedPurityEnvelope, SlotCompositionSpec,
    evaluate_workspace_purity,
};
use id_caps::session_synth::{
    BuiltinSurface, PREFLIGHT_MEDIA_TYPE, PlatformDeclarationWire, WorldPreflightManifest,
    default_surface_identity, hex_encode,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, PlatformParitySnapshot,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::default_home::default_home_routes;
use crate::runs::{ManifestCapabilities, RunManifest};
use crate::{AppState, WebSecurity, create_router};

async fn make_state(
    world_hub: Option<WorldHub>,
    run_apps: BTreeMap<String, RunManifest>,
) -> (AppState, tempfile::TempDir) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "caps-preflight-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let mut state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [9u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    state.world = world_hub;
    state.run_apps = Arc::new(run_apps);
    (state, dir)
}

async fn send_json_post(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap();
    (status, parsed)
}

#[tokio::test]
async fn m_web_1_2_3_4_well_known_preflight_etag_304_invalidation_and_run_apps_fallback() {
    let svc = WorldService::new(
        WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap()),
        Some("admin".to_owned()),
    );
    let hub = WorldHub::single(svc.clone());
    let mut runs = BTreeMap::new();
    runs.insert(
        "demo-run".to_owned(),
        RunManifest {
            app: "demo-run".to_owned(),
            version: "1.2.3".to_owned(),
            client_side: vec![],
            capabilities: ManifestCapabilities {
                required: vec!["Ui".to_owned()],
                optional: vec!["chat.history".to_owned()],
            },
            pages: crate::presentation::Pages::Multi,
            transport: None,
            root: None,
        },
    );
    let (state, _dir) = make_state(Some(hub), runs).await;

    // Test on BOTH default_home_routes() AND top-level create_router!
    let home_router = default_home_routes().with_state(state.clone());
    let top_router = create_router(state, WebSecurity::default());

    for app in [&home_router, &top_router] {
        // M-WEB-1: Invalid world IDs -> 400 Bad Request
        for bad_id in ["UPPER_CASE", "bad..id", &"a".repeat(65)] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/.well-known/id/world/{bad_id}/preflight"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{bad_id}");
        }

        // M-WEB-2: Nonexistent world -> 404 even with If-None-Match: *
        let resp_404 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/id/world/nonexistent/preflight")
                    .header(header::IF_NONE_MATCH, "*")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);
    }

    // Fetch live WorldHub default world & check byte/digest parity with WorldService!
    let direct_manifest = svc.preflight_manifest("lobby").await.unwrap();
    let resp = top_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/id/world/lobby/preflight")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    // M-WEB-4: Exact media type + nosniff + no-cache + quoted strong ETag
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some(PREFLIGHT_MEDIA_TYPE)
    );
    assert_eq!(
        resp.headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache")
    );
    let etag = resp
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(etag, direct_manifest.etag());
    let body_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let body_str = std::str::from_utf8(&body_bytes).unwrap();
    assert_eq!(body_str, direct_manifest.to_canonical_json().unwrap());

    // M-WEB-3: RFC 9110 If-None-Match matrix (strong, weak, comma-list -> 304 empty body; unquoted -> 200)
    for match_hdr in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"0000\", {etag}, \"ffff\""),
    ] {
        let resp_304 = top_router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/id/world/lobby/preflight")
                    .header(header::IF_NONE_MATCH, match_hdr.as_str())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_304.status(), StatusCode::NOT_MODIFIED, "{match_hdr}");
        assert_eq!(
            resp_304
                .headers()
                .get(header::ETAG)
                .unwrap()
                .to_str()
                .unwrap(),
            etag
        );
        assert!(
            to_bytes(resp_304.into_body(), 1024)
                .await
                .unwrap()
                .is_empty()
        );
    }

    // Unquoted digest must NOT produce 304
    let unquoted = direct_manifest.manifest_digest_hex();
    let resp_unquoted = top_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/id/world/lobby/preflight")
                .header(header::IF_NONE_MATCH, unquoted)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_unquoted.status(), StatusCode::OK);

    // Mutating live world ceiling dynamically invalidates old ETag!
    svc.world()
        .set_caps_ceiling(vec!["time.now".to_owned()])
        .await
        .unwrap();
    let resp_mutated = top_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/id/world/lobby/preflight")
                .header(header::IF_NONE_MATCH, etag.as_str())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_mutated.status(), StatusCode::OK);
    let new_etag = resp_mutated
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_ne!(new_etag, etag);

    // Fallback to state.run_apps works cleanly
    let resp_run = top_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/id/world/demo-run/preflight")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_run.status(), StatusCode::OK);
    let run_body = to_bytes(resp_run.into_body(), 1024 * 1024).await.unwrap();
    let decoded = WorldPreflightManifest::from_canonical_json(
        std::str::from_utf8(&run_body).unwrap(),
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    assert_eq!(decoded.world_id, "demo-run");
}

#[tokio::test]
async fn web_security_enforces_token_and_origin_on_all_five_routes() {
    let (state, _dir) = make_state(None, BTreeMap::new()).await;
    let security = WebSecurity {
        token: Some("secret-bearer".to_owned()),
        ..WebSecurity::default()
    };
    let app = create_router(state, security);

    for (method, uri, body) in [
        ("GET", "/.well-known/id/world/arena/preflight", ""),
        ("POST", "/api/caps/preflight", "{}"),
        ("POST", "/api/caps/agreement-diff", "{}"),
        ("POST", "/api/caps/purity-regression", "{}"),
        ("POST", "/api/caps/parity-drift", "{}"),
    ] {
        // Missing token -> 401
        let r_missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            r_missing.status(),
            StatusCode::UNAUTHORIZED,
            "missing token did not 401 on {method} {uri}"
        );

        // Wrong token -> 401
        let r_wrong = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::AUTHORIZATION, "Bearer wrong-token")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            r_wrong.status(),
            StatusCode::UNAUTHORIZED,
            "wrong token did not 401 on {method} {uri}"
        );

        // Cross-origin request with valid token -> 403
        let r_cors = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::HOST, "localhost:3000")
                    .header(header::ORIGIN, "https://evil.example")
                    .header(header::AUTHORIZATION, "Bearer secret-bearer")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            r_cors.status(),
            StatusCode::FORBIDDEN,
            "cross-origin did not 403 on {method} {uri}"
        );
    }
}

#[tokio::test]
async fn m_web_5_6_post_preflight_agreement_diff_purity_regression_and_parity_drift() {
    let (state, _dir) = make_state(None, BTreeMap::new()).await;
    let app = create_router(state, WebSecurity::default());

    // 1. POST /api/caps/preflight: happy path (StartDegraded), refusal (422), tampered manifest (400)
    let toml_ok = r#"
schema_version = 1
required = { cap = "Ui" }
[[optional]]
id = "http-ext"
degrade_note = "Offline mode"
expr = { cap = "http.fetch" }
"#;
    let (status, out_ok) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({
            "requirements_toml": toml_ok,
            "client_surface": "roc-gemini",
            "purity_level": "pure",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out_ok}");
    assert_eq!(out_ok["verdict"], "start_degraded");
    let baseline_ag = out_ok["agreement"].clone();

    // Uncertified scan -> 422 Refused
    let (status_ref, out_ref) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({
            "requirements_toml": "schema_version = 1\nrequired = { cap = \"Ui\" }\n",
            "client_surface": "roc-gemini",
            "purity_level": "pure",
            "scanned": { "capabilities": ["Ui"], "certified": false },
        }),
    )
    .await;
    assert_eq!(status_ref, StatusCode::UNPROCESSABLE_ENTITY, "{out_ref}");
    assert_eq!(out_ref["verdict"], "refused");

    // Wildcard in requirements_toml -> 400 fail-closed
    let (status_wild, _) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({
            "requirements_toml": "schema_version = 1\nrequired = { cap = \"*\" }\n",
            "client_surface": "roc-gemini",
        }),
    )
    .await;
    assert_eq!(status_wild, StatusCode::BAD_REQUEST);

    // M-WEB-6: Tampered manifest digest -> 400
    let mut bad_manifest = WorldPreflightManifest::build(
        "arena",
        "rel-1",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned()],
        &CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("Ui"),
            optional: vec![],
        },
        &CapOfferSet::from_names(["Ui"]),
        None,
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    let mut bytes = bad_manifest.manifest_digest_bytes().unwrap();
    bytes[0] ^= 0x01;
    bad_manifest.manifest_digest = hex_encode(&bytes);
    let (status_tamper, _) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({
            "manifest": bad_manifest,
            "client_surface": "roc-gemini",
        }),
    )
    .await;
    assert_eq!(status_tamper, StatusCode::BAD_REQUEST);

    // 2. POST /api/caps/agreement-diff: equivalent -> auto_approve; 1-bit flipped -> integrity_invalid
    let (st_eq, diff_eq) = send_json_post(
        &app,
        "/api/caps/agreement-diff",
        json!({
            "baseline": baseline_ag,
            "candidate": baseline_ag,
        }),
    )
    .await;
    assert_eq!(st_eq, StatusCode::OK, "{diff_eq}");
    assert_eq!(diff_eq["decision"], "auto_approve_equivalent");

    let mut tampered_ag = baseline_ag.clone();
    let first_byte = tampered_ag["agreement_hash"][0].as_u64().unwrap();
    tampered_ag["agreement_hash"][0] = json!(first_byte ^ 1);
    let (st_bad_ag, diff_bad) = send_json_post(
        &app,
        "/api/caps/agreement-diff",
        json!({
            "baseline": baseline_ag,
            "candidate": tampered_ag,
        }),
    )
    .await;
    assert_eq!(st_bad_ag, StatusCode::OK, "{diff_bad}");
    assert_eq!(diff_bad["decision"], "require_explicit_consent");
    assert!(
        diff_bad["triggers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["trigger"] == "integrity_invalid"),
        "{diff_bad}"
    );

    // 3. POST /api/caps/purity-regression (M-WEB-5: server-derived CapabilityProfile + uncertified + B1)
    let pure_host = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["layout.self".to_owned()]),
    );
    let base_slot = SlotCompositionSpec {
        slot_id: "pane-1".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: pure_host.clone(),
        shared_writable_channels: BTreeSet::new(),
    };
    let pinned = PinnedPurityEnvelope::from_workspace(
        &evaluate_workspace_purity(&pure_host, &[base_slot], &PROVIDER_REGISTRY),
        false,
    );

    // Impure cap `http.fetch` + B1 shared channel -> passed == false
    let (st_pur, pur_out) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["layout.self"],
            "host_certified": true,
            "candidate_slots": [{
                "slot_id": "pane-1",
                "app_id": "notes",
                "mode": "embed",
                "child_capabilities": ["http.fetch"],
                "child_certified": true,
                "shared_writable_channels": ["bus-1"],
            }],
        }),
    )
    .await;
    assert_eq!(st_pur, StatusCode::OK, "{pur_out}");
    assert_eq!(pur_out["passed"], false);
    assert_eq!(pur_out["requires_confirmation"], true);

    // Uncertified host -> fails closed even with pure cap names!
    let (st_uncert, uncert_out) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["layout.self"],
            "host_certified": false,
            "candidate_slots": [],
        }),
    )
    .await;
    assert_eq!(st_uncert, StatusCode::OK, "{uncert_out}");
    assert_eq!(uncert_out["passed"], false);

    // Duplicate slot_id -> 400
    let (st_dup, _) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["layout.self"],
            "host_certified": true,
            "candidate_slots": [
                {"slot_id": "dup", "app_id": "a", "mode": "embed", "child_capabilities": [], "child_certified": true},
                {"slot_id": "dup", "app_id": "b", "mode": "embed", "child_capabilities": [], "child_certified": true},
            ],
        }),
    )
    .await;
    assert_eq!(st_dup, StatusCode::BAD_REQUEST);

    // 4. POST /api/caps/parity-drift: epoch regression -> Blocking!
    let spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "gem-view".to_owned(),
            platform: "roc-gemini".to_owned(),
            kind: SpecializationKind::GeminiClientCert,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Compact view".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard view".to_owned(),
            requires_capabilities: vec!["Ui".to_owned()],
            params: BTreeMap::new(),
        }],
    };
    let d_hi = BuiltinSurface::Gemini.declaration(
        default_surface_identity(BuiltinSurface::Gemini),
        5,
        100,
    );
    let d_lo = BuiltinSurface::Gemini.declaration(
        default_surface_identity(BuiltinSurface::Gemini),
        2,
        100,
    );
    let snap_hi = PlatformParitySnapshot::capture(&spec, &d_hi);
    let snap_lo = PlatformParitySnapshot::capture(&spec, &d_lo);

    let (st_drift, drift_out) = send_json_post(
        &app,
        "/api/caps/parity-drift",
        json!({
            "baseline_snapshot": snap_hi,
            "candidate_snapshot": snap_lo,
        }),
    )
    .await;
    assert_eq!(st_drift, StatusCode::OK, "{drift_out}");
    assert_eq!(drift_out["requires_blocking_action"], true);
    assert_eq!(drift_out["has_regressions"], true);

    // Upgrade mode with PlatformDeclarationWire also works
    let (st_upgrade, upgrade_out) = send_json_post(
        &app,
        "/api/caps/parity-drift",
        json!({
            "baseline_specializations": spec,
            "baseline_platform": PlatformDeclarationWire::from_declaration(&d_lo),
            "candidate_specializations": spec,
            "candidate_platform": PlatformDeclarationWire::from_declaration(&d_hi),
        }),
    )
    .await;
    assert_eq!(st_upgrade, StatusCode::OK, "{upgrade_out}");
    assert_eq!(upgrade_out["requires_blocking_action"], false);
}

#[tokio::test]
async fn m_web_5_8_11_13_15_16_kill_surviving_mutants_and_alias_parity_drift() {
    let (state, _dir) = make_state(None, BTreeMap::new()).await;
    let app = create_router(state, WebSecurity::default());

    // Build pinned pure workspace envelope (layout.self host + pure embed pane-1)
    let pure_host = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["layout.self".to_owned()]),
    );
    let base_slot = SlotCompositionSpec {
        slot_id: "pane-1".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: pure_host.clone(),
        shared_writable_channels: BTreeSet::new(),
    };
    let pinned = PinnedPurityEnvelope::from_workspace(
        &evaluate_workspace_purity(&pure_host, &[base_slot], &PROVIDER_REGISTRY),
        false,
    );

    // 1. M-WEB-5c: isolated http.fetch with ZERO shared_writable_channels (no B1 masking!)
    let (st_child, out_child) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["layout.self"],
            "host_certified": true,
            "candidate_slots": [{
                "slot_id": "pane-1",
                "app_id": "notes",
                "mode": "embed",
                "child_capabilities": ["http.fetch"],
                "child_certified": true,
                "shared_writable_channels": [],
            }],
        }),
    )
    .await;
    assert_eq!(st_child, StatusCode::OK, "{out_child}");
    assert_eq!(out_child["passed"], false);
    assert_eq!(out_child["requires_confirmation"], true);
    assert_eq!(out_child["observed"]["self_level"], "pure");
    assert_eq!(out_child["observed"]["envelope_level"], "fetch_impure");
    assert!(
        out_child["regressions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "slot_purity_escalated"),
        "expected slot_purity_escalated, got {out_child}"
    );

    let (st_host, out_host) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["http.fetch"],
            "host_certified": true,
            "candidate_slots": [],
        }),
    )
    .await;
    assert_eq!(st_host, StatusCode::OK, "{out_host}");
    assert_eq!(out_host["passed"], false);
    assert_eq!(out_host["observed"]["self_level"], "fetch_impure");
    assert!(
        out_host["regressions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "self_purity_regressed"),
        "expected self_purity_regressed, got {out_host}"
    );

    // 2. M-WEB-5a: wildcard "*" B2/B3 & B1 expansion + "<unknown>" certification clearing
    let (st_wild_host, out_wild_host) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["*"],
            "host_certified": true,
            "candidate_slots": [{
                "slot_id": "pane-1",
                "app_id": "notes",
                "mode": "embed",
                "child_capabilities": ["layout.self"],
                "child_certified": true,
                "shared_writable_channels": [],
            }],
        }),
    )
    .await;
    assert_eq!(st_wild_host, StatusCode::OK, "{out_wild_host}");
    assert_eq!(out_wild_host["passed"], false);
    assert_eq!(out_wild_host["observed"]["any_escalated"], true);
    let regs_wh = out_wild_host["regressions"].as_array().unwrap();
    assert!(
        regs_wh
            .iter()
            .any(|r| r["kind"] == "slot_embed_breach_introduced"),
        "expected slot_embed_breach_introduced from host wildcard *, got {out_wild_host}"
    );
    assert!(
        regs_wh
            .iter()
            .any(|r| r["kind"] == "slot_mode_escalated" && r["breach_induced"] == true),
        "expected breach-induced slot_mode_escalated from host wildcard *, got {out_wild_host}"
    );

    let (st_wild_child, out_wild_child) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["clipboard.read"],
            "host_certified": true,
            "candidate_slots": [{
                "slot_id": "pane-1",
                "app_id": "notes",
                "mode": "embed",
                "child_capabilities": ["*"],
                "child_certified": true,
                "shared_writable_channels": [],
            }],
        }),
    )
    .await;
    assert_eq!(st_wild_child, StatusCode::OK, "{out_wild_child}");
    assert_eq!(out_wild_child["passed"], false);
    assert_eq!(out_wild_child["observed"]["any_escalated"], true);
    assert!(
        out_wild_child["regressions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "slot_embed_breach_introduced"),
        "expected implicit B1 clipboard breach from child wildcard *, got {out_wild_child}"
    );

    let (st_unk, out_unk) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["<unknown>"],
            "host_certified": true,
            "candidate_slots": [],
        }),
    )
    .await;
    assert_eq!(st_unk, StatusCode::OK, "{out_unk}");
    assert_eq!(out_unk["passed"], false);
    assert_eq!(out_unk["observed"]["self_level"], "unscoped_impure");

    // Direct unit checks on derive_server_profile
    let prof_http = super::handlers::derive_server_profile(&["http.fetch".to_owned()], true);
    assert!(prof_http.impure.contains("http.fetch"));
    assert!(prof_http.pure.is_empty());
    assert!(prof_http.certified);

    let prof_unk = super::handlers::derive_server_profile(&["<unknown>".to_owned()], true);
    assert!(!prof_unk.certified);
    assert!(prof_unk.impure.contains("<unknown>"));

    let prof_wild = super::handlers::derive_server_profile(&["*".to_owned()], true);
    assert!(prof_wild.impure.contains("http.fetch"));
    assert!(prof_wild.impure.contains("ipc.call"));

    // 3. M-WEB-16: empty/whitespace slot_id and app_id -> 400
    for bad_slot_id in ["", " \t "] {
        let (st, body) = send_json_post(
            &app,
            "/api/caps/purity-regression",
            json!({
                "pinned": pinned,
                "host_capabilities": ["layout.self"],
                "host_certified": true,
                "candidate_slots": [{
                    "slot_id": bad_slot_id,
                    "app_id": "notes",
                    "mode": "embed",
                    "child_capabilities": [],
                    "child_certified": true,
                }],
            }),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], "invalid_slot_id");
    }
    let (st_app_id, body_app_id) = send_json_post(
        &app,
        "/api/caps/purity-regression",
        json!({
            "pinned": pinned,
            "host_capabilities": ["layout.self"],
            "host_certified": true,
            "candidate_slots": [{
                "slot_id": "pane-1",
                "app_id": "   ",
                "mode": "embed",
                "child_capabilities": [],
                "child_certified": true,
            }],
        }),
    )
    .await;
    assert_eq!(st_app_id, StatusCode::BAD_REQUEST, "{body_app_id}");
    assert_eq!(body_app_id["error"], "invalid_app_id");

    // 4. M-WEB-11: unknown world_id -> 404 (not 400); invalid world_id -> 400
    let (st_nf, body_nf) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({ "world_id": "nonexistent", "client_surface": "roc-gemini" }),
    )
    .await;
    assert_eq!(st_nf, StatusCode::NOT_FOUND, "{body_nf}");
    assert_eq!(body_nf["error"], "world_not_found");

    let (st_bad_w, body_bad_w) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({ "world_id": "BAD_UPPER", "client_surface": "roc-gemini" }),
    )
    .await;
    assert_eq!(st_bad_w, StatusCode::BAD_REQUEST, "{body_bad_w}");
    assert_eq!(body_bad_w["error"], "invalid_world_id");

    // 5. M-WEB-13: multiple sources AND zero sources -> 400 ambiguous_preflight_source
    let valid_manifest = WorldPreflightManifest::build(
        "arena",
        "rel-1",
        PurityLevel::L1Pure,
        vec!["roc-gemini".to_owned()],
        &CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("Ui"),
            optional: vec![],
        },
        &CapOfferSet::from_names(["Ui"]),
        None,
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    let req_toml = "schema_version = 1\nrequired = { cap = \"Ui\" }\n";

    for ambiguous_body in [
        json!({
            "manifest": valid_manifest,
            "requirements_toml": req_toml,
            "client_surface": "roc-gemini",
        }),
        json!({
            "world_id": "nonexistent",
            "requirements_toml": req_toml,
            "client_surface": "roc-gemini",
        }),
        json!({
            "client_surface": "roc-gemini",
        }),
    ] {
        let (st, body) = send_json_post(&app, "/api/caps/preflight", ambiguous_body).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], "ambiguous_preflight_source");
    }

    // 6. M-WEB-15: both client_surface and client_platform -> 400 ambiguous_client_platform
    let gem_decl = BuiltinSurface::Gemini.declaration(
        default_surface_identity(BuiltinSurface::Gemini),
        1,
        100,
    );
    let (st_amb_plat, body_amb_plat) = send_json_post(
        &app,
        "/api/caps/preflight",
        json!({
            "requirements_toml": req_toml,
            "client_surface": "roc-gemini",
            "client_platform": PlatformDeclarationWire::from_declaration(&gem_decl),
        }),
    )
    .await;
    assert_eq!(st_amb_plat, StatusCode::BAD_REQUEST, "{body_amb_plat}");
    assert_eq!(body_amb_plat["error"], "ambiguous_client_platform");

    // 7. M-WEB-8: POST /api/caps/parity-drift neither mode and both modes -> 400
    let (st_neither, body_neither) =
        send_json_post(&app, "/api/caps/parity-drift", json!({})).await;
    assert_eq!(st_neither, StatusCode::BAD_REQUEST, "{body_neither}");
    assert_eq!(body_neither["error"], "ambiguous_parity_drift_mode");

    let world_spec = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "world-clock".to_owned(),
            platform: "roc-world".to_owned(),
            kind: SpecializationKind::TerminalKeybindings,
            divergence: DivergenceSeverity::ErgonomicEnhanced,
            summary: "Uses live world clock".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard view".to_owned(),
            requires_capabilities: vec!["time.now".to_owned()],
            params: BTreeMap::new(),
        }],
    };
    let ws_base = BuiltinSurface::WorldSession.declaration(
        default_surface_identity(BuiltinSurface::WorldSession),
        1,
        100,
    );
    let mut ws_cand = BuiltinSurface::WorldSession.declaration(
        default_surface_identity(BuiltinSurface::WorldSession),
        2,
        200,
    );
    ws_cand.offered_capabilities.retain(|c| c != "time.now");
    let snap_base = PlatformParitySnapshot::capture(&world_spec, &ws_base);
    let snap_cand = PlatformParitySnapshot::capture(&world_spec, &ws_cand);

    let (st_both, body_both) = send_json_post(
        &app,
        "/api/caps/parity-drift",
        json!({
            "baseline_snapshot": snap_base,
            "candidate_snapshot": snap_cand,
            "baseline_specializations": world_spec,
            "baseline_platform": PlatformDeclarationWire::from_declaration(&ws_base),
            "candidate_specializations": world_spec,
            "candidate_platform": PlatformDeclarationWire::from_declaration(&ws_cand),
        }),
    )
    .await;
    assert_eq!(st_both, StatusCode::BAD_REQUEST, "{body_both}");
    assert_eq!(body_both["error"], "ambiguous_parity_drift_mode");

    // 8. BUG-SYNTH-1 on POST /api/caps/parity-drift upgrade mode ("world_session" <-> "roc-world")
    let (st_alias, body_alias) = send_json_post(
        &app,
        "/api/caps/parity-drift",
        json!({
            "baseline_specializations": world_spec,
            "baseline_platform": PlatformDeclarationWire::from_declaration(&ws_base),
            "candidate_specializations": world_spec,
            "candidate_platform": PlatformDeclarationWire::from_declaration(&ws_cand),
        }),
    )
    .await;
    assert_eq!(st_alias, StatusCode::OK, "{body_alias}");
    assert_eq!(body_alias["has_drift"], true, "{body_alias}");
    assert_eq!(body_alias["has_regressions"], true, "{body_alias}");
    assert_eq!(body_alias["requires_blocking_action"], true, "{body_alias}");
}
