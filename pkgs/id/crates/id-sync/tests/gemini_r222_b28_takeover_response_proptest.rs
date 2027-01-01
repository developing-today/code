//! Property-based integration tests for `id_sync::federation::slices::b28_takeover_response`
//! takeover vs. key-compromise invariants, blast-radius partitioning, and fail-closed errors
//! (Refs #10232).

use std::collections::BTreeSet;

use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cause_window_refusal_labels_and_hostility_are_consistent(idx in any::<u8>()) {
        let cause = match idx % 3 {
            0 => Cause::KeyCompromise,
            1 => Cause::ServerTakeover,
            _ => Cause::Indeterminate,
        };
        match cause {
            Cause::KeyCompromise => {
                prop_assert!(!cause.server_hostile());
                prop_assert_eq!(cause.label(), "key_compromise");
            }
            Cause::ServerTakeover => {
                prop_assert!(cause.server_hostile());
                prop_assert_eq!(cause.label(), "server_takeover");
            }
            Cause::Indeterminate => {
                prop_assert!(cause.server_hostile());
                prop_assert_eq!(cause.label(), "indeterminate");
            }
        }

        let window = if idx % 2 == 0 { Window::Prior } else { Window::Suspect };
        prop_assert_eq!(
            window.label(),
            if matches!(window, Window::Prior) { "prior" } else { "suspect" }
        );

        let refusal = match idx % 3 {
            0 => Refusal::RevokedKey,
            1 => Refusal::DisabledPeer,
            _ => Refusal::HostileLineage,
        };
        match refusal {
            Refusal::RevokedKey => prop_assert_eq!(refusal.label(), "revoked_key"),
            Refusal::DisabledPeer => prop_assert_eq!(refusal.label(), "disabled_peer"),
            Refusal::HostileLineage => prop_assert_eq!(refusal.label(), "hostile_lineage"),
        }
    }

    #[test]
    fn enroll_server_and_duplicate_rejection_preserve_counts(
        server in "[a-z0-9._-]{1,24}",
        key in any::<[u8; 32]>(),
        at in 0_u64..10_000,
    ) {
        let mut responder = TakeoverResponder::new();
        prop_assert_eq!(responder.server_count(), 0);
        prop_assert_eq!(responder.incident_count(), 0);
        prop_assert!(!responder.is_server_enrolled(&server));

        responder
            .enroll_server(&server, key, at)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        prop_assert_eq!(responder.server_count(), 1);
        prop_assert!(responder.is_server_enrolled(&server));
        prop_assert!(responder.lineage(&server).is_some());

        let dup = responder.enroll_server(&server, key, at);
        prop_assert_eq!(dup, Err(TakeoverError::DuplicateServer(server)));
    }

    #[test]
    fn takeover_and_undetermined_partition_prior_vs_suspect_by_local_admission_time(
        server in "[a-z0-9_-]{1,16}",
        key in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        prior_at in 1_u64..1_000,
        gap_to_suspected in 1_u64..1_000,
        gap_to_detected in 1_u64..1_000,
        backdated_claim in 0_u64..500,
        is_undetermined in any::<bool>(),
    ) {
        let suspected_from = prior_at + gap_to_suspected;
        let detected_at = suspected_from + gap_to_detected;

        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server(&server, key, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;

        responder
            .admit("rec-prior", obj_prior, key, &server, prior_at, Some(detected_at), vec![1, 2])
            .map_err(|err| TestCaseError::fail(format!("admit prior failed: {err:?}")))?;
        responder
            .admit(
                "rec-suspect",
                obj_suspect,
                key,
                &server,
                suspected_from,
                Some(backdated_claim),
                vec![3, 4],
            )
            .map_err(|err| TestCaseError::fail(format!("admit suspect failed: {err:?}")))?;

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: server.clone(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        prop_assert!(!blast.is_empty());
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert_eq!(
            blast.object_count(),
            if obj_prior == obj_suspect { 1 } else { 2 }
        );
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 1);

        let incident = responder
            .incident("inc-1")
            .ok_or_else(|| TestCaseError::fail("incident missing after declare"))?;
        prop_assert!(incident.peer_disabled);
        prop_assert!(incident.cause.server_hostile());
        prop_assert!(incident.touches(&key, &server));
        prop_assert!(responder.decision(&key, &server, detected_at).is_err());
    }

    #[test]
    fn key_compromise_revokes_only_leaked_key_and_rejects_empty_or_foreign_keys(
        server in "[a-z0-9_-]{1,16}",
        leaked_key in any::<[u8; 32]>(),
        foreign_key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        suspected_from in 10_u64..1_000,
        delta in 0_u64..1_000,
    ) {
        prop_assume!(leaked_key != foreign_key && leaked_key != other_key);
        let detected_at = suspected_from + delta;

        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server(&server, leaked_key, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;

        let empty_err = responder.declare(
            Declaration {
                incident_id: "inc-empty".to_owned(),
                server: server.clone(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::new(),
                },
                suspected_from,
            },
            detected_at,
        );
        prop_assert_eq!(empty_err, Err(TakeoverError::NoKeys));

        let mut foreign_set = BTreeSet::new();
        foreign_set.insert(foreign_key);
        let foreign_err = responder.declare(
            Declaration {
                incident_id: "inc-foreign".to_owned(),
                server: server.clone(),
                kind: IncidentKind::KeyCompromise { keys: foreign_set },
                suspected_from,
            },
            detected_at,
        );
        prop_assert_eq!(foreign_err, Err(TakeoverError::KeyNotInLineage(foreign_key)));

        let mut leaked_set = BTreeSet::new();
        leaked_set.insert(leaked_key);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-key".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::KeyCompromise { keys: leaked_set },
                    suspected_from,
                },
                detected_at,
            )
            .map_err(|err| TestCaseError::fail(format!("key compromise declare failed: {err:?}")))?;

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert_eq!(responder.hostile_incident_count(), 0);
        prop_assert_eq!(
            responder.decision(&leaked_key, &server, detected_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(responder.decision(&other_key, &server, detected_at), Ok(()));
    }

    #[test]
    fn suspicion_after_detection_and_duplicate_incident_id_fail_closed(
        server in "[a-z0-9_-]{1,16}",
        key in any::<[u8; 32]>(),
        detected_at in 0_u64..10_000,
        overshoot in 1_u64..1_000,
    ) {
        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server(&server, key, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;

        let future_suspicion = responder.declare(
            Declaration {
                incident_id: "inc-future".to_owned(),
                server: server.clone(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: detected_at + overshoot,
            },
            detected_at,
        );
        prop_assert_eq!(future_suspicion, Err(TakeoverError::SuspicionAfterDetection));

        responder
            .declare(
                Declaration {
                    incident_id: "inc-dup".to_owned(),
                    server: server.clone(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: detected_at,
                },
                detected_at,
            )
            .map_err(|err| TestCaseError::fail(format!("first declare failed: {err:?}")))?;

        let dup = responder.declare(
            Declaration {
                incident_id: "inc-dup".to_owned(),
                server,
                kind: IncidentKind::ServerTakeover,
                suspected_from: detected_at,
            },
            detected_at,
        );
        prop_assert_eq!(dup, Err(TakeoverError::DuplicateIncident("inc-dup".to_owned())));
    }
}
