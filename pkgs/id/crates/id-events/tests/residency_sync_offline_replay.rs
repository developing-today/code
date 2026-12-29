//! Defensive offline-replay verification tests for `id_events::residency_sync` (#5529).
//!
//! Covers unscoped pass-through, 4-plane default policy narrowing to Storage and
//! Transport, send/receive isolation when one side lacks or fails evidence,
//! strict `now < expires_at` session-start expiry boundaries, fail-closed
//! non-sync-only required sets (`NoRequiredPlanes`), and duplicate-evidence
//! anti-shadowing against revoked or expired assertions.

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_events::residency_sync::SyncResidency;

const NOW: u64 = 1_798_243_200;

struct TestVerifier {
    bad_sigs: BTreeSet<String>,
    revoked: BTreeSet<String>,
}

impl TestVerifier {
    fn ok() -> Self {
        Self {
            bad_sigs: BTreeSet::new(),
            revoked: BTreeSet::new(),
        }
    }

    fn reject_sig(mut self, serial: &str) -> Self {
        self.bad_sigs.insert(serial.to_owned());
        self
    }

    fn revoke(mut self, serial: &str) -> Self {
        self.revoked.insert(serial.to_owned());
        self
    }
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, evidence: &Evidence) -> bool {
        !self.bad_sigs.contains(&evidence.serial)
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked.contains(&evidence.serial)
    }
}

fn ev(resource: &str, plane: Plane, serial: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-root".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction("eu".to_owned()),
        source: "inventory".to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![0x42; 64],
    }
}

fn eu_policy() -> Policy {
    Policy::new(["operator-root".to_owned()])
        .allow(Plane::Storage, &["eu"], &["local-store", "peer-store"])
        .allow(Plane::Transport, &["eu"], &["relay-eu"])
        .trust_evidence_source(Plane::Storage, "inventory")
        .trust_evidence_source(Plane::Transport, "inventory")
}

fn make_gate(scope: Scope, verifier: TestVerifier) -> SyncResidency {
    SyncResidency {
        scope,
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("relay-eu".to_owned()),
        local_evidence: vec![
            ev("local-store", Plane::Storage, "loc-s1", NOW + 3_600),
            ev("relay-eu", Plane::Transport, "loc-t1", NOW + 3_600),
        ],
        peer_evidence: vec![
            ev("peer-store", Plane::Storage, "peer-s1", NOW + 3_600),
            ev("relay-eu", Plane::Transport, "peer-t1", NOW + 3_600),
        ],
        verifier: Arc::new(verifier),
    }
}

#[test]
fn unscoped_allows_without_evidence_while_four_plane_scoped_narrows_cleanly() {
    let mut unscoped = make_gate(Scope::Unscoped, TestVerifier::ok());
    unscoped.local_evidence.clear();
    unscoped.peer_evidence.clear();
    assert_eq!(unscoped.admit_send(NOW), Decision::Allow);
    assert_eq!(unscoped.admit_receive(NOW), Decision::Allow);
    assert_eq!(unscoped.admit_session(NOW), Decision::Allow);

    // Default Policy::new requires all 4 planes; SyncResidency narrows to Storage + Transport.
    let policy = eu_policy();
    assert_eq!(policy.required.len(), 4);
    let scoped = make_gate(Scope::Scoped(policy), TestVerifier::ok());
    assert_eq!(scoped.admit_send(NOW), Decision::Allow);
    assert_eq!(scoped.admit_receive(NOW), Decision::Allow);
    assert_eq!(scoped.admit_session(NOW), Decision::Allow);
}

#[test]
fn non_sync_only_required_planes_fail_closed_with_no_required_planes() {
    let mut policy = eu_policy();
    policy.required = [Plane::Processing, Plane::Metadata].into_iter().collect();
    let gate = make_gate(Scope::Scoped(policy), TestVerifier::ok());

    assert_eq!(
        gate.admit_send(NOW),
        Decision::Deny(vec![DenyReason::NoRequiredPlanes])
    );
    assert_eq!(
        gate.admit_receive(NOW),
        Decision::Deny(vec![DenyReason::NoRequiredPlanes])
    );
    assert_eq!(
        gate.admit_session(NOW),
        Decision::Deny(vec![DenyReason::NoRequiredPlanes])
    );
}

#[test]
fn send_and_receive_sides_isolate_evidence_and_fail_closed_independently() {
    // Missing peer storage evidence blocks send and session, while receive remains allowed.
    let mut no_peer_store = make_gate(Scope::Scoped(eu_policy()), TestVerifier::ok());
    no_peer_store
        .peer_evidence
        .retain(|e| e.plane != Plane::Storage);
    assert_eq!(
        no_peer_store.admit_send(NOW),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Storage)])
    );
    assert_eq!(no_peer_store.admit_receive(NOW), Decision::Allow);
    assert_eq!(
        no_peer_store.admit_session(NOW),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Storage)])
    );

    // Missing local transport evidence blocks receive and session, while send remains allowed.
    let mut no_local_transport = make_gate(Scope::Scoped(eu_policy()), TestVerifier::ok());
    no_local_transport
        .local_evidence
        .retain(|e| e.plane != Plane::Transport);
    assert_eq!(no_local_transport.admit_send(NOW), Decision::Allow);
    assert_eq!(
        no_local_transport.admit_receive(NOW),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Transport)])
    );
    assert_eq!(
        no_local_transport.admit_session(NOW),
        Decision::Deny(vec![DenyReason::NoEvidence(Plane::Transport)])
    );
}

#[test]
fn exact_expiry_boundary_denies_session_at_now_equal_expires_at() {
    let gate = make_gate(Scope::Scoped(eu_policy()), TestVerifier::ok());
    let expiry = NOW + 3_600;

    assert_eq!(gate.admit_session(expiry - 1), Decision::Allow);
    assert_eq!(
        gate.admit_session(expiry),
        Decision::Deny(vec![
            DenyReason::Expired(Plane::Storage),
            DenyReason::Expired(Plane::Transport),
        ])
    );
}

#[test]
fn bad_signature_revoked_and_untrusted_issuer_refuse_session() {
    // Bad signature on peer storage refuses send and session.
    let bad_sig = make_gate(
        Scope::Scoped(eu_policy()),
        TestVerifier::ok().reject_sig("peer-s1"),
    );
    assert_eq!(
        bad_sig.admit_session(NOW),
        Decision::Deny(vec![DenyReason::BadSignature(Plane::Storage)])
    );

    // Revoked local transport refuses receive and session.
    let revoked = make_gate(
        Scope::Scoped(eu_policy()),
        TestVerifier::ok().revoke("loc-t1"),
    );
    assert_eq!(revoked.admit_send(NOW), Decision::Allow);
    assert_eq!(
        revoked.admit_session(NOW),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Transport)])
    );

    // Peer-asserted untrusted issuer cannot satisfy Storage plane.
    let mut self_asserted = make_gate(Scope::Scoped(eu_policy()), TestVerifier::ok());
    self_asserted.peer_evidence[0].issuer = "peer-self".to_owned();
    assert_eq!(
        self_asserted.admit_session(NOW),
        Decision::Deny(vec![DenyReason::UntrustedIssuer(Plane::Storage)])
    );
}

#[test]
fn duplicate_resource_evidence_cannot_shadow_revoked_or_expired_entries() {
    // Valid entry + revoked entry for the same (plane, resource) must still deny.
    let mut gate = make_gate(
        Scope::Scoped(eu_policy()),
        TestVerifier::ok().revoke("peer-s2-revoked"),
    );
    gate.peer_evidence.push(ev(
        "peer-store",
        Plane::Storage,
        "peer-s2-revoked",
        NOW + 7_200,
    ));
    assert_eq!(
        gate.admit_send(NOW),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Storage)])
    );
    assert_eq!(
        gate.admit_session(NOW),
        Decision::Deny(vec![DenyReason::Revoked(Plane::Storage)])
    );

    // Valid entry + expired entry on local transport must still deny.
    let mut exp_gate = make_gate(Scope::Scoped(eu_policy()), TestVerifier::ok());
    exp_gate
        .local_evidence
        .push(ev("relay-eu", Plane::Transport, "loc-t-old", NOW));
    assert_eq!(
        exp_gate.admit_receive(NOW),
        Decision::Deny(vec![DenyReason::Expired(Plane::Transport)])
    );
    assert_eq!(
        exp_gate.admit_session(NOW),
        Decision::Deny(vec![DenyReason::Expired(Plane::Transport)])
    );
}
