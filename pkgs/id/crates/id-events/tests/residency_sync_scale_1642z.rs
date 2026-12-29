//! Multi-region scaling, expiry-boundary, and verifier edge-case tests for [`id_events::residency_sync::SyncResidency`].

#![allow(missing_docs)]

use std::sync::Arc;

use id_core::residency::{
    Decision, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_events::residency_sync::SyncResidency;

const SESSION_START: u64 = 10_000;

struct ConfigurableVerifier {
    valid_signatures: bool,
    revoked_serials: Vec<String>,
}

impl EvidenceVerifier for ConfigurableVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.valid_signatures
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serials.iter().any(|s| s == &evidence.serial)
    }
}

fn make_evidence(
    resource: &str,
    plane: Plane,
    jurisdiction: &str,
    source: &str,
    expires_at: u64,
    serial: &str,
) -> Evidence {
    Evidence {
        issuer: "fleet-root-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: source.to_owned(),
        expires_at,
        serial: serial.to_owned(),
        signature: vec![0xCA, 0xFE],
    }
}

fn eu_policy() -> Policy {
    Policy::new(["fleet-root-ca".to_owned()])
        .allow(
            Plane::Storage,
            &["eu-central"],
            &["store-eu-a", "store-eu-b"],
        )
        .allow(Plane::Transport, &["eu-central"], &["nats-eu-1"])
        .trust_evidence_source(Plane::Storage, "fleet-inventory")
        .trust_evidence_source(Plane::Transport, "fleet-inventory")
}

fn eu_residency(verifier: Arc<dyn EvidenceVerifier + Send + Sync>) -> SyncResidency {
    SyncResidency {
        scope: Scope::Scoped(eu_policy()),
        local_store: ResourceId("store-eu-a".to_owned()),
        peer_store: ResourceId("store-eu-b".to_owned()),
        transport: ResourceId("nats-eu-1".to_owned()),
        local_evidence: vec![
            make_evidence(
                "store-eu-a",
                Plane::Storage,
                "eu-central",
                "fleet-inventory",
                SESSION_START + 60,
                "loc-s1",
            ),
            make_evidence(
                "nats-eu-1",
                Plane::Transport,
                "eu-central",
                "fleet-inventory",
                SESSION_START + 60,
                "loc-t1",
            ),
        ],
        peer_evidence: vec![
            make_evidence(
                "store-eu-b",
                Plane::Storage,
                "eu-central",
                "fleet-inventory",
                SESSION_START + 60,
                "peer-s1",
            ),
            make_evidence(
                "nats-eu-1",
                Plane::Transport,
                "eu-central",
                "fleet-inventory",
                SESSION_START + 60,
                "peer-t1",
            ),
        ],
        verifier,
    }
}

#[test]
fn residency_sync_enforces_expiry_boundary_at_session_start() {
    let verifier = Arc::new(ConfigurableVerifier {
        valid_signatures: true,
        revoked_serials: Vec::new(),
    });
    let gate = eu_residency(verifier);

    // Strictly before expiry: session allowed.
    assert_eq!(gate.admit_send(SESSION_START + 59), Decision::Allow);
    assert_eq!(gate.admit_receive(SESSION_START + 59), Decision::Allow);
    assert_eq!(gate.admit_session(SESSION_START + 59), Decision::Allow);

    // Past expiry: both sides deny.
    assert!(!gate.admit_send(SESSION_START + 61).is_allow());
    assert!(!gate.admit_receive(SESSION_START + 61).is_allow());
    assert!(!gate.admit_session(SESSION_START + 61).is_allow());
}

#[test]
fn residency_sync_denies_when_only_one_side_is_revoked() {
    // Revoke only the local store evidence: send still passes, receive and session fail.
    let verifier = Arc::new(ConfigurableVerifier {
        valid_signatures: true,
        revoked_serials: vec!["loc-s1".to_owned()],
    });
    let gate = eu_residency(verifier);
    assert!(gate.admit_send(SESSION_START).is_allow());
    assert!(!gate.admit_receive(SESSION_START).is_allow());
    assert!(!gate.admit_session(SESSION_START).is_allow());

    // Revoke only the peer transport evidence: send and session fail, receive still passes.
    let verifier_peer = Arc::new(ConfigurableVerifier {
        valid_signatures: true,
        revoked_serials: vec!["peer-t1".to_owned()],
    });
    let gate_peer = eu_residency(verifier_peer);
    assert!(!gate_peer.admit_send(SESSION_START).is_allow());
    assert!(gate_peer.admit_receive(SESSION_START).is_allow());
    assert!(!gate_peer.admit_session(SESSION_START).is_allow());
}

#[test]
fn residency_sync_rejects_untrusted_source_and_invalid_signature() {
    // Untrusted evidence source on peer store.
    let verifier_ok = Arc::new(ConfigurableVerifier {
        valid_signatures: true,
        revoked_serials: Vec::new(),
    });
    let mut bad_source = eu_residency(verifier_ok);
    bad_source.peer_evidence[0].source = "peer-self-attested".to_owned();
    assert!(!bad_source.admit_send(SESSION_START).is_allow());
    assert!(!bad_source.admit_session(SESSION_START).is_allow());

    // Invalid signature reported by operator verifier.
    let verifier_bad_sig = Arc::new(ConfigurableVerifier {
        valid_signatures: false,
        revoked_serials: Vec::new(),
    });
    let bad_sig = eu_residency(verifier_bad_sig);
    assert!(!bad_sig.admit_send(SESSION_START).is_allow());
    assert!(!bad_sig.admit_receive(SESSION_START).is_allow());
    assert!(!bad_sig.admit_session(SESSION_START).is_allow());
}

#[test]
fn residency_sync_blocks_cross_region_egress_on_transport_rotation() {
    let verifier = Arc::new(ConfigurableVerifier {
        valid_signatures: true,
        revoked_serials: Vec::new(),
    });
    let mut gate = eu_residency(verifier);

    // Rotate session transport to a US relay with valid US evidence: EU policy must deny egress.
    gate.transport = ResourceId("nats-us-1".to_owned());
    gate.local_evidence[1] = make_evidence(
        "nats-us-1",
        Plane::Transport,
        "us-east",
        "fleet-inventory",
        SESSION_START + 60,
        "us-t1",
    );
    gate.peer_evidence[1] = make_evidence(
        "nats-us-1",
        Plane::Transport,
        "us-east",
        "fleet-inventory",
        SESSION_START + 60,
        "us-t2",
    );
    assert!(!gate.admit_send(SESSION_START).is_allow());
    assert!(!gate.admit_receive(SESSION_START).is_allow());
    assert!(!gate.admit_session(SESSION_START).is_allow());
}
