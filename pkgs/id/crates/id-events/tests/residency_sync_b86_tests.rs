#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_core::residency::{
    Decision, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_sync::SyncResidency;

const NOW: u64 = 1_000_000;

struct TestVerifier {
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn ev(resource: &str, plane: Plane, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-1"),
        signature: vec![1],
    }
}

fn scoped_policy() -> Scope {
    let policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Storage, &["eu"], &["local-store", "peer-store"])
        .allow(Plane::Transport, &["eu"], &["relay-eu"])
        .trust_evidence_source(Plane::Storage, "provider-control-plane")
        .trust_evidence_source(Plane::Transport, "provider-control-plane");
    Scope::Scoped(policy)
}

fn build_sync(scope: Scope, peer_exp: u64, revoked_serial: Option<&str>) -> SyncResidency {
    SyncResidency {
        scope,
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("relay-eu".to_owned()),
        local_evidence: vec![
            ev("local-store", Plane::Storage, NOW + 3600),
            ev("relay-eu", Plane::Transport, NOW + 3600),
        ],
        peer_evidence: vec![
            ev("peer-store", Plane::Storage, peer_exp),
            ev("relay-eu", Plane::Transport, NOW + 3600),
        ],
        verifier: Arc::new(TestVerifier {
            revoked_serial: revoked_serial.map(str::to_owned),
        }),
    }
}

#[test]
fn unscoped_sync_residency_allows_send_receive_and_session() {
    let sync = build_sync(Scope::Unscoped, NOW - 1, Some("peer-store-1"));
    assert_eq!(sync.admit_send(NOW), Decision::Allow);
    assert_eq!(sync.admit_receive(NOW), Decision::Allow);
    assert_eq!(sync.admit_session(NOW), Decision::Allow);
}

#[test]
fn scoped_sync_residency_allows_valid_evidence_on_all_hops() {
    let sync = build_sync(scoped_policy(), NOW + 3600, None);
    assert_eq!(sync.admit_send(NOW), Decision::Allow);
    assert_eq!(sync.admit_receive(NOW), Decision::Allow);
    assert_eq!(sync.admit_session(NOW), Decision::Allow);
}

#[test]
fn scoped_sync_residency_denies_expired_or_revoked_peer_evidence() {
    let expired = build_sync(scoped_policy(), NOW - 10, None);
    assert!(matches!(expired.admit_send(NOW), Decision::Deny(_)));
    assert!(matches!(expired.admit_session(NOW), Decision::Deny(_)));
    assert_eq!(expired.admit_receive(NOW), Decision::Allow);

    let revoked = build_sync(scoped_policy(), NOW + 3600, Some("local-store-1"));
    assert!(matches!(revoked.admit_receive(NOW), Decision::Deny(_)));
    assert!(matches!(revoked.admit_session(NOW), Decision::Deny(_)));
}
