//! Cross-crate black-box integration suite for R14-M4 (`Refs #18437`):
//! live multi-transport `id-caps` Pass 1–2 runtime wiring & exact pre-flight
//! synthesis across `id-caps`, `id-cli`, `id-worlds`, and `id-web`.
//!
//! Compiles and passes under `--no-default-features`, default features,
//! `--features web`, and `--all-features` with zero `Cargo.toml` or registry
//! edits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, ParamVal,
};
use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::{
    BuiltinSurface, SessionSynthRequest, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    SynthVerdict, WorldPreflightManifest, all_builtin_surface_declarations,
    default_surface_identity, gemini_surface_platform_declaration, gopher_platform_declaration,
    hex_encode, synthesize_session_caps, verify_synthesis_symmetry, web_html_platform_declaration,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_cli::app_manifest::{discover_apps, parse_app_manifest};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{Inbound, SessionConfig, SessionIo, WorldService, run_session_with};
use serde_json::{Value, json};
use tokio::sync::mpsc;

struct ChannelIo {
    inbound: mpsc::Receiver<Inbound>,
    outbound: mpsc::Sender<String>,
}

impl SessionIo for ChannelIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.recv().await.unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.send(frame).await.is_ok()
    }
}

fn spawn_world_session(hub: WorldHub) -> (mpsc::Sender<Inbound>, mpsc::Receiver<String>) {
    let (to_server, inbound) = mpsc::channel(16);
    let (outbound, from_server) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut io = ChannelIo { inbound, outbound };
        Box::pin(run_session_with(&hub, &mut io, SessionConfig::default())).await;
    });
    (to_server, from_server)
}

async fn recv_session_frame(rx: &mut mpsc::Receiver<String>) -> Value {
    let raw = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for /id-world/1 frame")
        .expect("session stream closed unexpectedly");
    serde_json::from_str(&raw).expect("valid JSON frame")
}

#[test]
fn all_six_builtin_surfaces_conform_and_pure_surfaces_reject_http_and_fs() {
    let id = default_surface_identity(BuiltinSurface::WorldSession);
    let decls = all_builtin_surface_declarations(id, 1, 1_700_000_000);
    assert_eq!(decls.len(), 6);
    for decl in &decls {
        validate_platform_declaration(decl, None).unwrap();
        let report = run_core_conformance_kit(decl, &PROVIDER_REGISTRY);
        assert!(
            report.all_passed(),
            "conformance failed for `{}`: {:#?}",
            decl.platform,
            report.results
        );
    }

    // Build a world requiring http.fetch + fs.sandbox.write; pure/HTML surfaces MUST refuse!
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::atom_with_params(
                "http.fetch",
                BTreeMap::from([(
                    "allow".to_owned(),
                    ParamVal::StrList(vec!["api.example.com".to_owned()]),
                )]),
            ),
            CapExpr::atom("fs.sandbox.write"),
        ]),
        optional: vec![],
    };
    let ceiling = CapOfferSet::from_names(["fs.sandbox.write"]).with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com".to_owned()]),
    );
    let manifest = WorldPreflightManifest::build(
        "impure-world",
        "release:1",
        PurityLevel::UnscopedImpure,
        vec!["roc-world".to_owned()],
        &doc,
        &ceiling,
        None,
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    let denied = BTreeSet::new();

    for restricted in [
        gemini_surface_platform_declaration(id, 1, 0),
        web_html_platform_declaration(id, 1, 0),
        gopher_platform_declaration(id, 1, 0),
    ] {
        let out = synthesize_session_caps(&SessionSynthRequest {
            manifest: &manifest,
            client_platform: &restricted,
            operator_ceiling: None,
            client_param_ceilings: None,
            user_denied: &denied,
            scanned: None,
            storage_scope_override: None,
            agreed_at_seq: 0,
            previous_agreement: None,
            approval_policy: None,
            workspace_purity: None,
            previous_parity_snapshot: None,
            registry: &PROVIDER_REGISTRY,
        })
        .unwrap();
        assert_eq!(
            out.verdict,
            SynthVerdict::Refused,
            "surface `{}` must refuse http.fetch + fs.sandbox.write",
            restricted.platform
        );
        assert!(out.refusal.is_some());
    }
}

#[test]
fn signed_manifest_roundtrip_tamper_rejection_and_symmetry() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::atom("Ui"),
            CapExpr::atom_with_params(
                "time.tick",
                BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(200))]),
            ),
        ]),
        optional: vec![],
    };
    let ceiling = CapOfferSet::from_names(["Ui", "time.tick"]).with_param(
        "time.tick",
        "min_interval_ms",
        ParamVal::Int(100),
    );
    let storage = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        Some(4096),
        Some(8),
    );
    let mut manifest = WorldPreflightManifest::build(
        "sym-world",
        "blake3:3333333333333333333333333333333333333333333333333333333333333333",
        PurityLevel::L3JournalPure,
        vec!["roc-world".to_owned(), "roc-stdio".to_owned()],
        &doc,
        &ceiling,
        None,
        vec![],
        Some(storage),
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    let sk = SigningKey::from_bytes(&[17u8; 32]);
    manifest.sign(&sk).unwrap();

    let json = manifest.to_canonical_json().unwrap();
    let cbor = manifest.to_canonical_cbor().unwrap();
    let dec_json = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY).unwrap();
    let dec_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(dec_json, manifest);
    assert_eq!(dec_cbor, manifest);

    // 1-bit tamper on digest fails closed
    let mut tampered = manifest.clone();
    let mut bytes = tampered.manifest_digest_bytes().unwrap();
    bytes[5] ^= 0x04;
    tampered.manifest_digest = hex_encode(&bytes);
    assert!(tampered.validate(&PROVIDER_REGISTRY).is_err());

    // Client and server synthesize identical receipts & agreements
    let cli_decl = BuiltinSurface::CliTerminal.declaration(
        default_surface_identity(BuiltinSurface::CliTerminal),
        1,
        0,
    );
    let denied = BTreeSet::new();
    let req = SessionSynthRequest {
        manifest: &dec_json,
        client_platform: &cli_decl,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 9,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };
    let server_out = synthesize_session_caps(&req).unwrap();
    let client_out = synthesize_session_caps(&req).unwrap();
    verify_synthesis_symmetry(&server_out, &client_out).unwrap();
    assert_eq!(server_out.verdict, SynthVerdict::Start);
}

#[test]
fn app_manifest_all_packaged_apps_and_new_toml_sections_work_together() {
    let apps_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
    let on_disk_manifests_with_interfaces = std::fs::read_dir(&apps_root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            let p = entry.path().join("app.toml");
            p.is_file()
                && std::fs::read_to_string(&p)
                    .map(|src| src.contains("[interfaces"))
                    .unwrap_or(false)
        })
        .count();
    let discovery = discover_apps(&apps_root);
    // Pure roc-world-only apps that omit [interfaces] (e.g. eights/harbor-hex after #26895)
    // currently surface a missing-interfaces discovery error; assert no unexpected errors.
    let unexpected_errors: Vec<_> = discovery
        .errors
        .iter()
        .filter(|err| !err.contains("missing field `interfaces`"))
        .collect();
    assert!(
        unexpected_errors.is_empty(),
        "unexpected packaged app discovery errors: {unexpected_errors:?}"
    );
    assert!(
        on_disk_manifests_with_interfaces >= 71,
        "expected at least 71 packaged apps with [interfaces] in pkgs/id/apps/, found {on_disk_manifests_with_interfaces}"
    );
    assert_eq!(
        discovery.apps.len(),
        on_disk_manifests_with_interfaces,
        "expected every checked-in pkgs/id/apps/*/app.toml with [interfaces] to be discovered"
    );
    for app in &discovery.apps {
        let m = app
            .manifest
            .to_preflight_manifest(
                format!("pkg:{}@{}", app.manifest.app.id, app.manifest.app.version),
                None,
                None,
            )
            .unwrap();
        m.verify_digest().unwrap();
    }

    // Valid extended manifest with [capabilities.expr], [specializations], [purity]
    let valid_toml = r#"
[app]
id = "preflight-app"
name = "Preflight App"
version = "1.0.0"

[interfaces.cli]
commands = ["preflight-app"]

[platforms]
supported = ["roc-world", "roc-gemini"]
purity = "pure"

[capabilities.expr]
schema_version = 1
required = { cap = "Ui" }

[purity]
level = "pure"
composition_mode = "embed"

[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "gem-menu"
platform = "roc-gemini"
kind = "gemini-client-cert"
divergence = "cosmetic-only"
summary = "Compact Gemtext"
affects_other_platforms = false
other_platform_behavior = "Standard menu"
requires_capabilities = ["Ui"]
"#;
    let parsed = parse_app_manifest(valid_toml, "preflight-app").unwrap();
    let preflight = parsed
        .to_preflight_manifest("release:preflight-app@1.0.0", None, None)
        .unwrap();
    assert_eq!(preflight.purity_level, PurityLevel::L1Pure);
    assert!(preflight.specializations.is_some());

    // Contradictory purity fails closed
    let invalid_toml = valid_toml.replace("cap = \"Ui\"", "cap = \"http.fetch\"");
    assert!(parse_app_manifest(&invalid_toml, "preflight-app").is_err());
}

#[tokio::test]
async fn world_session_query_phase_preflight_and_join_confirmation_end_to_end() {
    let svc = WorldService::new(
        WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap()),
        Some("admin".to_owned()),
    );
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();
    let hub = WorldHub::single(svc);

    let (tx, mut rx) = spawn_world_session(hub.clone());
    tx.send(Inbound::Text(
        json!({
            "type": "preflight_query",
            "capability": cap,
            "surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let pf = recv_session_frame(&mut rx).await;
    assert_eq!(pf["type"], "preflight_manifest");
    let expected_ag = pf["agreement_digest"].as_str().unwrap().to_owned();

    // Immediately join on the SAME stream with confirmed agreement_digest
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": expected_ag,
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let snap = recv_session_frame(&mut rx).await;
    assert_eq!(snap["type"], "snapshot");
    assert_eq!(snap["agreement_digest"], expected_ag);

    // Separate stream with mismatched agreement_digest fails closed
    let (tx2, mut rx2) = spawn_world_session(hub);
    tx2.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": "00".repeat(32),
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let err = recv_session_frame(&mut rx2).await;
    assert_eq!(err["type"], "error");
}

#[cfg(feature = "web")]
mod web_live_parity {
    use std::collections::BTreeMap;
    use std::net::SocketAddr;
    use std::sync::Arc;

    use id_caps::session_synth::PREFLIGHT_MEDIA_TYPE;
    use id_web::{AppState, WebSecurity, create_router};
    use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
    use id_worlds::world_hub::WorldHub;
    use id_worlds::world_session::{Inbound, WorldService};
    use iroh_blobs::store::mem::MemStore;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};

    use super::{
        PROVIDER_REGISTRY, WorldPreflightManifest, json, recv_session_frame, spawn_world_session,
    };

    struct HttpResponse {
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

    async fn http_request(
        addr: SocketAddr,
        method: &str,
        path: &str,
        extra_headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> HttpResponse {
        use std::fmt::Write as _;

        let mut stream = TcpStream::connect(addr).await.unwrap();
        let mut req =
            format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
        for (k, v) in extra_headers {
            let _ = write!(req, "{k}: {v}\r\n");
        }
        if let Some(b) = body {
            let _ = write!(req, "Content-Length: {}\r\n\r\n{b}", b.len());
        } else {
            req.push_str("\r\n");
        }
        stream.write_all(req.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let text = String::from_utf8(raw).unwrap();
        let (head, resp_body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status_line = lines.next().unwrap();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let mut headers = BTreeMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
        HttpResponse {
            status,
            headers,
            body: resp_body.to_owned(),
        }
    }

    #[tokio::test]
    async fn live_http_and_world_session_preflight_have_exact_byte_and_digest_parity() {
        let svc = WorldService::new(
            WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        );
        let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
        let cap = guest.expose().to_owned();
        let hub = WorldHub::single(svc.clone());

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
            id_store::tags::TagStore::init_in(&docs, "runtime-parity", dir.path().join("meta"))
                .await
                .unwrap(),
        );
        let mut state = AppState::new(
            store,
            None,
            "runtime-parity-node".to_owned(),
            tag_store,
            [11u8; 32],
            dir.path().join("identities.redb"),
        )
        .await
        .unwrap();
        state.world = Some(hub.clone());

        let app = create_router(state, WebSecurity::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // 1. Fetch HTTP GET /.well-known/id/world/default/preflight over real loopback TCP
        let http_res = http_request(
            addr,
            "GET",
            "/.well-known/id/world/lobby/preflight",
            &[],
            None,
        )
        .await;
        assert_eq!(http_res.status, 200);
        assert_eq!(
            http_res.headers.get("content-type").map(String::as_str),
            Some(PREFLIGHT_MEDIA_TYPE)
        );
        assert_eq!(
            http_res
                .headers
                .get("x-content-type-options")
                .map(String::as_str),
            Some("nosniff")
        );
        let http_etag = http_res.headers["etag"].clone();
        let http_manifest =
            WorldPreflightManifest::from_canonical_json(&http_res.body, &PROVIDER_REGISTRY)
                .unwrap();

        // 2. Fetch /id-world/1 preflight_query on the EXACT SAME WorldHub!
        let (tx, mut rx) = spawn_world_session(hub.clone());
        tx.send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
                "surface": "web_wasm",
            })
            .to_string(),
        ))
        .await
        .unwrap();
        let wire_frame = recv_session_frame(&mut rx).await;
        assert_eq!(wire_frame["type"], "preflight_manifest");
        let wire_manifest = WorldPreflightManifest::from_canonical_json(
            &serde_json::to_string(&wire_frame["manifest"]).unwrap(),
            &PROVIDER_REGISTRY,
        )
        .unwrap();

        // EXACT byte-for-byte & digest-for-digest parity across HTTP and /id-world/1!
        assert_eq!(
            http_manifest.manifest_digest_hex(),
            wire_manifest.manifest_digest_hex()
        );
        assert_eq!(http_etag, wire_frame["etag"].as_str().unwrap());
        assert_eq!(http_res.body, wire_manifest.to_canonical_json().unwrap());

        // 3. RFC 9110 If-None-Match -> 304 Not Modified empty body
        let r_304 = http_request(
            addr,
            "GET",
            "/.well-known/id/world/lobby/preflight",
            &[("If-None-Match", &format!("W/{http_etag}"))],
            None,
        )
        .await;
        assert_eq!(r_304.status, 304);
        assert_eq!(r_304.body, "");

        // 4. Mutate world ceiling -> old ETag now returns 200 OK with NEW ETag matching /id-world/1!
        svc.world()
            .set_caps_ceiling(vec!["time.now".to_owned()])
            .await
            .unwrap();
        let r_new = http_request(
            addr,
            "GET",
            "/.well-known/id/world/lobby/preflight",
            &[("If-None-Match", &http_etag)],
            None,
        )
        .await;
        assert_eq!(r_new.status, 200);
        let new_etag = r_new.headers["etag"].clone();
        assert_ne!(new_etag, http_etag);

        tx.send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
                "surface": "web_wasm",
            })
            .to_string(),
        ))
        .await
        .unwrap();
        let wire_after = recv_session_frame(&mut rx).await;
        assert_eq!(new_etag, wire_after["etag"].as_str().unwrap());

        // 5. Nonexistent world with If-None-Match: * -> 404 (NEVER 304!) & invalid world -> 400
        let r_404 = http_request(
            addr,
            "GET",
            "/.well-known/id/world/no-such-world/preflight",
            &[("If-None-Match", "*")],
            None,
        )
        .await;
        assert_eq!(r_404.status, 404);

        let r_400 = http_request(
            addr,
            "GET",
            "/.well-known/id/world/BAD_WORLD/preflight",
            &[],
            None,
        )
        .await;
        assert_eq!(r_400.status, 400);

        // 6. Live POST /api/caps/preflight referencing live `world_id: "default"`
        let post_body = json!({
            "world_id": "lobby",
            "client_surface": "web_wasm",
        })
        .to_string();
        let r_post = http_request(
            addr,
            "POST",
            "/api/caps/preflight",
            &[("Content-Type", "application/json")],
            Some(&post_body),
        )
        .await;
        assert_eq!(r_post.status, 200, "{}", r_post.body);
        let post_json: serde_json::Value = serde_json::from_str(&r_post.body).unwrap();
        assert_eq!(post_json["verdict"], "start");

        server.abort();
    }
}
