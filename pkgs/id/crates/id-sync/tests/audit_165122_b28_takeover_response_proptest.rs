//! Property-based audit suite for `id_sync::federation::slices::b28_takeover_response`
//! (Run 84, seed `9809ca4b114eb48d`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - Immediate revocation, peer disabling, and blast-radius window partitioning
//!   (`Window::Prior` -> `Flagged`, `Window::Suspect` -> `Quarantined`) for
//!   `ServerTakeover` and `Undetermined`, ignoring backdated `issuer_claimed_at`.
//! - Distinction between `KeyCompromise` (server stays enabled, uncompromised
//!   rotated keys remain admissible and can re-attest) and hostile takeover
//!   (all keys including post-takeover rotations are refused and blocked from
//!   re-attesting with `AttestingKeyInHostileLineage`).
//! - Fail-closed error paths (`DuplicateServer`, `UnknownServer`,
//!   `DuplicateIncident`, `NoKeys`, `KeyNotInLineage`, `SuspicionAfterDetection`)
//!   and `WitnessedGoodThrough` revalidation boundary semantics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn takeover_and_undetermined_revoke_lineage_and_partition_blast_radius(
        server in arb_ident(),
        inc_id in arb_ident(),
        seed1 in arb_id32(),
        seed2 in arb_id32(),
        obj_prior in arb_id32(),
        obj_suspect in arb_id32(),
        suspected_from in 100u64..=5_000u64,
        prior_delta in 1u64..=99u64,
        suspect_delta in 0u64..=500u64,
        undetermined in any::<bool>(),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        prop_assume!(k1 != k2);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server(&server, k1, 0).unwrap();
        resp.rotate(&server, k2, 5, 10).unwrap();

        let t_prior = suspected_from - prior_delta;
        let t_suspect = suspected_from + suspect_delta;
        let detected_at = t_suspect + 10;

        // Backdated issuer_claimed_at must be ignored when classifying windows.
        resp.admit("rec-prior", obj_prior, k1, &server, t_prior, Some(t_suspect + 999), b"p1".to_vec()).unwrap();
        resp.admit("rec-suspect", obj_suspect, k2, &server, t_suspect, Some(0), b"p2".to_vec()).unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = resp
            .declare(
                Declaration {
                    incident_id: inc_id.clone(),
                    server: server.clone(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.object_count() >= 1 && blast.object_count() <= 2);

        let exp_prior = blast.records.get("rec-prior").unwrap();
        let exp_suspect = blast.records.get("rec-suspect").unwrap();
        prop_assert!(matches!(exp_prior.status, RecordStatus::Flagged { .. }), "prior record must be Flagged");
        prop_assert!(matches!(exp_suspect.status, RecordStatus::Quarantined { .. }), "suspect record must be Quarantined");
        prop_assert_eq!(resp.historical_validity("rec-prior"), Some(HistoricalValidity::Indeterminate));
        prop_assert_eq!(resp.historical_validity("rec-suspect"), Some(HistoricalValidity::Indeterminate));

        let inc = resp.incident(&inc_id).unwrap();
        prop_assert!(inc.peer_disabled);
        prop_assert_eq!(resp.hostile_incident_count(), 1);

        // Both keys and the server are immediately refused for new admissions.
        prop_assert!(resp.decision(&k1, &server, detected_at).is_err());
        prop_assert!(resp.decision(&k2, &server, detected_at).is_err());
    }

    #[test]
    fn key_compromise_keeps_server_enabled_while_takeover_blocks_post_rotation_attestation(
        server in arb_ident(),
        seed1 in arb_id32(),
        seed2 in arb_id32(),
        seed3 in arb_id32(),
        obj_id in arb_id32(),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        let k3 = sk3.verifying_key().to_bytes();
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        // Part A: KeyCompromise on k1 leaves k2 usable and able to re-attest.
        let mut resp_kc = TakeoverResponder::new();
        resp_kc.enroll_server(&server, k1, 0).unwrap();
        resp_kc.rotate(&server, k2, 5, 10).unwrap();
        let payload = b"signed-record-bytes".to_vec();
        resp_kc.admit("r1", obj_id, k1, &server, 20, None, payload.clone()).unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        resp_kc
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: 10,
                },
                30,
            )
            .unwrap();

        prop_assert_eq!(resp_kc.hostile_incident_count(), 0);
        prop_assert_eq!(resp_kc.decision(&k1, &server, 30), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp_kc.decision(&k2, &server, 30), Ok(()));

        let sig_k2 = sk2.sign(&payload).to_bytes();
        let method = resp_kc
            .revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: k2,
                    signature: sig_k2,
                },
                35,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(resp_kc.historical_validity("r1"), Some(HistoricalValidity::Valid));

        // Part B: ServerTakeover blocks even a later-rotated key k3 from admitting or attesting.
        let mut resp_to = TakeoverResponder::new();
        resp_to.enroll_server(&server, k1, 0).unwrap();
        resp_to.admit("r1", obj_id, k1, &server, 20, None, payload.clone()).unwrap();
        resp_to
            .declare(
                Declaration {
                    incident_id: "inc-to".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 10,
                },
                30,
            )
            .unwrap();
        resp_to.rotate(&server, k3, 40, 10).unwrap();
        prop_assert_eq!(resp_to.decision(&k3, "other-peer", 45), Err(Refusal::HostileLineage));

        let sig_k3 = sk3.sign(&payload).to_bytes();
        let err = resp_to
            .revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: k3,
                    signature: sig_k3,
                },
                45,
            )
            .unwrap_err();
        prop_assert_eq!(err, TakeoverError::AttestingKeyInHostileLineage);
    }

    #[test]
    fn validation_errors_fail_closed_and_witness_good_through_enforces_boundary(
        server in arb_ident(),
        seed1 in arb_id32(),
        seed_other in arb_id32(),
        obj_id in arb_id32(),
        admitted_at in 10u64..=1_000u64,
    ) {
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k_other = SigningKey::from_bytes(&seed_other).verifying_key().to_bytes();
        prop_assume!(k1 != k_other);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server(&server, k1, 0).unwrap();
        prop_assert_eq!(
            resp.enroll_server(&server, k_other, 1),
            Err(TakeoverError::DuplicateServer(server.clone()))
        );
        prop_assert_eq!(
            resp.rotate("missing-srv", k_other, 2, 5),
            Err(TakeoverError::UnknownServer("missing-srv".to_owned()))
        );

        // NoKeys, KeyNotInLineage, SuspicionAfterDetection all fail closed.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "e1".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: 5,
                },
                10,
            ),
            Err(TakeoverError::NoKeys)
        );
        let mut foreign = BTreeSet::new();
        foreign.insert(k_other);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "e2".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::KeyCompromise { keys: foreign },
                    suspected_from: 5,
                },
                10,
            ),
            Err(TakeoverError::KeyNotInLineage(k_other))
        );
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "e3".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 100,
                },
                50,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );
        prop_assert_eq!(resp.incident_count(), 0);

        // Admit a record, declare takeover, then verify WitnessedGoodThrough boundary.
        resp.admit("rec-w", obj_id, k1, &server, admitted_at, None, b"bytes".to_vec()).unwrap();
        resp.declare(
            Declaration {
                incident_id: "inc-ok".to_owned(),
                server: server.clone(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: admitted_at,
            },
            admitted_at + 10,
        )
        .unwrap();
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-ok".to_owned(),
                    server,
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: admitted_at,
                },
                admitted_at + 11,
            ),
            Err(TakeoverError::DuplicateIncident("inc-ok".to_owned()))
        );

        // Witness strictly before admitted_at fails; witness at admitted_at succeeds.
        prop_assert!(
            resp.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 20,
            )
            .is_err(),
            "witness strictly before admission must fail revalidation"
        );
        let method = resp
            .revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 20,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::IndependentWitness);
        prop_assert_eq!(resp.historical_validity("rec-w"), Some(HistoricalValidity::Valid));
    }
}
