#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b28_takeover_response` (Run 110).
//!
//! Covers key-compromise vs. server-takeover/undetermined incident semantics:
//! immediate B02 revocation, blast-radius window partitioning (`Prior` -> `Flagged`
//! vs. `Suspect` -> `Quarantined`), indifference to backdated/future `issuer_claimed_at`,
//! honest-server key re-attestation after `KeyCompromise`, hostile-lineage refusal for
//! newly rotated keys and re-attestations after `ServerTakeover`/`Undetermined`,
//! independent external witness/re-attestation clearance, and fail-closed validation.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod, RevocationError,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn distinct_signing_keys(
    s1: [u8; 32],
    mut s2: [u8; 32],
    mut s3: [u8; 32],
    mut s4: [u8; 32],
) -> (SigningKey, SigningKey, SigningKey, SigningKey) {
    let k1 = SigningKey::from_bytes(&s1);
    let pk1 = k1.verifying_key().to_bytes();
    while SigningKey::from_bytes(&s2).verifying_key().to_bytes() == pk1 {
        s2[0] = s2[0].wrapping_add(1);
    }
    let k2 = SigningKey::from_bytes(&s2);
    let pk2 = k2.verifying_key().to_bytes();
    while {
        let pk = SigningKey::from_bytes(&s3).verifying_key().to_bytes();
        pk == pk1 || pk == pk2
    } {
        s3[0] = s3[0].wrapping_add(1);
    }
    let k3 = SigningKey::from_bytes(&s3);
    let pk3 = k3.verifying_key().to_bytes();
    while {
        let pk = SigningKey::from_bytes(&s4).verifying_key().to_bytes();
        pk == pk1 || pk == pk2 || pk == pk3
    } {
        s4[0] = s4[0].wrapping_add(1);
    }
    let k4 = SigningKey::from_bytes(&s4);
    (k1, k2, k3, k4)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn key_compromise_scopes_blast_radius_and_allows_honest_server_reattestation(
        s1 in arb_bytes32(),
        s2 in arb_bytes32(),
        s3 in arb_bytes32(),
        s4 in arb_bytes32(),
        t0 in 10u64..1_000,
        suspect_offset in 5u64..200,
        detect_offset in 0u64..200,
        records_spec in prop::collection::vec((any::<bool>(), 0u64..300, any::<Option<u64>>(), any::<u8>()), 1..12),
    ) {
        let (sk1, sk2, _sk3, _sk4) = distinct_signing_keys(s1, s2, s3, s4);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();

        let suspected_from = t0 + suspect_offset;
        let detected_at = suspected_from + detect_offset;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", pk1, t0).unwrap();
        resp.rotate("srv-honest", pk2, t0 + 1, 100).unwrap();

        let mut expected_touched = 0usize;
        let mut expected_prior = 0usize;
        let mut expected_suspect = 0usize;
        let mut first_k1_record: Option<(String, Vec<u8>)> = None;

        for (idx, (use_k1, admit_delta, claimed_at, obj_tag)) in records_spec.into_iter().enumerate() {
            let rec_id = format!("rec-{idx}");
            let obj_id = [obj_tag; 32];
            let key = if use_k1 { pk1 } else { pk2 };
            let admitted_at = t0 + admit_delta;
            let bytes = format!("payload-{idx}-{obj_tag}").into_bytes();

            resp.admit(&rec_id, obj_id, key, "srv-honest", admitted_at, claimed_at, bytes.clone())
                .unwrap();

            if use_k1 {
                expected_touched += 1;
                if admitted_at < suspected_from {
                    expected_prior += 1;
                } else {
                    expected_suspect += 1;
                }
                if first_k1_record.is_none() {
                    first_k1_record = Some((rec_id, bytes));
                }
            }
        }

        let mut leaked = BTreeSet::new();
        leaked.insert(pk1);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(blast.record_count(), expected_touched);
        prop_assert_eq!(blast.count_in_window(Window::Prior), expected_prior);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), expected_suspect);
        prop_assert_eq!(
            blast.count_in_window(Window::Prior) + blast.count_in_window(Window::Suspect),
            blast.record_count()
        );
        prop_assert_eq!(blast.in_window(Window::Prior).len(), expected_prior);
        prop_assert_eq!(blast.in_window(Window::Suspect).len(), expected_suspect);

        for (rec_id, exp) in &blast.records {
            prop_assert_eq!(resp.historical_validity(rec_id), Some(HistoricalValidity::Indeterminate));
            match exp.window {
                Window::Prior => {
                    prop_assert!(matches!(exp.status, RecordStatus::Flagged { .. }), "expected Flagged");
                    prop_assert!(exp.status.is_releasable());
                }
                Window::Suspect => {
                    prop_assert!(matches!(exp.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
                    prop_assert!(!exp.status.is_releasable());
                }
            }
        }

        // Compromised key is immediately refused at/after suspected_from, while honest server's k2 remains allowed.
        prop_assert_eq!(resp.decision(&pk1, "srv-honest", detected_at), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&pk2, "srv-honest", detected_at), Ok(()));

        // Honest server's non-revoked k2 may re-attest a touched k1 record.
        if let Some((rec_id, bytes)) = first_k1_record {
            let sig = sk2.sign(&bytes).to_bytes();
            let method = resp
                .revalidate(
                    &rec_id,
                    &RevalidationEvidence::Reattested {
                        key: pk2,
                        signature: sig,
                    },
                    detected_at + 1,
                )
                .unwrap();
            prop_assert_eq!(method, RevalidationMethod::Reattestation);
            prop_assert_eq!(resp.historical_validity(&rec_id), Some(HistoricalValidity::Valid));
        }
    }

    #[test]
    fn takeover_and_undetermined_block_hostile_lineage_and_allow_external_clearance(
        s1 in arb_bytes32(),
        s2 in arb_bytes32(),
        s3 in arb_bytes32(),
        s4 in arb_bytes32(),
        is_undetermined in any::<bool>(),
        t0 in 10u64..1_000,
        admit_offset in 0u64..100,
        suspect_offset in 0u64..100,
        detect_extra in 0u64..100,
        claimed_at in any::<Option<u64>>(),
        payload_bytes in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (sk1, sk2, sk3, sk_ext) = distinct_signing_keys(s1, s2, s3, s4);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        let pk3 = sk3.verifying_key().to_bytes();
        let pk_ext = sk_ext.verifying_key().to_bytes();

        let admitted_at = t0 + admit_offset;
        let suspected_from = t0 + suspect_offset;
        let detected_at = suspected_from + detect_extra;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-hostile", pk1, t0).unwrap();
        resp.rotate("srv-hostile", pk2, t0 + 1, 50).unwrap();
        resp.admit(
            "rec-1",
            [1u8; 32],
            pk1,
            "srv-hostile",
            admitted_at,
            claimed_at,
            payload_bytes.clone(),
        )
        .unwrap();
        resp.admit(
            "rec-2",
            [2u8; 32],
            pk2,
            "srv-hostile",
            admitted_at,
            claimed_at,
            payload_bytes.clone(),
        )
        .unwrap();

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-hostile".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        let expected_cause = if is_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.object_count(), 2);

        // Both original keys and the peer are blocked immediately.
        prop_assert!(resp.decision(&pk1, "other-peer", detected_at).is_err());
        prop_assert!(resp.decision(&pk2, "other-peer", detected_at).is_err());
        prop_assert_eq!(
            resp.decision(&pk_ext, "srv-hostile", detected_at),
            Err(Refusal::DisabledPeer)
        );

        // A key rotated into the hostile server's lineage AFTER takeover is refused as HostileLineage.
        resp.rotate("srv-hostile", pk3, t0 + 2, 50).unwrap();
        prop_assert_eq!(
            resp.decision(&pk3, "other-peer", detected_at + 10),
            Err(Refusal::HostileLineage)
        );

        // Hostile lineage key k3 cannot re-attest rec-1.
        let hostile_sig = sk3.sign(&payload_bytes).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: pk3,
                    signature: hostile_sig,
                },
                detected_at + 10,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // Independent external key CAN re-attest rec-1.
        let ext_sig = sk_ext.sign(&payload_bytes).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: pk_ext,
                    signature: ext_sig,
                },
                detected_at + 10,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(resp.historical_validity("rec-1"), Some(HistoricalValidity::Valid));

        // Witness check on rec-2: insufficient witness fails, sufficient witness clears.
        if admitted_at > 0 {
            prop_assert_eq!(
                resp.revalidate(
                    "rec-2",
                    &RevalidationEvidence::WitnessedGoodThrough {
                        through: admitted_at - 1,
                    },
                    detected_at + 10,
                ),
                Err(TakeoverError::Revocation(RevocationError::InsufficientWitness {
                    through: admitted_at - 1,
                    admitted_at,
                }))
            );
        }
        prop_assert_eq!(
            resp.revalidate(
                "rec-2",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                detected_at + 10,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(resp.historical_validity("rec-2"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn declaration_validation_rejects_invalid_inputs_without_mutating_state(
        s1 in arb_bytes32(),
        s2 in arb_bytes32(),
        s3 in arb_bytes32(),
        s4 in arb_bytes32(),
        now in 10u64..1_000,
        future_extra in 1u64..100,
    ) {
        let (sk1, sk_other, _sk3, _sk4) = distinct_signing_keys(s1, s2, s3, s4);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk_other = sk_other.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-1", pk1, 1).unwrap();
        prop_assert_eq!(
            resp.enroll_server("srv-1", pk_other, 2),
            Err(TakeoverError::DuplicateServer("srv-1".to_owned()))
        );

        // Unknown server
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-unknown".to_owned(),
                    server: "missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("missing".to_owned()))
        );

        // suspected_from > now
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-future".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now + future_extra,
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Empty KeyCompromise key set
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        // KeyCompromise naming a key outside lineage
        let mut wrong_set = BTreeSet::new();
        wrong_set.insert(pk_other);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-outside".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: wrong_set },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(pk_other))
        );

        prop_assert_eq!(resp.incident_count(), 0);

        // Valid declaration succeeds, then duplicate incident_id fails.
        resp.declare(
            Declaration {
                incident_id: "inc-dup".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: now,
            },
            now,
        )
        .unwrap();
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-dup".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::DuplicateIncident("inc-dup".to_owned()))
        );
        prop_assert_eq!(resp.incident_count(), 1);
    }
}
