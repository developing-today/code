//! Contract tests for `id-events::residency_sync::SyncResidency` send,
//! receive, and session residency gates (Refs #5529, #3398, #9617).

use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_sync::SyncResidency;

const NOW: u64 = 2_000_000;

struct TestVerifier {
    valid_sig: bool,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid_sig
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "ops-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "inventory-control".to_owned(),
        expires_at,
        serial: format!("{resource}-serial"),
        signature: vec![0x01, 0x02],
    }
}

fn scoped_eu_policy() -> Scope {
    let policy = Policy::new(["ops-ca".to_owned()])
        .allow(Plane::Storage, &["eu"], &["store-a", "store-b"])
        .allow(Plane::Transport, &["eu"], &["relay-eu-1"])
        .trust_evidence_source(Plane::Storage, "inventory-control")
        .trust_evidence_source(Plane::Transport, "inventory-control");
    Scope::Scoped(policy)
}

fn base_gate(scope: Scope) -> SyncResidency {
    SyncResidency {
        scope,
        local_store: ResourceId("store-a".to_owned()),
        peer_store: ResourceId("store-b".to_owned()),
        transport: ResourceId("relay-eu-1".to_owned()),
        local_evidence: vec![
            make_evidence("store-a", Plane::Storage, NOW + 600),
            make_evidence("relay-eu-1", Plane::Transport, NOW + 600),
        ],
        peer_evidence: vec![
            make_evidence("store-b", Plane::Storage, NOW + 600),
            make_evidence("relay-eu-1", Plane::Transport, NOW + 600),
        ],
        verifier: Arc::new(TestVerifier {
            valid_sig: true,
            revoked_serial: None,
        }),
    }
}

#[test]
fn unscoped_content_admits_send_receive_and_session_without_evidence() {
    let mut gate = base_gate(Scope::Unscoped);
    gate.local_evidence.clear();
    gate.peer_evidence.clear();

    assert!(gate.admit_send(NOW).is_allow());
    assert!(gate.admit_receive(NOW).is_allow());
    assert!(gate.admit_session(NOW).is_allow());
}

#[test]
fn scoped_session_isolates_send_and_receive_evidence_failures() {
    let ok_gate = base_gate(scoped_eu_policy());
    assert!(ok_gate.admit_send(NOW).is_allow());
    assert!(ok_gate.admit_receive(NOW).is_allow());
    assert!(ok_gate.admit_session(NOW).is_allow());

    // Missing peer storage evidence denies send and session, while receive still allows.
    let mut missing_peer = base_gate(scoped_eu_policy());
    missing_peer
        .peer_evidence
        .retain(|e| e.plane != Plane::Storage);
    assert!(!missing_peer.admit_send(NOW).is_allow());
    assert!(missing_peer.admit_receive(NOW).is_allow());
    assert!(!missing_peer.admit_session(NOW).is_allow());

    // Missing local storage evidence denies receive and session, while send still allows.
    let mut missing_local = base_gate(scoped_eu_policy());
    missing_local
        .local_evidence
        .retain(|e| e.plane != Plane::Storage);
    assert!(missing_local.admit_send(NOW).is_allow());
    assert!(!missing_local.admit_receive(NOW).is_allow());
    assert!(!missing_local.admit_session(NOW).is_allow());
}

#[test]
fn expired_revoked_or_unsigned_evidence_denies_session() {
    // Expired local transport evidence denies receive and session.
    let mut expired = base_gate(scoped_eu_policy());
    for ev in &mut expired.local_evidence {
        if ev.plane == Plane::Transport {
            ev.expires_at = NOW - 1;
        }
    }
    assert!(expired.admit_send(NOW).is_allow());
    assert!(!expired.admit_receive(NOW).is_allow());
    assert!(!expired.admit_session(NOW).is_allow());

    // Revoked peer store serial denies send and session.
    let mut revoked = base_gate(scoped_eu_policy());
    revoked.verifier = Arc::new(TestVerifier {
        valid_sig: true,
        revoked_serial: Some("store-b-serial".to_owned()),
    });
    assert!(!revoked.admit_send(NOW).is_allow());
    assert!(revoked.admit_receive(NOW).is_allow());
    assert!(!revoked.admit_session(NOW).is_allow());

    // Invalid signature denies both send and receive.
    let mut bad_sig = base_gate(scoped_eu_policy());
    bad_sig.verifier = Arc::new(TestVerifier {
        valid_sig: false,
        revoked_serial: None,
    });
    assert!(!bad_sig.admit_send(NOW).is_allow());
    assert!(!bad_sig.admit_receive(NOW).is_allow());
    assert!(!bad_sig.admit_session(NOW).is_allow());
}
