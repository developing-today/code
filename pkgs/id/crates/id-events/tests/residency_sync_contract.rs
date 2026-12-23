#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::residency::{Decision, Evidence, EvidenceVerifier, Plane, Policy, ResourceId, Scope};
use id_events::residency_sync::SyncResidency;
use std::sync::Arc;

struct AcceptAllVerifier;

impl EvidenceVerifier for AcceptAllVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, _evidence: &Evidence) -> bool {
        false
    }
}

#[test]
fn sync_residency_unscoped_allows_all_directions() {
    let sync = SyncResidency {
        scope: Scope::Unscoped,
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("direct-quic".to_owned()),
        local_evidence: Vec::new(),
        peer_evidence: Vec::new(),
        verifier: Arc::new(AcceptAllVerifier),
    };

    assert_eq!(sync.admit_send(1_000), Decision::Allow);
    assert_eq!(sync.admit_receive(1_000), Decision::Allow);
    assert_eq!(sync.admit_session(1_000), Decision::Allow);
}

#[test]
fn sync_residency_scoped_without_evidence_denies_session() {
    let policy = Policy::new(["root-ca".to_owned()])
        .allow(Plane::Storage, &["EU"], &["local-store", "peer-store"])
        .allow(Plane::Transport, &["EU"], &["direct-quic"]);

    let sync = SyncResidency {
        scope: Scope::Scoped(policy),
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("direct-quic".to_owned()),
        local_evidence: Vec::new(),
        peer_evidence: Vec::new(),
        verifier: Arc::new(AcceptAllVerifier),
    };

    assert!(!sync.admit_send(1_000).is_allow());
    assert!(!sync.admit_receive(1_000).is_allow());
    assert!(!sync.admit_session(1_000).is_allow());
}
