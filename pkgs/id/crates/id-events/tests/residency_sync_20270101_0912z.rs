//! Integration tests for `id_events::residency_sync::SyncResidency`.
//!
//! Refs #5529, #3398, #9617.

use std::sync::Arc;

use id_core::residency::{
    Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_sync::SyncResidency;

const NOW: u64 = 2_000_000;

struct TestVerifier {
    sig_ok: bool,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, expires_at: u64, serial: &str) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![1, 2, 3],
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

fn valid_gate(scope: Scope) -> SyncResidency {
    SyncResidency {
        scope,
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("relay-eu".to_owned()),
        local_evidence: vec![
            make_evidence("local-store", Plane::Storage, NOW + 600, "local-1"),
            make_evidence("relay-eu", Plane::Transport, NOW + 600, "relay-local-1"),
        ],
        peer_evidence: vec![
            make_evidence("peer-store", Plane::Storage, NOW + 600, "peer-1"),
            make_evidence("relay-eu", Plane::Transport, NOW + 600, "relay-peer-1"),
        ],
        verifier: Arc::new(TestVerifier {
            sig_ok: true,
            revoked_serial: None,
        }),
    }
}

#[test]
fn unscoped_sync_admits_even_with_empty_evidence() {
    let mut gate = valid_gate(Scope::Unscoped);
    gate.local_evidence.clear();
    gate.peer_evidence.clear();

    assert!(gate.admit_send(NOW).is_allow());
    assert!(gate.admit_receive(NOW).is_allow());
    assert!(gate.admit_session(NOW).is_allow());
}

#[test]
fn scoped_sync_narrows_default_four_plane_policy_and_admits_valid_session() {
    let gate = valid_gate(scoped_policy());
    assert!(gate.admit_send(NOW).is_allow());
    assert!(gate.admit_receive(NOW).is_allow());
    assert!(gate.admit_session(NOW).is_allow());
}

#[test]
fn missing_expired_revoked_unsigned_or_disallowed_evidence_refuses_session() {
    // Missing peer Storage evidence denies send + session while receive still allows.
    let mut missing_peer = valid_gate(scoped_policy());
    missing_peer
        .peer_evidence
        .retain(|e| e.plane != Plane::Storage);
    assert!(!missing_peer.admit_send(NOW).is_allow());
    assert!(missing_peer.admit_receive(NOW).is_allow());
    assert!(!missing_peer.admit_session(NOW).is_allow());

    // Missing local Transport evidence denies receive + session while send still allows.
    let mut missing_local_transport = valid_gate(scoped_policy());
    missing_local_transport
        .local_evidence
        .retain(|e| e.plane != Plane::Transport);
    assert!(missing_local_transport.admit_send(NOW).is_allow());
    assert!(!missing_local_transport.admit_receive(NOW).is_allow());
    assert!(!missing_local_transport.admit_session(NOW).is_allow());

    // Expired peer evidence refuses send + session.
    let mut expired = valid_gate(scoped_policy());
    for item in &mut expired.peer_evidence {
        item.expires_at = NOW - 1;
    }
    assert!(!expired.admit_send(NOW).is_allow());
    assert!(!expired.admit_session(NOW).is_allow());

    // Revoked local serial refuses receive + session.
    let mut revoked = valid_gate(scoped_policy());
    revoked.verifier = Arc::new(TestVerifier {
        sig_ok: true,
        revoked_serial: Some("local-1".to_owned()),
    });
    assert!(revoked.admit_send(NOW).is_allow());
    assert!(!revoked.admit_receive(NOW).is_allow());
    assert!(!revoked.admit_session(NOW).is_allow());

    // Invalid signature refuses both sides.
    let mut bad_sig = valid_gate(scoped_policy());
    bad_sig.verifier = Arc::new(TestVerifier {
        sig_ok: false,
        revoked_serial: None,
    });
    assert!(!bad_sig.admit_send(NOW).is_allow());
    assert!(!bad_sig.admit_receive(NOW).is_allow());
    assert!(!bad_sig.admit_session(NOW).is_allow());

    // Out-of-policy transport resource refuses both sides.
    let mut bad_transport = valid_gate(scoped_policy());
    bad_transport.transport = ResourceId("relay-us".to_owned());
    assert!(!bad_transport.admit_send(NOW).is_allow());
    assert!(!bad_transport.admit_receive(NOW).is_allow());
    assert!(!bad_transport.admit_session(NOW).is_allow());
}
