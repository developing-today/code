//! Release preflight oracles (#19253, #20452): the TUI's `info` query
//! against a real host over loopback iroh, verified by
//! [`release::verify_module_info`], then the join on the same stream.
//!
//! The oracle for "verified" is the host itself: a join bound to the
//! identity the preflight returns is admitted (a snapshot arrives),
//! and the signed bundle is built with the same exporter and trust
//! list the browser shell's preflight test uses
//! (`id-web` `signed_release_preflight_binds_join_to_manifest_not_only_module_bytes`).
//! Tampered replies are the module_info the host sent, edited one
//! field at a time, so each refusal is pinned to one check.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_tui_shell::frames::{self, ModuleIdentity};
use id_tui_shell::release::{self, ReleaseError};
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id_worlds::world_session::{WorldService, module_hash};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};

const COUNTER: &[u8] = include_bytes!("../../../examples/roc-counter/counter.wasm");
const TIMEOUT: Duration = Duration::from_secs(30);

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

async fn serve(service: WorldService) -> (Router, EndpointAddr) {
    let ep = endpoint().await;
    let router = Router::builder(ep.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service))
        .spawn();
    let addr = EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().iter().map(|socket| {
            let ip = if socket.ip().is_unspecified() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                socket.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
        }),
    );
    (router, addr)
}

/// How the test world's module is installed.
enum Install {
    Nothing,
    RawWasm,
    SignedRelease,
}

/// A live world installed as `install`, served on loopback, with a
/// guest capability.
async fn live_world(install: Install) -> (Router, EndpointAddr, String) {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let signer = SigningKey::from_bytes(&[42; 32]);
    let service = WorldService::new(world.clone(), Some("admin".to_owned()))
        .with_blob_store(MemStore::new().into())
        .with_module_trust_keys(vec![signer.verifying_key().to_bytes()]);
    match install {
        Install::Nothing => {}
        Install::RawWasm => {
            // No trust list applies to this service's raw installs in
            // the test; build one without it.
            let raw = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into());
            raw.install_wasm(Some("admin"), COUNTER.to_vec(), 7, &module_hash(COUNTER))
                .await
                .unwrap();
        }
        Install::SignedRelease => {
            let bundle = export_with_capability_release(
                COUNTER.to_vec(),
                ProgramSpec {
                    name: "counter",
                    version: 1,
                    licence: None,
                    description: None,
                    categories: &[],
                    http_fetch_sources: &[],
                    level: None,
                },
                CapabilityReleaseInputs {
                    requested: BTreeSet::from(["chat.say".to_owned()]),
                    optional: BTreeSet::new(),
                },
                &signer,
            )
            .unwrap();
            service
                .install_bundle(Some("admin"), &bundle.to_bytes(), 7)
                .await
                .unwrap();
        }
    }
    let (_, guest) = world.issue("tui", WorldScopes::GUEST).await.unwrap();
    let (router, addr) = serve(service).await;
    (router, addr, guest.expose().to_owned())
}

async fn next_frame(client: &mut WorldClient) -> Value {
    tokio::time::timeout(TIMEOUT, client.recv_json())
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for a host frame"))
        .unwrap()
        .expect("host closed the session")
}

/// Open a stream and ask for the world's module, as the binary does.
async fn query(addr: EndpointAddr, capability: &str) -> (Endpoint, WorldClient, Value) {
    let ep = endpoint().await;
    let mut client = WorldClient::connect(&ep, addr).await.unwrap();
    client
        .send_json(&frames::info(capability).unwrap())
        .await
        .unwrap();
    let reply = next_frame(&mut client).await;
    (ep, client, reply)
}

#[tokio::test]
async fn a_verified_release_binds_the_join_on_the_same_stream() {
    let (router, addr, capability) = live_world(Install::SignedRelease).await;
    let (_ep, mut client, reply) = query(addr, &capability).await;

    let release = release::verify_module_info(&reply)
        .unwrap()
        .expect("a signed release is active");
    let ticket = id::commands::world::TicketRelease {
        module_hash: release.identity.module_hash.clone(),
        release_identity: release.identity.release_identity.clone().unwrap(),
        publisher: release.publisher.clone(),
    };
    // Oracle: a signed host proof must match all four ticket expectations.
    assert_eq!(
        release::verify_ticket(&reply, "lobby", &ticket).as_ref(),
        Some(&release)
    );
    assert!(release::verify_ticket(&reply, "other-world", &ticket).is_none());
    for field in 0..3 {
        let mut changed = ticket.clone();
        match field {
            0 => changed.module_hash = "00".repeat(32),
            1 => changed.release_identity = "00".repeat(32),
            _ => changed.publisher = "00".repeat(32),
        }
        assert!(release::verify_ticket(&reply, "lobby", &changed).is_none());
    }
    let build = &reply["active_module_provenance"]["build"];
    assert_eq!(release.identity.module_hash, module_hash(COUNTER));
    assert_eq!(
        release.identity.release_identity.as_deref(),
        Some(release_manifest_identity(build["release_manifest"].as_str().unwrap()).as_str()),
        "the release identity is the signed manifest's identity"
    );
    assert_eq!(
        release.publisher,
        hex(&SigningKey::from_bytes(&[42; 32]).verifying_key().to_bytes())
    );

    // The host is the oracle: it admits a join bound to exactly this
    // release, after the query, on the same stream.
    client
        .send_json(&frames::join_verified(&capability, None, None, &release.identity).unwrap())
        .await
        .unwrap();
    let snapshot = next_frame(&mut client).await;
    assert_eq!(snapshot["type"], "snapshot", "{snapshot}");

    let _ = router;
}

#[tokio::test]
async fn a_release_identity_the_host_does_not_run_is_refused_at_join() {
    let (router, addr, capability) = live_world(Install::SignedRelease).await;
    let (_ep, mut client, reply) = query(addr, &capability).await;
    let release = release::verify_module_info(&reply).unwrap().unwrap();
    let stale = ModuleIdentity {
        module_hash: release.identity.module_hash,
        release_identity: Some("00".repeat(32)),
    };
    client
        .send_json(&frames::join_verified(&capability, None, None, &stale).unwrap())
        .await
        .unwrap();
    let refusal = next_frame(&mut client).await;
    assert_eq!(refusal["type"], "error", "{refusal}");

    let _ = router;
}

#[tokio::test]
async fn edited_proofs_are_refused_before_any_join() {
    let (router, addr, capability) = live_world(Install::SignedRelease).await;
    let (_ep, _client, reply) = query(addr, &capability).await;
    assert!(release::verify_module_info(&reply).is_ok());

    let unverified = |edit: &dyn Fn(&mut Value)| {
        let mut edited = reply.clone();
        edit(&mut edited);
        match release::verify_module_info(&edited) {
            Err(ReleaseError::Unverified(_)) => {}
            other => panic!("expected an unverified release, got {other:?}"),
        }
    };
    // The publisher was admitted without a verified signature.
    unverified(&|frame| {
        frame["active_module_provenance"]["build"]["publisher_trust"]["basis"] =
            json!("no_trust_list");
    });
    // The host recorded no trust decision at all.
    unverified(&|frame| {
        frame["active_module_provenance"]["build"]
            .as_object_mut()
            .unwrap()
            .remove("publisher_trust");
    });
    // The signed manifest no longer matches its signatures.
    unverified(&|frame| {
        let build = &mut frame["active_module_provenance"]["build"];
        let manifest = build["release_manifest"]
            .as_str()
            .unwrap()
            .replace("counter", "cOunter");
        build["release_manifest"] = json!(manifest);
    });
    // The release proof signature is missing.
    unverified(&|frame| {
        frame["active_module_provenance"]["build"]
            .as_object_mut()
            .unwrap()
            .remove("release_proof_signature");
    });
    // The host claims to run a different module than the release names.
    unverified(&|frame| {
        frame["active_module_hash"] = json!(module_hash(b"another module"));
    });
    // The publisher the host trusted is not the release's author.
    unverified(&|frame| {
        frame["active_module_provenance"]["build"]["publisher_trust"]["publisher"] =
            json!("11".repeat(32));
    });
    // Not a bundle at all.
    unverified(&|frame| {
        frame["active_module_provenance"] = json!({"origin": "artifact"});
    });

    let _ = router;
}

#[tokio::test]
async fn a_raw_module_is_refused_and_an_empty_world_needs_no_identity() {
    let (router, addr, capability) = live_world(Install::RawWasm).await;
    let (_ep, _client, reply) = query(addr, &capability).await;
    assert_eq!(reply["active_module_hash"], json!(module_hash(COUNTER)));
    assert!(matches!(
        release::verify_module_info(&reply),
        Err(ReleaseError::Unverified(_))
    ));
    drop(router);

    let (router, addr, capability) = live_world(Install::Nothing).await;
    let (_ep, mut client, reply) = query(addr, &capability).await;
    assert_eq!(release::verify_module_info(&reply), Ok(None));
    client
        .send_json(&frames::join(&capability, None, None).unwrap())
        .await
        .unwrap();
    let snapshot = next_frame(&mut client).await;
    assert_eq!(snapshot["type"], "snapshot", "{snapshot}");

    let _ = router;
}

#[test]
fn a_refused_or_malformed_reply_is_a_reply_error() {
    for frame in [
        json!({"type": "error", "message": "join denied"}),
        json!({"type": "snapshot"}),
        json!({"type": "module_info", "active_module_hash": 7}),
    ] {
        assert!(
            matches!(
                release::verify_module_info(&frame),
                Err(ReleaseError::Reply(_))
            ),
            "{frame}"
        );
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
