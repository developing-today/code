//! Tests for `/id-world/1` query-phase pre-flight negotiation, `Snapshot`
//! agreement digest echo, suffix-replay mismatch refusal, and legacy wire
//! byte parity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Duration;

use id_caps::session_synth::{
    BuiltinSurface, SessionSynthRequest, WorldPreflightManifest, default_surface_identity,
    synthesize_session_caps, verify_synthesis_symmetry,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes};
use crate::world_hub::WorldHub;
use crate::world_session::{Inbound, SessionConfig, SessionIo, WorldService, run_session_with};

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

fn spawn_session(service: WorldService) -> (mpsc::Sender<Inbound>, mpsc::Receiver<String>) {
    let hub = WorldHub::single(service);
    let (to_server, inbound) = mpsc::channel(16);
    let (outbound, from_server) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut io = ChannelIo { inbound, outbound };
        run_session_with(&hub, &mut io, SessionConfig::default()).await;
    });
    (to_server, from_server)
}

async fn recv_frame(rx: &mut mpsc::Receiver<String>) -> Value {
    let text = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for frame")
        .expect("server closed stream unexpectedly");
    serde_json::from_str(&text).expect("valid JSON frame")
}

fn new_service() -> WorldService {
    WorldService::new(
        WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap()),
        Some("admin-secret".to_owned()),
    )
}

#[tokio::test]
async fn preflight_query_stays_in_query_phase_and_join_confirms_agreement_digest() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    // Direct service manifest matches wire preflight_manifest digest & canonical JSON!
    let direct_manifest = svc
        .preflight_manifest(crate::world_hub::DEFAULT_WORLD_NAME)
        .await
        .unwrap();

    let (tx, mut rx) = spawn_session(svc.clone());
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

    let reply = recv_frame(&mut rx).await;
    assert_eq!(reply["type"], "preflight_manifest");
    assert_eq!(
        reply["manifest_digest"],
        direct_manifest.manifest_digest_hex()
    );
    assert_eq!(reply["etag"], direct_manifest.etag());
    assert!(
        !serde_json::to_string(&reply).unwrap().contains("\"seed\""),
        "preflight_manifest must not leak any seed key"
    );
    let parity_card = reply["parity_card"]
        .as_str()
        .expect("preflight_manifest must include non-empty parity_card");
    assert!(
        !parity_card.trim().is_empty(),
        "parity_card must be non-empty"
    );
    assert!(
        parity_card.contains("[cli_terminal]")
            && parity_card.contains(&format!("world {}", crate::world_hub::DEFAULT_WORLD_NAME)),
        "unexpected parity_card content: {parity_card}"
    );

    let wire_manifest_str = serde_json::to_string(&reply["manifest"]).unwrap();
    let parsed_manifest =
        WorldPreflightManifest::from_canonical_json(&wire_manifest_str, &PROVIDER_REGISTRY)
            .unwrap();
    assert_eq!(
        parsed_manifest.manifest_digest_hex(),
        direct_manifest.manifest_digest_hex()
    );

    // Client independently synthesizes the exact same agreement digest!
    let cli_decl = BuiltinSurface::CliTerminal.declaration(
        default_surface_identity(BuiltinSurface::CliTerminal),
        1,
        0,
    );
    let denied = BTreeSet::new();
    let client_synth = synthesize_session_caps(&SessionSynthRequest {
        manifest: &parsed_manifest,
        client_platform: &cli_decl,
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
    let server_synth = synthesize_session_caps(&SessionSynthRequest {
        manifest: &direct_manifest,
        client_platform: &cli_decl,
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
    verify_synthesis_symmetry(&server_synth, &client_synth).unwrap();

    let expected_digest = client_synth.agreement.unwrap().agreement_hash_hex();
    assert_eq!(reply["agreement_digest"], expected_digest);

    // Immediately join on the SAME open stream confirming expected_agreement_digest!
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": expected_digest,
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();

    let snap = recv_frame(&mut rx).await;
    assert_eq!(snap["type"], "snapshot");
    assert_eq!(snap["agreement_digest"], expected_digest);
}

#[tokio::test]
async fn legacy_join_omits_agreement_digest_from_snapshot_for_byte_parity() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    let (tx, mut rx) = spawn_session(svc);
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
        })
        .to_string(),
    ))
    .await
    .unwrap();

    let snap = recv_frame(&mut rx).await;
    assert_eq!(snap["type"], "snapshot");
    assert!(
        snap.get("agreement_digest").is_none(),
        "legacy snapshot must omit agreement_digest: {snap}"
    );
}

#[tokio::test]
async fn join_with_mismatched_agreement_digest_fails_closed_even_on_suffix_replay() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    // Commit one chat event so suffix replay (`after: Some(0)`) would take the
    // non-snapshot event-replay branch if agreement verification happened too late!
    svc.world()
        .chat(guest.clone(), "hello".to_owned())
        .await
        .unwrap();

    let wrong_digest = "ff".repeat(32);
    let (tx, mut rx) = spawn_session(svc);
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "after": 0,
            "expected_agreement_digest": wrong_digest,
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();

    let frame = recv_frame(&mut rx).await;
    assert_eq!(frame["type"], "error");
    assert!(
        frame["message"]
            .as_str()
            .unwrap_or_default()
            .contains("agreement digest mismatch"),
        "expected agreement digest mismatch error, got {frame}"
    );
}

#[tokio::test]
async fn preflight_query_refuses_unauthorized_and_unknown_surface_and_tracks_ceiling_change() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    // Unauthorized capability fails closed
    let (tx, mut rx) = spawn_session(svc.clone());
    tx.send(Inbound::Text(
        json!({ "type": "preflight_query", "capability": "bogus" }).to_string(),
    ))
    .await
    .unwrap();
    let err = recv_frame(&mut rx).await;
    assert_eq!(err["type"], "error");

    // Unknown surface fails closed
    let (tx, mut rx) = spawn_session(svc.clone());
    tx.send(Inbound::Text(
        json!({ "type": "preflight_query", "capability": cap, "surface": "nonexistent" })
            .to_string(),
    ))
    .await
    .unwrap();
    let err = recv_frame(&mut rx).await;
    assert_eq!(err["type"], "error");
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("unknown preflight surface")
    );

    // Mutating ceiling dynamically updates manifest_digest & ETag
    let before = svc.preflight_manifest("default").await.unwrap();
    svc.world()
        .set_caps_ceiling(vec!["time.now".to_owned()])
        .await
        .unwrap();
    let after = svc.preflight_manifest("default").await.unwrap();
    assert_ne!(before.manifest_digest_hex(), after.manifest_digest_hex());
    assert_ne!(before.etag(), after.etag());
}

struct CapRequestingProgram(&'static str);

impl WorldProgram for CapRequestingProgram {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(
            json!({
                "v": 1,
                "requests": [{ "id": "req-1", "cap": self.0, "args": {} }],
            })
            .to_string(),
        ))
    }
}

#[tokio::test]
async fn m_ws_11_14_join_rejects_malformed_digest_and_unknown_or_control_surface() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    // Fetch genuine default (world_session) agreement_digest so M-WS-14 fallback would succeed
    let (tx_q, mut rx_q) = spawn_session(svc.clone());
    tx_q.send(Inbound::Text(
        json!({ "type": "preflight_query", "capability": cap }).to_string(),
    ))
    .await
    .unwrap();
    let q_reply = recv_frame(&mut rx_q).await;
    assert_eq!(q_reply["type"], "preflight_manifest");
    let valid_ws_digest = q_reply["agreement_digest"].as_str().unwrap().to_owned();

    // M-WS-11: malformed non-64-hex expected_agreement_digest rejected fail-closed
    for bad_digest in ["not-hex".to_owned(), "ab".repeat(31), "zz".repeat(32)] {
        let (tx, mut rx) = spawn_session(svc.clone());
        tx.send(Inbound::Text(
            json!({
                "type": "join",
                "capability": cap,
                "expected_agreement_digest": bad_digest,
            })
            .to_string(),
        ))
        .await
        .unwrap();
        let frame = recv_frame(&mut rx).await;
        assert_eq!(frame["type"], "error", "expected error for {bad_digest}");
        assert!(
            frame["message"]
                .as_str()
                .unwrap_or_default()
                .contains("invalid expected_agreement_digest"),
            "unexpected error for {bad_digest}: {frame}"
        );
    }

    // M-WS-14: unknown or control-character preflight_surface paired with real world_session digest fails closed
    for bad_surface in ["unknown-surface", "cli_terminal\x1b[31m", "world_session\n"] {
        let (tx, mut rx) = spawn_session(svc.clone());
        tx.send(Inbound::Text(
            json!({
                "type": "join",
                "capability": cap,
                "expected_agreement_digest": valid_ws_digest,
                "preflight_surface": bad_surface,
            })
            .to_string(),
        ))
        .await
        .unwrap();
        let frame = recv_frame(&mut rx).await;
        assert_eq!(
            frame["type"], "error",
            "expected error for surface {bad_surface:?}"
        );
        assert!(
            frame["message"]
                .as_str()
                .unwrap_or_default()
                .contains("unknown preflight surface"),
            "unexpected error for surface {bad_surface:?}: {frame}"
        );
    }
}

#[tokio::test]
async fn m_ws_12_live_program_requested_caps_reflected_in_manifest_and_pure_surface_refused() {
    let svc = WorldService::new(
        WorldHandle::spawn_with_program(
            WorldCore::new("arena", WorldLimits::default()).unwrap(),
            Box::new(CapRequestingProgram("chat.history")),
        ),
        Some("admin-secret".to_owned()),
    );
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    let manifest = svc.preflight_manifest("default").await.unwrap();
    assert!(
        manifest
            .summary
            .required_caps
            .iter()
            .any(|c| c == "chat.history"),
        "manifest missing program-requested chat.history: {:?}",
        manifest.summary.required_caps
    );
    assert_eq!(manifest.purity_level, PurityLevel::L4GraphContained);

    // cli_terminal offers chat.history -> PreflightQuery yields agreement_digest & Join succeeds
    let (tx_cli, mut rx_cli) = spawn_session(svc.clone());
    tx_cli
        .send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
                "surface": "cli_terminal",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let cli_reply = recv_frame(&mut rx_cli).await;
    assert_eq!(cli_reply["type"], "preflight_manifest");
    let cli_ag = cli_reply["agreement_digest"].as_str().unwrap().to_owned();
    assert_ne!(cli_reply["parity_card"].as_str().unwrap().trim(), "");

    tx_cli
        .send(Inbound::Text(
            json!({
                "type": "join",
                "capability": cap,
                "expected_agreement_digest": cli_ag,
                "preflight_surface": "cli_terminal",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let snap = recv_frame(&mut rx_cli).await;
    assert_eq!(snap["type"], "snapshot");
    assert_eq!(snap["agreement_digest"], cli_ag);

    // Pure gemini surface does NOT offer chat.history -> agreement_digest omitted & Join refused
    let (tx_gem, mut rx_gem) = spawn_session(svc.clone());
    tx_gem
        .send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
                "surface": "gemini",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let gem_reply = recv_frame(&mut rx_gem).await;
    assert_eq!(gem_reply["type"], "preflight_manifest");
    assert!(
        gem_reply.get("agreement_digest").is_none() || gem_reply["agreement_digest"].is_null(),
        "pure gemini surface must not synthesize agreement_digest for chat.history: {gem_reply}"
    );
    assert_ne!(gem_reply["parity_card"].as_str().unwrap().trim(), "");

    tx_gem
        .send(Inbound::Text(
            json!({
                "type": "join",
                "capability": cap,
                "expected_agreement_digest": cli_ag,
                "preflight_surface": "gemini",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let refused = recv_frame(&mut rx_gem).await;
    assert_eq!(refused["type"], "error");
    assert!(
        refused["message"]
            .as_str()
            .unwrap_or_default()
            .contains("preflight capability refusal"),
        "expected preflight capability refusal on gemini, got {refused}"
    );
}

#[tokio::test]
async fn bug_1_live_caps_ceiling_mutation_invalidates_stale_agreement_digest_on_same_stream() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    let (tx, mut rx) = spawn_session(svc.clone());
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
    let reply = recv_frame(&mut rx).await;
    assert_eq!(reply["type"], "preflight_manifest");
    let stale_digest = reply["agreement_digest"].as_str().unwrap().to_owned();

    // Mutate live host caps_ceiling on the same world while stream stays in Query phase
    svc.world()
        .set_caps_ceiling(vec!["time.now".to_owned()])
        .await
        .unwrap();

    // Join using stale expected_agreement_digest on the same stream MUST fail closed
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": stale_digest,
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let err = recv_frame(&mut rx).await;
    assert_eq!(
        err["type"], "error",
        "stale digest unexpectedly joined: {err}"
    );
    assert!(
        err["message"]
            .as_str()
            .unwrap_or_default()
            .contains("agreement digest mismatch"),
        "expected agreement digest mismatch after ceiling mutation, got {err}"
    );

    // Fresh preflight_query on a new stream produces a distinct agreement_digest that joins cleanly
    let (tx2, mut rx2) = spawn_session(svc);
    tx2.send(Inbound::Text(
        json!({
            "type": "preflight_query",
            "capability": cap,
            "surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let reply2 = recv_frame(&mut rx2).await;
    let new_digest = reply2["agreement_digest"].as_str().unwrap().to_owned();
    assert_ne!(new_digest, stale_digest);

    tx2.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": new_digest,
            "preflight_surface": "cli_terminal",
        })
        .to_string(),
    ))
    .await
    .unwrap();
    let snap = recv_frame(&mut rx2).await;
    assert_eq!(snap["type"], "snapshot");
    assert_eq!(snap["agreement_digest"], new_digest);
}
