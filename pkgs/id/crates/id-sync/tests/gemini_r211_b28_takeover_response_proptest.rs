//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`
//! (slice B28, Refs #10232, Refs #9110).
//!
//! Covers server enrollment and duplicate/unknown server errors, incident
//! declaration validation (`NoKeys`, `KeyNotInLineage`, `SuspicionAfterDetection`,
//! `DuplicateIncident`), takeover vs. undetermined vs. key-compromise response
//! semantics (revoking keys, disabling peers, blocking post-takeover rotated
//! keys via `HostileLineage`), blast-radius window partitioning by local
//! `admitted_at` (ignoring arbitrary `issuer_claimed_at`), and telemetry labels.

use std::collections::BTreeSet;

use id_sync::federation::slices::b02_key_revocation::HistoricalValidity;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn enrollment_and_validation_errors_fail_closed(
        k1 in any::<[u8; 32]>(),
        k_outside in any::<[u8; 32]>(),
        t_enroll in 0u64..100_000,
        t_detect in 0u64..100_000,
        future_delta in 1u64..10_000,
    ) {
        prop_assume!(k1 != k_outside);
        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled("srv-a"));

        // Unknown server declaration fails.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-missing".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t_detect,
                },
                t_detect,
            ),
            Err(TakeoverError::UnknownServer("srv-a".to_owned()))
        );

        resp.enroll_server("srv-a", k1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e:?}")))?;
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));

        // Duplicate server fails.
        prop_assert_eq!(
            resp.enroll_server("srv-a", k_outside, t_enroll),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );

        // Suspicion after detection fails.
        let future_suspect = t_detect.saturating_add(future_delta);
        if future_suspect > t_detect {
            prop_assert_eq!(
                resp.declare(
                    Declaration {
                        incident_id: "inc-future".to_owned(),
                        server: "srv-a".to_owned(),
                        kind: IncidentKind::ServerTakeover,
                        suspected_from: future_suspect,
                    },
                    t_detect,
                ),
                Err(TakeoverError::SuspicionAfterDetection)
            );
        }

        // KeyCompromise with empty key set fails.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: t_detect,
                },
                t_detect,
            ),
            Err(TakeoverError::NoKeys)
        );

        // KeyCompromise with key outside lineage fails.
        let mut outside_set = BTreeSet::new();
        outside_set.insert(k_outside);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-outside".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: outside_set },
                    suspected_from: t_detect,
                },
                t_detect,
            ),
            Err(TakeoverError::KeyNotInLineage(k_outside))
        );
        prop_assert_eq!(resp.incident_count(), 0);
    }

    #[test]
    fn key_compromise_revokes_only_named_key_and_keeps_server_enabled(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        t_enroll in 10u64..10_000,
        rot_delta in 1u64..1_000,
    ) {
        prop_assume!(k1 != k2);
        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", k1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e:?}")))?;
        let t_rot = t_enroll.saturating_add(rot_delta);
        resp.rotate("srv-honest", k2, t_rot, 50)
            .map_err(|e| TestCaseError::fail(format!("rotate failed: {e:?}")))?;

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let t_detect = t_rot.saturating_add(10);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: t_enroll,
                },
                t_detect,
            )
            .map_err(|e| TestCaseError::fail(format!("declare failed: {e:?}")))?;

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);

        // Leaked key is refused; rotated clean key on the same peer is still allowed.
        prop_assert_eq!(
            resp.decision(&k1, "srv-honest", t_detect),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(resp.decision(&k2, "srv-honest", t_detect), Ok(()));
    }

    #[test]
    fn takeover_and_undetermined_disable_peer_and_block_future_rotated_keys(
        k1 in any::<[u8; 32]>(),
        k_later in any::<[u8; 32]>(),
        is_undetermined in any::<bool>(),
        t_enroll in 10u64..10_000,
    ) {
        prop_assume!(k1 != k_later);
        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-bad", k1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e:?}")))?;

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let expected_cause = if is_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };

        let t_detect = t_enroll.saturating_add(100);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind,
                    suspected_from: t_enroll,
                },
                t_detect,
            )
            .map_err(|e| TestCaseError::fail(format!("declare failed: {e:?}")))?;

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);

        // Original key is revoked.
        prop_assert_eq!(
            resp.decision(&k1, "other-peer", t_detect),
            Err(Refusal::RevokedKey)
        );
        // Any unrelated key supplied by the disabled server is refused as DisabledPeer.
        prop_assert_eq!(
            resp.decision(&k_later, "srv-bad", t_detect),
            Err(Refusal::DisabledPeer)
        );

        // Even if the server later rotates to k_later, k_later is refused via HostileLineage.
        let t_later = t_detect.saturating_add(10);
        resp.rotate("srv-bad", k_later, t_later, 50)
            .map_err(|e| TestCaseError::fail(format!("rotate failed: {e:?}")))?;
        prop_assert_eq!(
            resp.decision(&k_later, "other-peer", t_later),
            Err(Refusal::HostileLineage)
        );
    }

    #[test]
    fn blast_radius_partitions_by_local_admitted_at_ignoring_claimed_time(
        k1 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        t_prior in 10u64..1_000,
        gap in 1u64..1_000,
        suspect_extra in 0u64..1_000,
        claimed_a in proptest::option::of(any::<u64>()),
        claimed_b in proptest::option::of(any::<u64>()),
    ) {
        let suspected_from = t_prior.saturating_add(gap);
        let t_suspect = suspected_from.saturating_add(suspect_extra);
        let t_detect = t_suspect.saturating_add(10);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-x", k1, 0)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e:?}")))?;

        resp.admit("rec-prior", obj_prior, k1, "srv-x", t_prior, claimed_a, b"a".to_vec())
            .map_err(|e| TestCaseError::fail(format!("admit prior failed: {e:?}")))?;
        resp.admit("rec-suspect", obj_suspect, k1, "srv-x", t_suspect, claimed_b, b"b".to_vec())
            .map_err(|e| TestCaseError::fail(format!("admit suspect failed: {e:?}")))?;

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-part".to_owned(),
                    server: "srv-x".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                t_detect,
            )
            .map_err(|e| TestCaseError::fail(format!("declare failed: {e:?}")))?;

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
        prop_assert_eq!(
            resp.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // Duplicate incident id fails cleanly.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-part".to_owned(),
                    server: "srv-x".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                t_detect,
            ),
            Err(TakeoverError::DuplicateIncident("inc-part".to_owned()))
        );
    }

    #[test]
    fn telemetry_labels_are_stable_and_non_empty(_unit in Just(())) {
        for cause in [Cause::KeyCompromise, Cause::ServerTakeover, Cause::Indeterminate] {
            prop_assert!(!cause.label().is_empty());
        }
        for window in [Window::Prior, Window::Suspect] {
            prop_assert!(!window.label().is_empty());
        }
        for refusal in [Refusal::RevokedKey, Refusal::DisabledPeer, Refusal::HostileLineage] {
            prop_assert!(!refusal.label().is_empty());
        }
    }
}
