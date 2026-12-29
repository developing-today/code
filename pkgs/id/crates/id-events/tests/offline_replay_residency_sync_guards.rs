//! Defensive offline-replay, clock-skew boundary, and cross-plane binding guards
//! for [`id_events::residency_sync::SyncResidency`] (#5529; design #3398 §3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_core::residency::{
    Decision, DenyReason, Evidence, EvidenceVerifier, Jurisdiction, Plane, Policy, ResourceId,
    Scope,
};
use id_events::residency_sync::SyncResidency;

const SESSION_START: u64 = 1_700_000_000;

struct TestVerifier {
    reject_sig_serial: Option<String>,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, evidence: &Evidence) -> bool {
        self.reject_sig_serial.as_deref() != Some(evidence.serial.as_str())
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

fn base_gate() -> SyncResidency {
    SyncResidency {
        scope: scoped_policy(),
        local_store: ResourceId("local-store".to_owned()),
        peer_store: ResourceId("peer-store".to_owned()),
        transport: ResourceId("relay-eu".to_owned()),
        local_evidence: vec![
            make_evidence("local-store", Plane::Storage, SESSION_START + 60, "local-1"),
            make_evidence("relay-eu", Plane::Transport, SESSION_START + 60, "relay-l1"),
        ],
        peer_evidence: vec![
            make_evidence("peer-store", Plane::Storage, SESSION_START + 60, "peer-1"),
            make_evidence("relay-eu", Plane::Transport, SESSION_START + 60, "relay-p1"),
        ],
        verifier: Arc::new(TestVerifier {
            reject_sig_serial: None,
            revoked_serial: None,
        }),
    }
}

#[test]
fn exact_expiry_boundary_and_forward_clock_skew_fail_closed() {
    let gate = base_gate();
    let expiry = SESSION_START + 60;

    // One second before expiry is allowed.
    assert_eq!(gate.admit_session(expiry - 1), Decision::Allow);

    // At exact expiry (now == expires_at) and far-future clock skew (u64::MAX),
    // both send and receive paths must fail closed with Expired.
    for now in [expiry, expiry + 1, u64::MAX] {
        let Decision::Deny(send_reasons) = gate.admit_send(now) else {
            panic!("expected send denial at now={now}");
        };
        assert!(send_reasons.contains(&DenyReason::Expired(Plane::Storage)));
        assert!(send_reasons.contains(&DenyReason::Expired(Plane::Transport)));

        let Decision::Deny(recv_reasons) = gate.admit_receive(now) else {
            panic!("expected receive denial at now={now}");
        };
        assert!(recv_reasons.contains(&DenyReason::Expired(Plane::Storage)));
        assert!(!gate.admit_session(now).is_allow());
    }
}

#[test]
fn receive_side_denial_blocks_session_even_when_send_side_allows() {
    let mut gate = base_gate();
    gate.local_evidence.retain(|e| e.plane != Plane::Storage);

    assert_eq!(gate.admit_send(SESSION_START), Decision::Allow);
    let Decision::Deny(reasons) = gate.admit_session(SESSION_START) else {
        panic!("expected session denial when local storage evidence is missing");
    };
    assert!(reasons.contains(&DenyReason::NoEvidence(Plane::Storage)));
}

#[test]
fn cross_plane_evidence_cannot_satisfy_other_plane() {
    let mut gate = base_gate();
    // Replace peer Storage evidence with a Transport-plane assertion for peer-store.
    gate.peer_evidence.retain(|e| e.plane != Plane::Storage);
    gate.peer_evidence.push(make_evidence(
        "peer-store",
        Plane::Transport,
        SESSION_START + 60,
        "wrong-plane-1",
    ));

    let Decision::Deny(reasons) = gate.admit_send(SESSION_START) else {
        panic!("cross-plane evidence must not satisfy Storage plane");
    };
    assert!(reasons.contains(&DenyReason::NoEvidence(Plane::Storage)));
    assert!(!gate.admit_session(SESSION_START).is_allow());
}

#[test]
fn untrusted_issuer_source_jurisdiction_and_bad_signature_fail_closed() {
    // Untrusted issuer
    let mut bad_issuer = base_gate();
    bad_issuer.peer_evidence[0].issuer = "rogue-ca".to_owned();
    let Decision::Deny(reasons) = bad_issuer.admit_session(SESSION_START) else {
        panic!("untrusted issuer must deny");
    };
    assert!(reasons.contains(&DenyReason::UntrustedIssuer(Plane::Storage)));

    // Untrusted evidence source
    let mut bad_source = base_gate();
    bad_source.local_evidence[1].source = "peer-self-assertion".to_owned();
    let Decision::Deny(reasons) = bad_source.admit_session(SESSION_START) else {
        panic!("untrusted source must deny");
    };
    assert!(reasons.contains(&DenyReason::OutOfPolicy(Plane::Transport)));

    // Empty jurisdiction
    let mut empty_jur = base_gate();
    empty_jur.peer_evidence[0].jurisdiction = Jurisdiction(String::new());
    let Decision::Deny(reasons) = empty_jur.admit_session(SESSION_START) else {
        panic!("empty jurisdiction must deny");
    };
    assert!(reasons.contains(&DenyReason::OutOfPolicy(Plane::Storage)));

    // Invalid signature
    let mut bad_sig = base_gate();
    bad_sig.verifier = Arc::new(TestVerifier {
        reject_sig_serial: Some("local-1".to_owned()),
        revoked_serial: None,
    });
    let Decision::Deny(reasons) = bad_sig.admit_session(SESSION_START) else {
        panic!("bad signature must deny");
    };
    assert!(reasons.contains(&DenyReason::BadSignature(Plane::Storage)));
}

#[test]
fn duplicate_valid_evidence_cannot_mask_bad_signature_or_untrusted_issuer() {
    let mut bad_sig_dup = base_gate();
    let mut forged = make_evidence("peer-store", Plane::Storage, SESSION_START + 60, "forged-1");
    forged.signature = vec![0xFF];
    bad_sig_dup.peer_evidence.push(forged);
    bad_sig_dup.verifier = Arc::new(TestVerifier {
        reject_sig_serial: Some("forged-1".to_owned()),
        revoked_serial: None,
    });
    let Decision::Deny(reasons) = bad_sig_dup.admit_session(SESSION_START) else {
        panic!("duplicate valid evidence must not mask bad signature");
    };
    assert!(reasons.contains(&DenyReason::BadSignature(Plane::Storage)));

    let mut rogue_dup = base_gate();
    let mut rogue = make_evidence("relay-eu", Plane::Transport, SESSION_START + 60, "rogue-1");
    rogue.issuer = "untrusted-ca".to_owned();
    rogue_dup.local_evidence.push(rogue);
    let Decision::Deny(reasons) = rogue_dup.admit_session(SESSION_START) else {
        panic!("duplicate valid evidence must not mask untrusted issuer");
    };
    assert!(reasons.contains(&DenyReason::UntrustedIssuer(Plane::Transport)));
}
