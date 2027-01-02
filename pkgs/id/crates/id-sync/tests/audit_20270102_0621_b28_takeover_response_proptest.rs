//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers telemetry labels, server enrollment and declaration validation errors,
//! blast-radius window partitioning, key-compromise isolation, and hostile-lineage refusal.

use std::collections::BTreeSet;

use id_sync::federation::slices::b02_key_revocation::HistoricalValidity;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, KeyBytes, ObjectId, Refusal, TakeoverError,
    TakeoverResponder, Window,
};
use proptest::prelude::*;

#[test]
fn cause_window_and_refusal_labels_and_hostility_invariants() {
    assert!(!Cause::KeyCompromise.server_hostile());
    assert!(Cause::ServerTakeover.server_hostile());
    assert!(Cause::Indeterminate.server_hostile());

    let cause_labels: BTreeSet<&str> = [
        Cause::KeyCompromise.label(),
        Cause::ServerTakeover.label(),
        Cause::Indeterminate.label(),
    ]
    .into_iter()
    .collect();
    assert_eq!(cause_labels.len(), 3);
    assert!(cause_labels.iter().all(|l| !l.is_empty()));

    assert_eq!(Window::Prior.label(), "prior");
    assert_eq!(Window::Suspect.label(), "suspect");

    let refusal_labels: BTreeSet<&str> = [
        Refusal::RevokedKey.label(),
        Refusal::DisabledPeer.label(),
        Refusal::HostileLineage.label(),
    ]
    .into_iter()
    .collect();
    assert_eq!(refusal_labels.len(), 3);
}

proptest! {
    #[test]
    fn responder_enrollment_and_declaration_validation_errors(
        key1 in any::<KeyBytes>(),
        foreign_key in any::<KeyBytes>(),
        t_enroll in 1u64..1_000,
        t_detect in 1_001u64..5_000,
        future_delta in 1u64..500,
    ) {
        prop_assume!(foreign_key != key1);

        let mut responder = TakeoverResponder::new();
        prop_assert_eq!(responder.server_count(), 0);
        prop_assert!(!responder.is_server_enrolled("srv-a"));

        responder
            .enroll_server("srv-a", key1, t_enroll)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        prop_assert_eq!(responder.server_count(), 1);
        prop_assert!(responder.is_server_enrolled("srv-a"));

        // Duplicate server enrollment fails
        prop_assert_eq!(
            responder.enroll_server("srv-a", foreign_key, t_enroll),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );

        // Unknown server declaration fails
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-unknown".to_owned(),
                    server: "srv-missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_enroll,
                },
                t_detect,
            ),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        // Suspected start after detection fails
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-future".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_detect.saturating_add(future_delta),
                },
                t_detect,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Empty key compromise fails
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: t_enroll,
                },
                t_detect,
            ),
            Err(TakeoverError::NoKeys)
        );

        // Foreign key outside lineage fails
        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(foreign_key);
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-foreign".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: bad_keys },
                    suspected_from: t_enroll,
                },
                t_detect,
            ),
            Err(TakeoverError::KeyNotInLineage(foreign_key))
        );
    }

    #[test]
    fn takeover_partitions_blast_radius_and_refuses_hostile_lineage(
        key1 in any::<KeyBytes>(),
        key2 in any::<KeyBytes>(),
        obj_prior in any::<ObjectId>(),
        obj_suspect in any::<ObjectId>(),
        t_enroll in 1u64..1_000,
        dt_prior in 1u64..500,
        dt_suspect in 1u64..500,
        dt_detect in 0u64..500,
        undetermined in any::<bool>(),
    ) {
        prop_assume!(key2 != key1);

        let t_prior = t_enroll.saturating_add(dt_prior);
        let t_suspect = t_prior.saturating_add(dt_suspect);
        let t_detect = t_suspect.saturating_add(dt_detect);

        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server("srv-hostile", key1, t_enroll)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;

        responder
            .admit(
                "rec-prior",
                obj_prior,
                key1,
                "srv-hostile",
                t_prior,
                Some(t_prior),
                b"prior-bytes".to_vec(),
            )
            .map_err(|err| TestCaseError::fail(format!("admit prior failed: {err:?}")))?;

        responder
            .admit(
                "rec-suspect",
                obj_suspect,
                key1,
                "srv-hostile",
                t_suspect,
                Some(t_prior),
                b"suspect-bytes".to_vec(),
            )
            .map_err(|err| TestCaseError::fail(format!("admit suspect failed: {err:?}")))?;

        let (kind, expected_cause) = if undetermined {
            (IncidentKind::Undetermined, Cause::Indeterminate)
        } else {
            (IncidentKind::ServerTakeover, Cause::ServerTakeover)
        };

        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-hostile".to_owned(),
                    kind,
                    suspected_from: t_suspect,
                },
                t_detect,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert!(!blast.is_empty());
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));
        let expected_objects = if obj_prior == obj_suspect { 1 } else { 2 };
        prop_assert_eq!(blast.object_count(), expected_objects);

        prop_assert_eq!(
            responder.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 1);

        // Duplicate incident id fails
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-hostile".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_suspect,
                },
                t_detect,
            ),
            Err(TakeoverError::DuplicateIncident("inc-takeover".to_owned()))
        );

        // Original key is revoked
        prop_assert_eq!(
            responder.decision(&key1, "srv-hostile", t_detect),
            Err(Refusal::RevokedKey)
        );

        // Key enrolled later under the hostile server's lineage is still refused
        let t_rotate = t_detect.saturating_add(10);
        responder
            .rotate("srv-hostile", key2, t_rotate, 60)
            .map_err(|err| TestCaseError::fail(format!("rotate failed: {err:?}")))?;
        prop_assert_eq!(
            responder.decision(&key2, "other-peer", t_rotate),
            Err(Refusal::HostileLineage)
        );
    }

    #[test]
    fn key_compromise_revokes_only_named_key_and_keeps_server_enabled(
        key1 in any::<KeyBytes>(),
        key2 in any::<KeyBytes>(),
        t0 in 1u64..1_000,
        dt1 in 1u64..500,
        dt2 in 0u64..500,
        overlap in 0u64..1_000,
    ) {
        prop_assume!(key2 != key1);

        let t1 = t0.saturating_add(dt1);
        let t2 = t1.saturating_add(dt2);

        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server("srv-honest", key1, t0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        responder
            .rotate("srv-honest", key2, t1, overlap)
            .map_err(|err| TestCaseError::fail(format!("rotate failed: {err:?}")))?;

        let mut leaked = BTreeSet::new();
        leaked.insert(key1);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-leak".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: t0,
                },
                t2,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(blast.is_empty());
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 0);
        let incident = responder
            .incident("inc-leak")
            .ok_or_else(|| TestCaseError::fail("incident missing"))?;
        prop_assert!(!incident.peer_disabled);

        prop_assert_eq!(
            responder.decision(&key1, "srv-honest", t2),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(responder.decision(&key2, "srv-honest", t2), Ok(()));
    }
}
