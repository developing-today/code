//! Property-based and boundary tests for `world_session::preflight`
//! (`IDEA-0535`, `IDEA-0536`, `IDEA-0579`).
//!
//! Run `052814` (`Refs #20785`). Produced statically without a local Rust
//! toolchain (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Duration;

use id_caps::session_synth::{
    BuiltinSurface, SessionSynthRequest, WorldPreflightManifest, ct_eq_32,
    default_surface_identity, hex_decode_32, synthesize_session_caps, verify_synthesis_symmetry,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_hub::{DEFAULT_WORLD_NAME, WorldHub};
use id_worlds::world_session::{Inbound, SessionConfig, SessionIo, WorldService, run_session_with};
use proptest::prelude::*;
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

fn new_service() -> WorldService {
    WorldService::new(
        WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap()),
        Some("admin-secret".to_owned()),
    )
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

fn synth_for_surface(
    manifest: &WorldPreflightManifest,
    surface: BuiltinSurface,
) -> id_caps::session_synth::SessionSynthOutcome {
    let decl = surface.declaration(default_surface_identity(surface), 1, 0);
    let denied = BTreeSet::new();
    synthesize_session_caps(&SessionSynthRequest {
        manifest,
        client_platform: &decl,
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
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Canonical JSON round-trip preserves `manifest_digest_hex`, `etag`, and
    /// never leaks a `"seed"` field across arbitrary valid world identifiers.
    #[test]
    fn prop_preflight_manifest_roundtrip_and_digest_parity(
        world_id in "[a-z][a-z0-9_-]{0,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let svc = new_service();
            let direct = svc.preflight_manifest(&world_id).await.unwrap();
            let canonical = direct.to_canonical_json().unwrap();
            prop_assert!(
                !canonical.contains("\"seed\""),
                "canonical preflight manifest must not leak any seed key"
            );

            let parsed =
                WorldPreflightManifest::from_canonical_json(&canonical, &PROVIDER_REGISTRY)
                    .unwrap();
            prop_assert_eq!(parsed.manifest_digest_hex(), direct.manifest_digest_hex());
            prop_assert_eq!(parsed.etag(), direct.etag());
            Ok(())
        })?;
    }

    /// Synthesizing session caps from the direct manifest vs. its canonical
    /// JSON round-trip is symmetric and yields identical 32-byte agreement
    /// digests under constant-time comparison.
    #[test]
    fn prop_synthesis_symmetry_and_ct_eq_across_surfaces(
        world_id in "[a-z][a-z0-9_-]{0,20}",
        use_cli in any::<bool>(),
    ) {
        let surface = if use_cli {
            BuiltinSurface::CliTerminal
        } else {
            BuiltinSurface::WorldSession
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let svc = new_service();
            let direct = svc.preflight_manifest(&world_id).await.unwrap();
            let canonical = direct.to_canonical_json().unwrap();
            let parsed =
                WorldPreflightManifest::from_canonical_json(&canonical, &PROVIDER_REGISTRY)
                    .unwrap();

            let direct_outcome = synth_for_surface(&direct, surface);
            let parsed_outcome = synth_for_surface(&parsed, surface);
            verify_synthesis_symmetry(&direct_outcome, &parsed_outcome).unwrap();

            if let (Some(a), Some(b)) = (&direct_outcome.agreement, &parsed_outcome.agreement) {
                let hex_a = a.agreement_hash_hex();
                let decoded = hex_decode_32(&hex_a, "expected_agreement_digest").unwrap();
                prop_assert!(ct_eq_32(&decoded, &b.agreement_hash));
            }
            Ok(())
        })?;
    }

    /// `hex_decode_32` fails closed on arbitrary strings that are not 64 ASCII
    /// hex digits, matching `verify_join_agreement` input validation.
    #[test]
    fn prop_hex_decode_32_rejects_malformed_agreement_digests(
        raw in "[\\x20-\\x7e]{0,80}",
    ) {
        let is_valid_hex64 = raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit());
        let res = hex_decode_32(&raw, "expected_agreement_digest");
        prop_assert_eq!(res.is_ok(), is_valid_hex64);
    }
}

#[tokio::test]
async fn boundary_preflight_query_unknown_surface_and_default_surface_parity() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();
    let direct = svc.preflight_manifest(DEFAULT_WORLD_NAME).await.unwrap();

    // Unknown surface fails closed with an error frame.
    let (tx_bad, mut rx_bad) = spawn_session(svc.clone());
    tx_bad
        .send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
                "surface": "no_such_surface",
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let err_reply = recv_frame(&mut rx_bad).await;
    assert_eq!(err_reply["type"], "error");
    assert_eq!(err_reply["message"], "unknown preflight surface");

    // Omitted surface defaults to WorldSession and matches direct manifest.
    let (tx_ok, mut rx_ok) = spawn_session(svc);
    tx_ok
        .send(Inbound::Text(
            json!({
                "type": "preflight_query",
                "capability": cap,
            })
            .to_string(),
        ))
        .await
        .unwrap();
    let ok_reply = recv_frame(&mut rx_ok).await;
    assert_eq!(ok_reply["type"], "preflight_manifest");
    assert_eq!(ok_reply["manifest_digest"], direct.manifest_digest_hex());
    assert_eq!(ok_reply["etag"], direct.etag());
}

#[tokio::test]
async fn boundary_join_mismatched_agreement_digest_fails_closed() {
    let svc = new_service();
    let (_, guest) = svc.world().issue("ada", WorldScopes::GUEST).await.unwrap();
    let cap = guest.expose().to_owned();

    let (tx, mut rx) = spawn_session(svc);
    tx.send(Inbound::Text(
        json!({
            "type": "join",
            "capability": cap,
            "expected_agreement_digest": "0".repeat(64),
            "preflight_surface": "world_session",
        })
        .to_string(),
    ))
    .await
    .unwrap();

    let reply = recv_frame(&mut rx).await;
    assert_eq!(reply["type"], "error");
    assert_eq!(reply["message"], "agreement digest mismatch");
}
