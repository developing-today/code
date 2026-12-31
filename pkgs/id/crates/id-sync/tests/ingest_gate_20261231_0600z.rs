//! Contract tests for `id_sync::federation::slices::b32_ingest_gate` (#10233).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};

fn make_gate(key: &SigningKey) -> IngestGate {
    let signer = SignerAuthorization {
        identity: String::from("node-alpha"),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: BTreeSet::from([String::from("scope/main")]),
    };
    IngestGate::new(
        vec![signer],
        FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        },
    )
}

#[test]
fn gate_admits_valid_signed_envelopes_uniformly_across_all_ingress_paths()
-> Result<(), RejectReason> {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let mut gate = make_gate(&key);
    assert_eq!(gate.signer_count(), 1);
    assert_eq!(gate.admitted_count(), 0);
    assert!(gate.freshness().is_within(100, 120));
    assert!(!gate.freshness().is_within(100, 161));

    for (idx, path) in IngressPath::ALL.into_iter().enumerate() {
        assert!(!path.as_str().is_empty());
        let mut event_id = [0u8; 32];
        event_id[0] = idx as u8 + 1;
        let payload = format!("event-from-{}", path.as_str());
        let env = sign_envelope(
            &key,
            "node-alpha",
            "scope/main",
            payload.as_bytes(),
            event_id,
            100,
        );
        let admission = gate.admit(path, &env, 110)?;
        assert_eq!(admission.signer, "node-alpha");
        assert_eq!(admission.scope, "scope/main");
        assert_eq!(admission.event_id, event_id);
        assert_eq!(admission.path, path);
        assert!(gate.is_admitted(&event_id));
        assert_eq!(
            gate.admitted_digest(&event_id),
            Some(&payload_digest(payload.as_bytes()))
        );
    }
    assert_eq!(gate.admitted_count(), IngressPath::ALL.len());
    Ok(())
}

#[test]
fn gate_fails_closed_in_order_and_mutates_no_state_on_refusal() -> Result<(), RejectReason> {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let unknown_key = SigningKey::from_bytes(&[10u8; 32]);
    let mut gate = make_gate(&key);

    // 1. Unsigned
    let mut unsigned = sign_envelope(&key, "node-alpha", "scope/main", b"ok", [1u8; 32], 100);
    unsigned.signature = None;
    assert_eq!(
        gate.admit(IngressPath::Local, &unsigned, 100),
        Err(RejectReason::Unsigned)
    );

    // 2. UnknownSigner
    let unknown = sign_envelope(
        &unknown_key,
        "node-beta",
        "scope/main",
        b"ok",
        [2u8; 32],
        100,
    );
    assert_eq!(
        gate.admit(IngressPath::Remote, &unknown, 100),
        Err(RejectReason::UnknownSigner)
    );

    // 3. SignerMismatch
    let mismatch = sign_envelope(&key, "node-impostor", "scope/main", b"ok", [3u8; 32], 100);
    assert_eq!(
        gate.admit(IngressPath::Internal, &mismatch, 100),
        Err(RejectReason::SignerMismatch {
            claimed: String::from("node-impostor"),
            bound_to: String::from("node-alpha"),
        })
    );

    // 4. InvalidSignature (tampered scope after signing)
    let mut bad_sig = sign_envelope(&key, "node-alpha", "scope/main", b"ok", [4u8; 32], 100);
    bad_sig.scope = String::from("scope/other");
    assert_eq!(
        gate.admit(IngressPath::Loopback, &bad_sig, 100),
        Err(RejectReason::InvalidSignature)
    );

    // 5. SemanticInvalid (empty payload)
    let empty_payload = sign_envelope(&key, "node-alpha", "scope/main", b"", [5u8; 32], 100);
    assert_eq!(
        gate.admit(IngressPath::Hosted, &empty_payload, 100),
        Err(RejectReason::SemanticInvalid)
    );

    // 6. NotAuthorized
    let unauthorized = sign_envelope(&key, "node-alpha", "scope/forbidden", b"ok", [6u8; 32], 100);
    assert_eq!(
        gate.admit(IngressPath::Remote, &unauthorized, 100),
        Err(RejectReason::NotAuthorized {
            scope: String::from("scope/forbidden"),
        })
    );

    // 7. FutureSkew and Stale
    let future = sign_envelope(&key, "node-alpha", "scope/main", b"ok", [7u8; 32], 111);
    let err_future = gate.admit(IngressPath::Local, &future, 100);
    assert_eq!(err_future, Err(RejectReason::FutureSkew));
    assert!(err_future.is_err_and(|e| e.is_freshness_error()));

    let stale = sign_envelope(&key, "node-alpha", "scope/main", b"ok", [8u8; 32], 100);
    let err_stale = gate.admit(IngressPath::Local, &stale, 161);
    assert_eq!(err_stale, Err(RejectReason::Stale));
    assert!(err_stale.is_err_and(|e| e.is_freshness_error()));

    assert_eq!(gate.admitted_count(), 0);

    // 8. Replay after valid admission
    let valid = sign_envelope(&key, "node-alpha", "scope/main", b"hello", [9u8; 32], 100);
    gate.admit(IngressPath::Local, &valid, 105)?;
    let replay = gate.admit(IngressPath::Remote, &valid, 106);
    assert_eq!(replay, Err(RejectReason::Replay));
    assert!(replay.is_err_and(|e| e.is_replay()));
    assert_eq!(gate.admitted_count(), 1);

    Ok(())
}
