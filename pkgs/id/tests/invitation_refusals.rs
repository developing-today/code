//! End-to-end refusal checks for signed-world invitations.
//!
//! Oracle: the packaged `id world join` process returns the stable refusal
//! for invalid server-side capabilities, prints no bearer invitation, emits
//! no snapshot, and creates no receipt. A valid one-use invitation succeeds
//! once and is refused on its second use.

use std::process::Output;

use ed25519_dalek::SigningKey;
use id_worlds::{
    program_bundle::{CapabilityReleaseInputs, ProgramSpec, export_with_capability_release},
    world::{WorldCore, WorldHandle, WorldLimits},
    world_hub::WorldHub,
    world_net::{WORLD_ALPN, WorldProtocol},
    world_session::WorldService,
};
use iroh::{
    Endpoint,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_blobs::store::mem::MemStore;
use tokio::process::Command;

const ADMIN_TOKEN: &str = "invitation-refusal-test-admin";
const REFUSAL: &str = "Invitation refused: it may name another world or be expired or revoked; check the invitation and ask the host for a fresh one.";

struct TestHost {
    endpoint: Endpoint,
    router: Router,
    addr: String,
    journal: WorldHandle,
}

impl TestHost {
    async fn start() -> Self {
        let publisher_key = SigningKey::from_bytes(&[7; 32]);
        let bundle = export_with_capability_release(
            include_bytes!("../examples/roc-counter/counter.wasm").to_vec(),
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
                requested: std::collections::BTreeSet::from(["chat.say".to_owned()]),
                optional: std::collections::BTreeSet::new(),
            },
            &publisher_key,
        )
        .unwrap();

        let world = WorldHandle::spawn(WorldCore::new("arena", WorldLimits::default()).unwrap());
        let journal = world.clone();
        let service = WorldService::new(world, Some(ADMIN_TOKEN.to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![publisher_key.verifying_key().to_bytes()]);
        service
            .install_bundle(Some(ADMIN_TOKEN), &bundle.to_bytes(), 1)
            .await
            .unwrap();

        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = endpoint.bound_sockets()[0].to_string();
        let router = Router::builder(endpoint.clone())
            .accept(
                WORLD_ALPN,
                WorldProtocol::new(WorldHub::single_named("arena", service)),
            )
            .spawn();
        Self {
            endpoint,
            router,
            addr,
            journal,
        }
    }

    async fn invite(&self, name: &str, expires: &str) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_id"))
            .args(["world", "invite"])
            .arg(self.endpoint.id().to_string())
            .args([
                "--admin-token",
                ADMIN_TOKEN,
                "--name",
                name,
                "--world",
                "arena",
                "--addr",
                &self.addr,
                "--no-relay",
                "--share",
                "--uses",
                "1",
                "--expires-in",
                expires,
            ])
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "invite command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .find(|line| line.starts_with("idworld:invite:v1:"))
            .unwrap()
            .to_owned()
    }

    async fn join(
        &self,
        invitation: &str,
        world: Option<&str>,
        receipt: &std::path::Path,
    ) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_id"));
        command
            .args(["world", "join", "--invitation", invitation])
            .args([
                "--addr",
                &self.addr,
                "--no-relay",
                "--command-mode",
                "--json",
            ])
            .arg("--receipt")
            .arg(receipt);
        if let Some(world) = world {
            command.args(["--world", world]);
        }
        command.output().await.unwrap()
    }

    async fn journal_cursor(&self, capability: &str) -> u64 {
        self.journal
            .events_after(
                id_worlds::world::JoinCapability::from_wire(capability.to_owned()),
                0,
            )
            .await
            .unwrap()
            .current_sequence
    }

    async fn stop(self) {
        let _ = self.router.shutdown().await;
        self.endpoint.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_app_invitation_refusals_are_non_oracular_and_write_no_receipt() {
    let host = TestHost::start().await;
    let receipts = tempfile::tempdir().unwrap();
    let audit_invitation = host.invite("journal-reader", "60s").await;
    let audit_capability = invitation_capability(&audit_invitation);

    let expiring = host.invite("expiring", "1s").await;
    let wrong_world_receipt = receipts.path().join("wrong-world.json");
    let before_wrong_world = host.journal_cursor(&audit_capability).await;
    let wrong_world = host
        .join(&expiring, Some("elsewhere"), &wrong_world_receipt)
        .await;
    assert!(!wrong_world.status.success());
    let wrong_world_text = String::from_utf8_lossy(&wrong_world.stderr);
    assert!(wrong_world_text.contains("invitation names world arena"));
    assert_no_bearer(&wrong_world, &expiring);
    assert!(!wrong_world_receipt.exists());
    assert_eq!(
        host.journal_cursor(&audit_capability).await,
        before_wrong_world,
        "wrong-world refusal must not write to the host journal"
    );

    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
    let expired_receipt = receipts.path().join("expired.json");
    let before_expired = host.journal_cursor(&audit_capability).await;
    let expired = host.join(&expiring, None, &expired_receipt).await;
    assert!(!expired.status.success());
    let expired_text = String::from_utf8_lossy(&expired.stderr);
    assert!(expired_text.contains(REFUSAL), "{expired_text}");
    assert_no_bearer(&expired, &expiring);
    assert!(!String::from_utf8_lossy(&expired.stdout).contains("snapshot"));
    assert!(!expired_receipt.exists());
    assert_eq!(
        host.journal_cursor(&audit_capability).await,
        before_expired,
        "expired invitation refusal must not write to the host journal"
    );

    let single_use = host.invite("single-use", "60s").await;
    let first_receipt = receipts.path().join("first-use.json");
    let first_use = host.join(&single_use, None, &first_receipt).await;
    assert!(
        first_use.status.success(),
        "valid invitation failed: {}",
        String::from_utf8_lossy(&first_use.stderr)
    );
    assert!(first_receipt.exists());
    let receipt_text = std::fs::read_to_string(&first_receipt).unwrap();
    assert!(!receipt_text.contains(&single_use));
    assert!(!receipt_text.contains(&invitation_capability(&single_use)));

    let consumed_receipt = receipts.path().join("consumed.json");
    let before_consumed = host.journal_cursor(&audit_capability).await;
    let consumed = host.join(&single_use, None, &consumed_receipt).await;
    assert!(!consumed.status.success());
    let consumed_text = String::from_utf8_lossy(&consumed.stderr);
    assert!(consumed_text.contains(REFUSAL), "{consumed_text}");
    assert_no_bearer(&consumed, &single_use);
    assert!(!String::from_utf8_lossy(&consumed.stdout).contains("snapshot"));
    assert!(!consumed_receipt.exists());
    assert_eq!(
        host.journal_cursor(&audit_capability).await,
        before_consumed,
        "consumed invitation refusal must not write to the host journal"
    );

    host.stop().await;
}

fn assert_no_bearer(output: &Output, invitation: &str) {
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!text.contains(invitation));
    assert!(!text.contains(&invitation_capability(invitation)));
}

fn invitation_capability(invitation: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    let encoded = invitation.strip_prefix("idworld:invite:v1:").unwrap();
    let payload = URL_SAFE_NO_PAD.decode(encoded).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&payload).unwrap();
    value["capability"].as_str().unwrap().to_owned()
}
