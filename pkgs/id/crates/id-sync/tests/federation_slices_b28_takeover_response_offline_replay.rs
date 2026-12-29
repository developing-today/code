//! Defensive offline-replay verification tests for
//! `id_sync::federation::slices::b28_takeover_response` (#10232).
//! ABI.md drift audit (2026-12-28, base 2f2f8f70af26):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust offline-replay tests for b28_takeover_response;
//! zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
#[allow(dead_code)]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
#[allow(dead_code)]
mod b02_key_revocation;

#[path = "../src/federation/slices/b28_takeover_response.rs"]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, KeyBytes, ObjectId, Refusal, TakeoverError,
    TakeoverResponder, Window,
};
use ed25519_dalek::{Signer, SigningKey};

fn keypair(seed: u8) -> (SigningKey, KeyBytes) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let pk = sk.verifying_key().to_bytes();
    (sk, pk)
}

fn obj(tag: u8) -> ObjectId {
    [tag; 32]
}

#[test]
fn takeover_revokes_entire_lineage_disables_peer_and_blocks_later_rotated_keys() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(1);
    let (_sk2, k2) = keypair(2);
    let (_sk3, k3) = keypair(3);

    responder.enroll_server("hub-a", k1, 100).expect("enroll");
    responder.rotate("hub-a", k2, 200, 50).expect("rotate k2");

    let blast = responder
        .declare(
            Declaration {
                incident_id: "inc-takeover".to_owned(),
                server: "hub-a".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 150,
            },
            300,
        )
        .expect("declare takeover");
    assert_eq!(blast.cause, Cause::ServerTakeover);
    assert!(blast.is_empty());

    // All existing keys and the server peer are immediately refused.
    assert_eq!(
        responder.decision(&k1, "hub-a", 300),
        Err(Refusal::RevokedKey)
    );
    assert_eq!(
        responder.decision(&k2, "hub-a", 300),
        Err(Refusal::RevokedKey)
    );
    assert_eq!(
        responder.decision(&k1, "relay-other", 300),
        Err(Refusal::RevokedKey)
    );

    // Even a fresh key rotated into the hostile server's lineage after takeover is refused.
    responder.rotate("hub-a", k3, 350, 10).expect("rotate k3");
    assert_eq!(
        responder.decision(&k3, "hub-a", 360),
        Err(Refusal::DisabledPeer)
    );
    assert_eq!(
        responder.decision(&k3, "relay-other", 360),
        Err(Refusal::HostileLineage)
    );
}

#[test]
fn undetermined_incident_gets_takeover_response_with_indeterminate_cause() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(10);
    let (_sk2, k2) = keypair(11);

    responder.enroll_server("hub-u", k1, 100).expect("enroll");
    responder.rotate("hub-u", k2, 150, 20).expect("rotate");

    responder
        .declare(
            Declaration {
                incident_id: "inc-undet".to_owned(),
                server: "hub-u".to_owned(),
                kind: IncidentKind::Undetermined,
                suspected_from: 120,
            },
            200,
        )
        .expect("declare undetermined");

    let inc = responder.incident("inc-undet").expect("incident stored");
    assert_eq!(inc.cause, Cause::Indeterminate);
    assert!(inc.cause.server_hostile());
    assert!(inc.peer_disabled);
    assert_eq!(inc.keys, BTreeSet::from([k1, k2]));
    assert_eq!(responder.hostile_incident_count(), 1);
}

#[test]
fn blast_radius_uses_local_admission_time_and_ignores_backdated_issuer_claimed_at() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(20);
    responder.enroll_server("hub-t", k1, 100).expect("enroll");

    // Prior record admitted at 300 (before suspected_from = 400).
    responder
        .admit(
            "rec-prior",
            obj(1),
            k1,
            "hub-t",
            300,
            Some(300),
            b"prior".to_vec(),
        )
        .expect("admit prior");
    // Suspect record admitted at 500, but hostile signer backdates issuer_claimed_at to 10.
    responder
        .admit(
            "rec-backdated",
            obj(2),
            k1,
            "hub-t",
            500,
            Some(10),
            b"backdated".to_vec(),
        )
        .expect("admit backdated");

    let blast = responder
        .declare(
            Declaration {
                incident_id: "inc-time".to_owned(),
                server: "hub-t".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 400,
            },
            600,
        )
        .expect("declare");

    assert_eq!(blast.record_count(), 2);
    assert_eq!(blast.object_count(), 2);
    assert_eq!(
        blast.in_window(Window::Prior),
        BTreeSet::from(["rec-prior".to_owned()])
    );
    assert_eq!(
        blast.in_window(Window::Suspect),
        BTreeSet::from(["rec-backdated".to_owned()])
    );
    assert!(matches!(
        blast.records["rec-prior"].status,
        RecordStatus::Flagged { .. }
    ));
    assert!(matches!(
        blast.records["rec-backdated"].status,
        RecordStatus::Quarantined { .. }
    ));
    assert_eq!(
        responder.historical_validity("rec-backdated"),
        Some(HistoricalValidity::Indeterminate)
    );
}

#[test]
fn key_compromise_keeps_server_enabled_and_allows_unrevoked_key_reattestation() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(30);
    let (sk2, k2) = keypair(31);

    responder.enroll_server("hub-k", k1, 100).expect("enroll");
    responder.rotate("hub-k", k2, 200, 20).expect("rotate k2");

    let payload = b"important-record-bytes".to_vec();
    responder
        .admit("rec-1", obj(3), k1, "hub-k", 250, None, payload.clone())
        .expect("admit rec-1");

    responder
        .declare(
            Declaration {
                incident_id: "inc-key".to_owned(),
                server: "hub-k".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::from([k1]),
                },
                suspected_from: 200,
            },
            300,
        )
        .expect("declare key compromise");

    // k1 is revoked, but hub-k and k2 remain active.
    assert_eq!(
        responder.decision(&k1, "hub-k", 310),
        Err(Refusal::RevokedKey)
    );
    assert_eq!(responder.decision(&k2, "hub-k", 310), Ok(()));

    // Re-attesting rec-1 with k2 (same honest server's unrevoked key) clears it.
    let sig = sk2.sign(&payload).to_bytes();
    let method = responder
        .revalidate(
            "rec-1",
            &RevalidationEvidence::Reattested {
                key: k2,
                signature: sig,
            },
            320,
        )
        .expect("revalidate with k2");
    assert_eq!(method, RevalidationMethod::Reattestation);
    assert_eq!(
        responder.historical_validity("rec-1"),
        Some(HistoricalValidity::Valid)
    );
}

#[test]
fn takeover_blocks_hostile_lineage_reattestation_but_allows_independent_key() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(40);
    let (sk2, k2) = keypair(41);
    let (ext_sk, ext_k) = keypair(42);

    responder.enroll_server("hub-h", k1, 100).expect("enroll");
    let payload = b"quarantined-payload".to_vec();
    responder
        .admit("rec-q", obj(4), k1, "hub-h", 200, None, payload.clone())
        .expect("admit");

    responder
        .declare(
            Declaration {
                incident_id: "inc-hostile".to_owned(),
                server: "hub-h".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 150,
            },
            250,
        )
        .expect("declare takeover");

    // A later key in the hostile server's lineage cannot re-attest rec-q.
    responder.rotate("hub-h", k2, 260, 10).expect("rotate k2");
    let hostile_sig = sk2.sign(&payload).to_bytes();
    assert_eq!(
        responder.revalidate(
            "rec-q",
            &RevalidationEvidence::Reattested {
                key: k2,
                signature: hostile_sig,
            },
            270,
        ),
        Err(TakeoverError::AttestingKeyInHostileLineage)
    );

    // An independent unrevoked key outside hub-h's lineage can clear rec-q.
    let ext_sig = ext_sk.sign(&payload).to_bytes();
    assert_eq!(
        responder.revalidate(
            "rec-q",
            &RevalidationEvidence::Reattested {
                key: ext_k,
                signature: ext_sig,
            },
            280,
        ),
        Ok(RevalidationMethod::Reattestation)
    );
    assert_eq!(
        responder.historical_validity("rec-q"),
        Some(HistoricalValidity::Valid)
    );
}

#[test]
fn invalid_declarations_fail_closed_without_mutating_state() {
    let mut responder = TakeoverResponder::new();
    let (_sk1, k1) = keypair(50);
    let (_sk_foreign, k_foreign) = keypair(51);
    responder.enroll_server("hub-v", k1, 100).expect("enroll");

    // suspected_from > now -> SuspicionAfterDetection.
    assert_eq!(
        responder.declare(
            Declaration {
                incident_id: "inc-future".to_owned(),
                server: "hub-v".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 500,
            },
            400,
        ),
        Err(TakeoverError::SuspicionAfterDetection)
    );

    // Empty KeyCompromise keys -> NoKeys.
    assert_eq!(
        responder.declare(
            Declaration {
                incident_id: "inc-empty".to_owned(),
                server: "hub-v".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::new(),
                },
                suspected_from: 100,
            },
            200,
        ),
        Err(TakeoverError::NoKeys)
    );

    // Foreign key not in server's lineage -> KeyNotInLineage.
    assert_eq!(
        responder.declare(
            Declaration {
                incident_id: "inc-foreign".to_owned(),
                server: "hub-v".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::from([k_foreign]),
                },
                suspected_from: 100,
            },
            200,
        ),
        Err(TakeoverError::KeyNotInLineage(k_foreign))
    );

    // Unknown server -> UnknownServer.
    assert_eq!(
        responder.declare(
            Declaration {
                incident_id: "inc-unknown".to_owned(),
                server: "missing-hub".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 100,
            },
            200,
        ),
        Err(TakeoverError::UnknownServer("missing-hub".to_owned()))
    );

    assert_eq!(responder.incident_count(), 0);
    assert_eq!(responder.decision(&k1, "hub-v", 400), Ok(()));
}
