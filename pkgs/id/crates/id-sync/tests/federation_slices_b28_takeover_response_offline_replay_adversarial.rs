//! Defensive offline-replay verification tests for
//! `id_sync::federation::slices::b28_takeover_response`
//! (Refs #10232, Refs #9106).
//!
//! Exercises local-admission-time authority against backdated/forward-skewed
//! `issuer_claimed_at`, inclusive `suspected_from` quarantine boundaries,
//! `SuspicionAfterDetection` rejection, takeover vs. undetermined vs.
//! key-compromise isolation, post-takeover `HostileLineage` admission and
//! re-attestation refusal, revalidation witness/signature bounds, and
//! duplicate/idempotency rejections.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
    RevocationError,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk_bytes(sk: &SigningKey) -> [u8; 32] {
    sk.verifying_key().to_bytes()
}

#[test]
fn backdated_and_forward_skewed_issuer_claimed_at_never_override_local_admission_time() {
    let mut resp = TakeoverResponder::new();
    let sk_srv = signing_key(0x11);
    let key_srv = vk_bytes(&sk_srv);
    resp.enroll_server("srv-alpha", key_srv, 10).unwrap();

    // Admitted at local t=100 (suspect when suspected_from=50), despite hostile backdated claim t=1.
    resp.admit(
        "rec-backdated",
        [0xA1u8; 32],
        key_srv,
        "srv-alpha",
        100,
        Some(1),
        b"payload-backdated".to_vec(),
    )
    .unwrap();

    // Admitted at exact boundary t=50 (inclusive Suspect).
    resp.admit(
        "rec-boundary",
        [0xA2u8; 32],
        key_srv,
        "srv-alpha",
        50,
        Some(10),
        b"payload-boundary".to_vec(),
    )
    .unwrap();

    // Admitted at local t=49 (Prior), despite forward-skewed issuer claim t=9999.
    resp.admit(
        "rec-prior-skewed",
        [0xA3u8; 32],
        key_srv,
        "srv-alpha",
        49,
        Some(9_999),
        b"payload-prior".to_vec(),
    )
    .unwrap();

    let blast = resp
        .declare(
            Declaration {
                incident_id: "inc-takeover-1".to_owned(),
                server: "srv-alpha".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 50,
            },
            120,
        )
        .unwrap();

    assert_eq!(blast.cause, Cause::ServerTakeover);
    assert_eq!(blast.record_count(), 3);
    assert_eq!(blast.object_count(), 3);
    assert_eq!(blast.count_in_window(Window::Suspect), 2);
    assert_eq!(blast.count_in_window(Window::Prior), 1);

    for suspect_id in ["rec-backdated", "rec-boundary"] {
        let exp = blast.records.get(suspect_id).unwrap();
        assert_eq!(exp.window, Window::Suspect);
        assert!(matches!(
            exp.status,
            RecordStatus::Quarantined {
                cause: AffectCause::AdmittedUnderRevocation,
                ..
            }
        ));
        assert_eq!(
            resp.historical_validity(suspect_id),
            Some(HistoricalValidity::Indeterminate)
        );
    }

    let prior_exp = blast.records.get("rec-prior-skewed").unwrap();
    assert_eq!(prior_exp.window, Window::Prior);
    assert!(matches!(
        prior_exp.status,
        RecordStatus::Flagged {
            cause: AffectCause::AdmittedBeforeRevocation,
            ..
        }
    ));
    assert_eq!(
        resp.historical_validity("rec-prior-skewed"),
        Some(HistoricalValidity::Indeterminate)
    );
}

#[test]
fn suspicion_after_detection_and_invalid_key_compromise_declarations_fail_closed() {
    let mut resp = TakeoverResponder::new();
    let key_srv = vk_bytes(&signing_key(0x21));
    let key_other = vk_bytes(&signing_key(0x22));
    resp.enroll_server("srv-beta", key_srv, 10).unwrap();

    // suspected_from > now must be rejected without recording an incident.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "inc-future".to_owned(),
                server: "srv-beta".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 201,
            },
            200,
        ),
        Err(TakeoverError::SuspicionAfterDetection)
    );
    assert_eq!(resp.incident_count(), 0);

    // KeyCompromise with empty key set fails with NoKeys.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "inc-empty".to_owned(),
                server: "srv-beta".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::new(),
                },
                suspected_from: 50,
            },
            100,
        ),
        Err(TakeoverError::NoKeys)
    );

    // KeyCompromise naming a key outside the server's lineage fails with KeyNotInLineage.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "inc-foreign-key".to_owned(),
                server: "srv-beta".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::from([key_other]),
                },
                suspected_from: 50,
            },
            100,
        ),
        Err(TakeoverError::KeyNotInLineage(key_other))
    );
    assert_eq!(resp.incident_count(), 0);
}

#[test]
fn undetermined_and_takeover_block_post_incident_rotated_keys_from_admitting_or_retesting() {
    for (idx, kind, expected_cause) in [
        (0u8, IncidentKind::ServerTakeover, Cause::ServerTakeover),
        (1u8, IncidentKind::Undetermined, Cause::Indeterminate),
    ] {
        let mut resp = TakeoverResponder::new();
        let sk_old = signing_key(0x30 + idx * 4);
        let sk_post = signing_key(0x31 + idx * 4);
        let sk_third_party = signing_key(0x32 + idx * 4);
        let key_old = vk_bytes(&sk_old);
        let key_post = vk_bytes(&sk_post);
        let key_third_party = vk_bytes(&sk_third_party);

        resp.enroll_server("srv-hostile", key_old, 10).unwrap();
        let payload = b"quarantined-record-bytes".to_vec();
        resp.admit(
            "rec-1",
            [0xB1u8; 32],
            key_old,
            "srv-hostile",
            60,
            None,
            payload.clone(),
        )
        .unwrap();

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-hostile".to_owned(),
                    kind,
                    suspected_from: 50,
                },
                100,
            )
            .unwrap();
        assert_eq!(blast.cause, expected_cause);
        assert!(expected_cause.server_hostile());
        assert_eq!(resp.hostile_incident_count(), 1);

        // Rotate a new key into srv-hostile's lineage AFTER takeover/undetermined declaration.
        resp.rotate("srv-hostile", key_post, 150, 10).unwrap();

        // Presented directly by srv-hostile -> DisabledPeer.
        assert_eq!(
            resp.decision(&key_post, "srv-hostile", 160),
            Err(Refusal::DisabledPeer)
        );
        // Relayed through a completely different peer -> HostileLineage.
        assert_eq!(
            resp.decision(&key_post, "relay-honest", 160),
            Err(Refusal::HostileLineage)
        );
        assert_eq!(
            resp.admit(
                "rec-post-relay",
                [0xB2u8; 32],
                key_post,
                "relay-honest",
                160,
                None,
                b"sneak".to_vec(),
            ),
            Err(TakeoverError::Refused(Refusal::HostileLineage))
        );

        // Post-takeover key from the hostile server's lineage cannot re-attest its own record.
        let hostile_sig = sk_post.sign(&payload).to_bytes();
        assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: key_post,
                    signature: hostile_sig,
                },
                170,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // An independent third-party key CAN re-attest the exact stored bytes.
        let third_party_sig = sk_third_party.sign(&payload).to_bytes();
        assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: key_third_party,
                    signature: third_party_sig,
                },
                175,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        assert_eq!(
            resp.historical_validity("rec-1"),
            Some(HistoricalValidity::Valid)
        );
    }
}

#[test]
fn key_compromise_allows_uncompromised_rotated_key_to_admit_and_reattest() {
    let mut resp = TakeoverResponder::new();
    let sk_leaked = signing_key(0x41);
    let sk_clean = signing_key(0x42);
    let key_leaked = vk_bytes(&sk_leaked);
    let key_clean = vk_bytes(&sk_clean);

    resp.enroll_server("srv-honest", key_leaked, 10).unwrap();
    resp.rotate("srv-honest", key_clean, 40, 20).unwrap();

    let payload = b"honest-record-under-leaked-key".to_vec();
    resp.admit(
        "rec-leaked",
        [0xC1u8; 32],
        key_leaked,
        "srv-honest",
        60,
        None,
        payload.clone(),
    )
    .unwrap();

    let blast = resp
        .declare(
            Declaration {
                incident_id: "inc-key-leak".to_owned(),
                server: "srv-honest".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::from([key_leaked]),
                },
                suspected_from: 50,
            },
            100,
        )
        .unwrap();
    assert_eq!(blast.cause, Cause::KeyCompromise);
    assert_eq!(resp.hostile_incident_count(), 0);

    // Leaked key is refused; clean rotated key on the same server stays allowed.
    assert_eq!(
        resp.decision(&key_leaked, "srv-honest", 110),
        Err(Refusal::RevokedKey)
    );
    assert_eq!(resp.decision(&key_clean, "srv-honest", 110), Ok(()));
    assert!(
        resp.admit(
            "rec-clean",
            [0xC2u8; 32],
            key_clean,
            "srv-honest",
            110,
            None,
            b"clean-bytes".to_vec(),
        )
        .is_ok()
    );

    // The server's unrevoked rotated key may re-attest the quarantined record.
    let sig_clean = sk_clean.sign(&payload).to_bytes();
    assert_eq!(
        resp.revalidate(
            "rec-leaked",
            &RevalidationEvidence::Reattested {
                key: key_clean,
                signature: sig_clean,
            },
            120,
        ),
        Ok(RevalidationMethod::Reattestation)
    );
    assert_eq!(
        resp.historical_validity("rec-leaked"),
        Some(HistoricalValidity::Valid)
    );
}

#[test]
fn revalidation_enforces_witness_bounds_signature_integrity_and_single_clearance() {
    let mut resp = TakeoverResponder::new();
    let sk_srv = signing_key(0x51);
    let sk_att = signing_key(0x52);
    let key_srv = vk_bytes(&sk_srv);
    let key_att = vk_bytes(&sk_att);

    resp.enroll_server("srv-gamma", key_srv, 10).unwrap();
    let payload = b"audit-bytes".to_vec();
    resp.admit(
        "rec-w",
        [0xD1u8; 32],
        key_srv,
        "srv-gamma",
        80,
        None,
        payload.clone(),
    )
    .unwrap();
    resp.declare(
        Declaration {
            incident_id: "inc-gamma".to_owned(),
            server: "srv-gamma".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([key_srv]),
            },
            suspected_from: 50,
        },
        100,
    )
    .unwrap();

    // Witness ending at admitted_at - 1 is insufficient.
    assert_eq!(
        resp.revalidate(
            "rec-w",
            &RevalidationEvidence::WitnessedGoodThrough { through: 79 },
            110,
        ),
        Err(TakeoverError::Revocation(
            RevocationError::InsufficientWitness {
                through: 79,
                admitted_at: 80,
            }
        ))
    );

    // Tampered attestation signature is rejected.
    let mut bad_sig = sk_att.sign(&payload).to_bytes();
    bad_sig[0] ^= 0x80;
    assert_eq!(
        resp.revalidate(
            "rec-w",
            &RevalidationEvidence::Reattested {
                key: key_att,
                signature: bad_sig,
            },
            110,
        ),
        Err(TakeoverError::Revocation(
            RevocationError::BadAttestationSignature
        ))
    );

    // Revoked key attempting to re-attest is rejected.
    let revoked_sig = sk_srv.sign(&payload).to_bytes();
    assert_eq!(
        resp.revalidate(
            "rec-w",
            &RevalidationEvidence::Reattested {
                key: key_srv,
                signature: revoked_sig,
            },
            110,
        ),
        Err(TakeoverError::Revocation(
            RevocationError::AttestingKeyRevoked
        ))
    );

    // Exact witness boundary through == admitted_at clears the record.
    assert_eq!(
        resp.revalidate(
            "rec-w",
            &RevalidationEvidence::WitnessedGoodThrough { through: 80 },
            115,
        ),
        Ok(RevalidationMethod::IndependentWitness)
    );
    assert_eq!(
        resp.historical_validity("rec-w"),
        Some(HistoricalValidity::Valid)
    );

    // Second revalidation attempt on an already-Revalidated record fails closed.
    assert_eq!(
        resp.revalidate(
            "rec-w",
            &RevalidationEvidence::WitnessedGoodThrough { through: 90 },
            120,
        ),
        Err(TakeoverError::Revocation(
            RevocationError::NotEligibleForRevalidation("rec-w".to_owned())
        ))
    );
}

#[test]
fn duplicate_server_record_and_incident_ids_fail_closed() {
    let mut resp = TakeoverResponder::new();
    let key = vk_bytes(&signing_key(0x61));
    resp.enroll_server("srv-dup", key, 10).unwrap();
    assert_eq!(
        resp.enroll_server("srv-dup", key, 20),
        Err(TakeoverError::DuplicateServer("srv-dup".to_owned()))
    );

    resp.admit(
        "rec-dup",
        [0xE1u8; 32],
        key,
        "srv-dup",
        30,
        None,
        b"v1".to_vec(),
    )
    .unwrap();
    assert_eq!(
        resp.admit(
            "rec-dup",
            [0xE2u8; 32],
            key,
            "srv-dup",
            35,
            None,
            b"v2".to_vec()
        ),
        Err(TakeoverError::Revocation(
            RevocationError::DuplicateRecordId("rec-dup".to_owned())
        ))
    );

    resp.declare(
        Declaration {
            incident_id: "inc-dup".to_owned(),
            server: "srv-dup".to_owned(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: 25,
        },
        40,
    )
    .unwrap();
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "inc-dup".to_owned(),
                server: "srv-dup".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 25,
            },
            50,
        ),
        Err(TakeoverError::DuplicateIncident("inc-dup".to_owned()))
    );
    assert_eq!(resp.incident_count(), 1);
}
