//! Signed-world CLI invitation refusal tests.
//!
//! Oracle: `cmd_world` returns the same refusal for expired and consumed
//! capabilities, admits no client, leaves the host event cursor unchanged,
//! creates no receipt, and never includes the invitation bearer in an error.

use std::{collections::BTreeSet, net::SocketAddr, time::Duration};

use ed25519_dalek::SigningKey;
use id_worlds::{
    program_bundle::{CapabilityReleaseInputs, ProgramSpec, export_with_capability_release},
    world::{JoinCapability, WorldCore, WorldHandle, WorldLimits},
    world_hub::WorldHub,
    world_net::{WORLD_ALPN, WorldClient, WorldProtocol},
    world_session::WorldService,
};
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_blobs::store::mem::MemStore;
use tempfile::TempDir;

use crate::cli::{WorldCommand, WorldJoinArgs, WorldVia};

use super::{cmd_world, invitation, join};

const ADMIN_TOKEN: &str = "invitation-refusal-test-admin";
const REFUSAL: &str = "Invitation refused: it may name another world or be expired or revoked; check the invitation and ask the host for a fresh one.";

struct TestHost {
    endpoint: Endpoint,
    router: Router,
    address: EndpointAddr,
    addr: SocketAddr,
    journal: WorldHandle,
    module: Option<join::JoinModule>,
}

impl TestHost {
    async fn start() -> Self {
        Self::start_with_signed_release(true).await
    }

    async fn start_with_signed_release(signed: bool) -> Self {
        let publisher_key = SigningKey::from_bytes(&[7; 32]);
        let bundle = export_with_capability_release(
            include_bytes!("../../../../../examples/roc-counter/counter.wasm").to_vec(),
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
            &publisher_key,
        )
        .unwrap();
        let world = WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap());
        let journal = world.clone();
        let service = WorldService::new(world, Some(ADMIN_TOKEN.to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![publisher_key.verifying_key().to_bytes()]);
        if signed {
            service
                .install_bundle(Some(ADMIN_TOKEN), &bundle.to_bytes(), 1)
                .await
                .unwrap();
        }

        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let addr = endpoint.bound_sockets()[0];
        let address = EndpointAddr::from_parts(endpoint.id(), [TransportAddr::Ip(addr)]);
        let router = Router::builder(endpoint.clone())
            .accept(
                WORLD_ALPN,
                WorldProtocol::new(WorldHub::single_named("arena", service)),
            )
            .spawn();
        let mut host = Self {
            endpoint,
            router,
            address,
            addr,
            journal,
            module: None,
        };
        if signed {
            let metadata_reader = host.issue_raw("release-reader", 300, None).await;
            let (metadata_endpoint, mut metadata_client) = host.connect().await;
            host.module = Some(
                join::verified_module(&mut metadata_client, &metadata_reader)
                    .await
                    .unwrap()
                    .unwrap(),
            );
            metadata_client.close();
            metadata_endpoint.close().await;
        }
        host
    }

    async fn connect(&self) -> (Endpoint, WorldClient) {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut client = WorldClient::connect(&endpoint, self.address.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        (endpoint, client)
    }

    async fn issue_raw(&self, name: &str, expires_secs: u64, uses: Option<u32>) -> String {
        let (endpoint, mut client) = self.connect().await;
        let capability = client
            .invite_with_role(ADMIN_TOKEN, name, Some(expires_secs), uses, None)
            .await
            .unwrap();
        client.close();
        endpoint.close().await;
        capability
    }

    async fn issue(&self, name: &str, expires_secs: u64, uses: Option<u32>) -> (String, String) {
        let capability = self.issue_raw(name, expires_secs, uses).await;
        let module = self.module.as_ref().unwrap();
        let invitation = invitation::WorldInvitation::new(
            self.endpoint.id().to_string(),
            "arena".to_owned(),
            capability.clone(),
            module.module_hash.clone(),
            module.release_identity.clone().unwrap(),
            module.publisher.clone().unwrap(),
        )
        .unwrap()
        .encode()
        .unwrap();
        (capability, invitation)
    }

    async fn cursor(&self, capability: &str) -> u64 {
        self.journal
            .events_after(JoinCapability::from_wire(capability.to_owned()), 0)
            .await
            .unwrap()
            .current_sequence
    }

    async fn consume(&self, capability: &str) {
        let (endpoint, mut client) = self.connect().await;
        let module = self.module.as_ref().unwrap();
        client
            .send_json(&join::join_frame(capability, None, Some(module)))
            .await
            .unwrap();
        let snapshot = client.recv_json().await.unwrap().unwrap();
        assert_eq!(snapshot["type"], "snapshot");
        client
            .send_json(&serde_json::json!({"type":"chat","text":"one use"}))
            .await
            .unwrap();
        loop {
            let frame = client.recv_json().await.unwrap().unwrap();
            if frame["type"] == "event" && frame["event"]["kind"]["kind"] == "chat" {
                break;
            }
        }
        client.close();
        endpoint.close().await;
    }

    async fn stop(self) {
        let _ = self.router.shutdown().await;
        self.endpoint.close().await;
    }
}

fn join_args(
    invitation: String,
    receipt: &std::path::Path,
    world: Option<&str>,
    addr: SocketAddr,
) -> WorldJoinArgs {
    WorldJoinArgs {
        node: None,
        capability: None,
        invitation: Some(invitation),
        receipt: Some(receipt.to_path_buf()),
        after: None,
        command_mode: true,
        json: true,
        via: WorldVia::Iroh,
        ssh_host_key: None,
        world: world.map(str::to_owned),
        addrs: vec![addr],
        no_relay: true,
        module_hash: None,
        release_identity: None,
    }
}

/// Build the same world-join arguments from the public one-ticket surface.
fn ticket_join_args(
    invitation: String,
    receipt: &std::path::Path,
    addr: SocketAddr,
) -> WorldJoinArgs {
    crate::cli::JoinTicketArgs {
        ticket: invitation,
        addrs: vec![addr],
        no_relay: true,
        after: None,
        receipt: Some(receipt.to_path_buf()),
        command_mode: true,
        json: true,
    }
    .into_world_join()
}

async fn rejected_join(
    case: &str,
    addr: SocketAddr,
    invitation: String,
    receipt: &std::path::Path,
    world: Option<&str>,
) -> String {
    let result = tokio::time::timeout(
        Duration::from_secs(20),
        cmd_world(WorldCommand::Join(join_args(
            invitation, receipt, world, addr,
        ))),
    )
    .await
    .unwrap_or_else(|_| panic!("{case} invitation refusal did not return promptly"));
    let Err(error) = result else {
        panic!("{case} invitation was unexpectedly accepted");
    };
    error.to_string()
}

#[tokio::test]
async fn signed_app_refuses_wrong_world_expired_and_consumed_invitations() {
    let host = TestHost::start().await;
    let receipts = TempDir::new().unwrap();
    let audit = host.issue("journal-reader", 300, None).await.0;

    let (expiring, wrong_world_invitation) = host.issue("expiring", 1, Some(1)).await;
    let wrong_world_receipt = receipts.path().join("wrong-world.json");
    let before_wrong_world = host.cursor(&audit).await;
    let wrong_world = rejected_join(
        "wrong-world",
        host.addr,
        wrong_world_invitation.clone(),
        &wrong_world_receipt,
        Some("elsewhere"),
    )
    .await;
    assert!(wrong_world.contains("invitation names world arena"));
    assert!(!wrong_world.contains(&wrong_world_invitation));
    assert!(!wrong_world.contains(&expiring));
    assert!(!wrong_world_receipt.exists());
    assert_eq!(host.cursor(&audit).await, before_wrong_world);

    tokio::time::sleep(Duration::from_millis(2_500)).await;
    let expired_receipt = receipts.path().join("expired.json");
    let before_expired = host.cursor(&audit).await;
    let expired = rejected_join(
        "expired",
        host.addr,
        wrong_world_invitation.clone(),
        &expired_receipt,
        None,
    )
    .await;
    assert!(expired.contains(REFUSAL), "{expired}");
    assert!(!expired.contains(&wrong_world_invitation));
    assert!(!expired.contains(&expiring));
    assert!(!expired_receipt.exists());
    assert_eq!(host.cursor(&audit).await, before_expired);

    let (consumed_capability, consumed_invitation) = host.issue("single-use", 60, Some(1)).await;
    host.consume(&consumed_capability).await;
    let consumed_receipt = receipts.path().join("consumed.json");
    let before_consumed = host.cursor(&audit).await;
    let consumed = rejected_join(
        "consumed",
        host.addr,
        consumed_invitation.clone(),
        &consumed_receipt,
        None,
    )
    .await;
    assert!(consumed.contains(REFUSAL), "{consumed}");
    assert!(!consumed.contains(&consumed_invitation));
    assert!(!consumed.contains(&consumed_capability));
    assert!(!consumed_receipt.exists());
    assert_eq!(host.cursor(&audit).await, before_consumed);

    host.stop().await;
}

/// Oracle: the public share adapter reaches signed-release minting and the
/// existing private/create-only QR writer, while a host without a signed
/// release returns an error without producing a QR or raw-capability fallback.
#[tokio::test]
async fn top_level_share_requires_signed_release_and_keeps_private_qr() {
    let directory = TempDir::new().unwrap();
    for signed in [false, true] {
        let host = TestHost::start_with_signed_release(signed).await;
        let path = directory.path().join(format!("share-{signed}.svg"));
        let make_args = || {
            crate::cli::ShareTicketArgs {
                node: host.endpoint.id().to_string(),
                admin_token: ADMIN_TOKEN.to_owned(),
                name: "share-friend".to_owned(),
                world: "arena".to_owned(),
                role: None,
                expires_in: None,
                // Keep one verifier read available after `verified_module`
                // checks the capability, then exercise the shared issuance path.
                uses: if signed { Some(2) } else { None },
                addrs: vec![host.addr],
                no_relay: true,
                qr_svg: Some(path.clone()),
            }
            .into_world_invite()
        };
        let result = tokio::time::timeout(
            Duration::from_secs(20),
            cmd_world(WorldCommand::Invite(make_args())),
        )
        .await
        .expect("share issuance did not return promptly");
        if signed {
            result.expect("a trusted signed release must support share issuance");
            let svg = std::fs::read_to_string(&path).unwrap();
            assert!(svg.contains("<svg"));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            let second = tokio::time::timeout(
                Duration::from_secs(20),
                cmd_world(WorldCommand::Invite(make_args())),
            )
            .await
            .expect("repeat share issuance did not return promptly");
            assert!(second.is_err(), "share must not overwrite an existing QR");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), svg);
        } else {
            let error = result.expect_err("share cannot fall back to a raw capability");
            assert!(
                error.to_string().contains("ask the host which module")
                    || error
                        .to_string()
                        .contains("requires an active signed release"),
                "unsigned-release share should fail in the existing verification path: {error}"
            );
            assert!(!error.to_string().contains(ADMIN_TOKEN));
            assert!(!path.exists());
        }
        host.stop().await;
    }
}

#[tokio::test]
async fn top_level_join_ticket_delegates_to_the_same_refusal() {
    let host = TestHost::start().await;
    let (capability, invitation) = host.issue("single-use", 60, Some(1)).await;
    host.consume(&capability).await;
    let receipts = TempDir::new().unwrap();
    let receipt = receipts.path().join("top-level.json");
    let args = ticket_join_args(invitation.clone(), &receipt, host.addr);
    let result = tokio::time::timeout(Duration::from_secs(20), cmd_world(WorldCommand::Join(args)))
        .await
        .expect("top-level ticket refusal did not return promptly");
    let error = result.expect_err("a consumed ticket must be refused");
    assert!(error.to_string().contains(REFUSAL), "{error}");
    assert!(!error.to_string().contains(&invitation));
    assert!(!error.to_string().contains(&capability));
    assert!(!receipt.exists());
    host.stop().await;
}
