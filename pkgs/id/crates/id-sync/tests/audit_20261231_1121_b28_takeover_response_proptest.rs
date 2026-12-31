//! Property-based tests for [`id_sync::federation::slices::b28_takeover_response`].
//!
//! Covers stateful [`TakeoverResponder`] enrollment, rotation, and declaration
//! validation errors; [`IncidentKind::KeyCompromise`] vs [`IncidentKind::ServerTakeover`]
//! and [`IncidentKind::Undetermined`] revocation/refusal semantics (including
//! [`Refusal::HostileLineage`] for keys enrolled after takeover); blast-radius
//! window partitioning strictly by `admitted_at` (ignoring `issuer_claimed_at`);
//! and [`TakeoverResponder::revalidate`] enforcement of hostile-lineage bans vs
//! independent witnesses and honest-key re-attestation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn enroll_rotate_and_declare_validation_errors_are_enforced(
        key1 in any::<[u8; 32]>(),
        outsider_key in any::<[u8; 32]>(),
        enroll_at in 10_u64..=1_000_u64,
        detect_delta in 1_u64..=500_u64,
    ) {
        prop_assume!(key1 != outsider_key);

        let mut responder = TakeoverResponder::new();
        prop_assert!(responder.enroll_server("srv-alpha", key1, enroll_at).is_ok());

        // Duplicate server enrollment is rejected
        prop_assert_eq!(
            responder.enroll_server("srv-alpha", outsider_key, enroll_at + 1),
            Err(TakeoverError::DuplicateServer("srv-alpha".to_owned()))
        );

        // Rotating an unknown server is rejected
        prop_assert_eq!(
            responder.rotate("srv-missing", outsider_key, enroll_at + 1, 10),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        let now = enroll_at + detect_delta;

        // Suspicion after detection is rejected
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-future".to_owned(),
                    server: "srv-alpha".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now + 1,
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Unknown server declaration is rejected
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-unknown".to_owned(),
                    server: "srv-missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: enroll_at,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        // KeyCompromise with empty key set is rejected
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-nokeys".to_owned(),
                    server: "srv-alpha".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: enroll_at,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        // KeyCompromise with key outside lineage is rejected
        let mut outsider_set = BTreeSet::new();
        outsider_set.insert(outsider_key);
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-outsider".to_owned(),
                    server: "srv-alpha".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: outsider_set },
                    suspected_from: enroll_at,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(outsider_key))
        );

        // Valid declaration succeeds; duplicate incident id is then rejected
        prop_assert!(responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-alpha".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: enroll_at,
                },
                now,
            )
            .is_ok(), "valid declaration succeeds");

        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-alpha".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: enroll_at,
                },
                now + 1,
            ),
            Err(TakeoverError::DuplicateIncident("inc-1".to_owned()))
        );
    }

    #[test]
    fn key_compromise_revokes_only_leaked_key_and_allows_rotated_key_reattestation(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        obj_clean in any::<[u8; 32]>(),
        claimed_prior in proptest::option::of(any::<u64>()),
        claimed_suspect in proptest::option::of(any::<u64>()),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(seed1 != seed2);

        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let key1 = sk1.verifying_key().to_bytes();
        let key2 = sk2.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-honest", key1, 10).expect("enroll");
        responder.rotate("srv-honest", key2, 20, 100).expect("rotate");

        responder
            .admit("rec-prior", obj_prior, key1, "srv-honest", 30, claimed_prior, payload.clone())
            .expect("admit prior");
        responder
            .admit("rec-suspect", obj_suspect, key1, "srv-honest", 50, claimed_suspect, payload.clone())
            .expect("admit suspect");
        responder
            .admit("rec-clean", obj_clean, key2, "srv-honest", 55, None, payload.clone())
            .expect("admit clean");

        let mut leaked = BTreeSet::new();
        leaked.insert(key1);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-leak".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: 40,
                },
                60,
            )
            .expect("declare key compromise");

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(responder.hostile_incident_count(), 0);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert!(!blast.records.contains_key("rec-clean"));

        // Leaked key is revoked; honest rotated key remains allowed
        prop_assert_eq!(responder.decision(&key1, "srv-honest", 60), Err(Refusal::RevokedKey));
        prop_assert_eq!(responder.decision(&key2, "srv-honest", 60), Ok(()));

        // Prior is Flagged (releasable, indeterminate); suspect is Quarantined (not releasable, indeterminate)
        let prior_exp = blast.records.get("rec-prior").expect("prior exposure");
        prop_assert_eq!(prior_exp.window, Window::Prior);
        prop_assert!(
            matches!(prior_exp.status, RecordStatus::Flagged { .. }),
            "prior record is Flagged"
        );
        prop_assert!(prior_exp.status.is_releasable());
        prop_assert_eq!(responder.historical_validity("rec-prior"), Some(HistoricalValidity::Indeterminate));

        let suspect_exp = blast.records.get("rec-suspect").expect("suspect exposure");
        prop_assert_eq!(suspect_exp.window, Window::Suspect);
        prop_assert!(
            matches!(suspect_exp.status, RecordStatus::Quarantined { .. }),
            "suspect record is Quarantined"
        );
        prop_assert!(!suspect_exp.status.is_releasable());
        prop_assert_eq!(responder.historical_validity("rec-suspect"), Some(HistoricalValidity::Indeterminate));

        // Honest server's non-revoked key2 may reattest the quarantined record
        let sig = sk2.sign(&payload).to_bytes();
        let method = responder
            .revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested { key: key2, signature: sig },
                70,
            )
            .expect("reattestation succeeds");
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(responder.historical_validity("rec-suspect"), Some(HistoricalValidity::Valid));
        prop_assert!(responder.record("rec-suspect").expect("record").status.is_releasable());
    }

    #[test]
    fn takeover_and_undetermined_block_peer_all_keys_and_post_takeover_rotations(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        seed3 in any::<[u8; 32]>(),
        external_key in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
        undetermined in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(seed1 != seed2 && seed1 != seed3 && seed2 != seed3);

        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let sk3 = SigningKey::from_bytes(&seed3);
        let key1 = sk1.verifying_key().to_bytes();
        let key2 = sk2.verifying_key().to_bytes();
        let key3 = sk3.verifying_key().to_bytes();
        prop_assume!(external_key != key1 && external_key != key2 && external_key != key3);

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-bad", key1, 10).expect("enroll");
        responder.rotate("srv-bad", key2, 20, 50).expect("rotate");
        responder
            .admit("rec-1", obj_id, key1, "srv-bad", 35, Some(0), payload.clone())
            .expect("admit");

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind,
                    suspected_from: 30,
                },
                50,
            )
            .expect("declare takeover");

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(responder.hostile_incident_count(), 1);

        // Both pre-incident keys are revoked, and the peer is disabled even with an external key
        prop_assert_eq!(responder.decision(&key1, "other-peer", 50), Err(Refusal::RevokedKey));
        prop_assert_eq!(responder.decision(&key2, "other-peer", 50), Err(Refusal::RevokedKey));
        prop_assert_eq!(responder.decision(&external_key, "srv-bad", 50), Err(Refusal::DisabledPeer));

        // Even a key rotated into the hostile server AFTER the declaration is refused via HostileLineage
        responder.rotate("srv-bad", key3, 60, 50).expect("post-incident rotate");
        prop_assert_eq!(responder.decision(&key3, "other-peer", 60), Err(Refusal::HostileLineage));

        // And that post-takeover key cannot reattest touched records
        let hostile_sig = sk3.sign(&payload).to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested { key: key3, signature: hostile_sig },
                65,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }

    #[test]
    fn independent_witness_and_external_key_reattestation_clear_takeover_quarantine(
        hostile_seed in any::<[u8; 32]>(),
        external_seed in any::<[u8; 32]>(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(hostile_seed != external_seed);

        let hostile_sk = SigningKey::from_bytes(&hostile_seed);
        let external_sk = SigningKey::from_bytes(&external_seed);
        let hostile_key = hostile_sk.verifying_key().to_bytes();
        let external_key = external_sk.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-bad", hostile_key, 10).expect("enroll");
        responder
            .admit("rec-witness", obj1, hostile_key, "srv-bad", 40, None, payload.clone())
            .expect("admit 1");
        responder
            .admit("rec-external", obj2, hostile_key, "srv-bad", 45, None, payload.clone())
            .expect("admit 2");

        responder
            .declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 30,
                },
                50,
            )
            .expect("declare");

        // WitnessedGoodThrough covering admission clears quarantine
        let m1 = responder
            .revalidate(
                "rec-witness",
                &RevalidationEvidence::WitnessedGoodThrough { through: 40 },
                60,
            )
            .expect("independent witness clears");
        prop_assert_eq!(m1, RevalidationMethod::IndependentWitness);
        prop_assert_eq!(responder.historical_validity("rec-witness"), Some(HistoricalValidity::Valid));

        // External non-hostile key reattestation clears quarantine
        let ext_sig = external_sk.sign(&payload).to_bytes();
        let m2 = responder
            .revalidate(
                "rec-external",
                &RevalidationEvidence::Reattested { key: external_key, signature: ext_sig },
                60,
            )
            .expect("external reattestation clears");
        prop_assert_eq!(m2, RevalidationMethod::Reattestation);
        prop_assert_eq!(responder.historical_validity("rec-external"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn blast_radius_window_partition_depends_strictly_on_admitted_at_not_issuer_claimed_at(
        key in any::<[u8; 32]>(),
        suspected_from in 100_u64..=500_u64,
        entries in prop::collection::vec((10_u64..=900_u64, proptest::option::of(any::<u64>()), 0_u8..=4_u8), 1..=12),
    ) {
        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-x", key, 0).expect("enroll");

        let mut expected_prior = BTreeSet::new();
        let mut expected_suspect = BTreeSet::new();
        let mut expected_objects = BTreeSet::new();

        for (idx, (admitted_at, claimed_at, obj_tag)) in entries.iter().enumerate() {
            let rec_id = format!("r-{idx}");
            let obj_id = [*obj_tag; 32];
            responder
                .admit(&rec_id, obj_id, key, "srv-x", *admitted_at, *claimed_at, vec![idx as u8])
                .expect("admit");
            expected_objects.insert(obj_id);
            if *admitted_at >= suspected_from {
                expected_suspect.insert(rec_id);
            } else {
                expected_prior.insert(rec_id);
            }
        }

        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-part".to_owned(),
                    server: "srv-x".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                1_000,
            )
            .expect("declare");

        prop_assert_eq!(blast.record_count(), entries.len());
        prop_assert_eq!(blast.object_count(), expected_objects.len());
        prop_assert_eq!(&blast.objects, &expected_objects);
        prop_assert_eq!(blast.in_window(Window::Prior), expected_prior);
        prop_assert_eq!(blast.in_window(Window::Suspect), expected_suspect);
        prop_assert_eq!(
            blast.count_in_window(Window::Prior) + blast.count_in_window(Window::Suspect),
            blast.record_count()
        );
    }
}
