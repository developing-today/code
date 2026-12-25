//! Property-based audit suite for `id_sync::federation::slices::b28_takeover_response`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers server enrollment and rotation, admission and blast-radius window
//! partitioning (`Window::Prior` vs `Window::Suspect`), `KeyCompromise` vs
//! `ServerTakeover` / `Undetermined` (`Cause::server_hostile`) revocation and
//! peer-disablement invariants, post-takeover `Refusal::HostileLineage`
//! rejection of newly rotated keys, and all `TakeoverError` validation guards.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_compromise_partitions_blast_radius_and_revokes_only_leaked_key(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        obj_clean in any::<[u8; 32]>(),
        t_enroll in 10u64..=10_000u64,
        dt_prior in 1u64..=500u64,
        dt_suspect in 1u64..=500u64,
        dt_detect in 1u64..=500u64,
    ) {
        prop_assume!(k1 != k2);
        let t_prior = t_enroll.saturating_add(dt_prior);
        let t_rotate = t_prior.saturating_add(1);
        let t_suspected = t_rotate.saturating_add(dt_suspect);
        let t_detect = t_suspected.saturating_add(dt_detect);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-a", k1, t_enroll).unwrap();
        resp.rotate("srv-a", k2, t_rotate, 10_000).unwrap();
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));

        // Admit one record before suspected_from, one at/after suspected_from under k1,
        // and one under uncompromised k2.
        resp.admit("rec-prior", obj_prior, k1, "srv-a", t_prior, None, b"p".to_vec())
            .unwrap();
        resp.admit("rec-suspect", obj_suspect, k1, "srv-a", t_suspected, None, b"s".to_vec())
            .unwrap();
        resp.admit("rec-clean", obj_clean, k2, "srv-a", t_suspected, None, b"c".to_vec())
            .unwrap();

        let leaked: BTreeSet<[u8; 32]> = [k1].into();
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: t_suspected,
                },
                t_detect,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(!blast.records.contains_key("rec-clean"));
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);

        // Leaked key k1 is refused; uncompromised k2 on honest srv-a is still allowed.
        prop_assert_eq!(resp.decision(&k1, "srv-a", t_detect), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-a", t_detect), Ok(()));

        // Re-querying blast_radius returns the exact same result.
        prop_assert_eq!(resp.blast_radius("inc-1"), Some(blast));
    }

    #[test]
    fn server_takeover_and_undetermined_mark_hostile_and_refuse_all_keys(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        is_undetermined in any::<bool>(),
        t0 in 10u64..=10_000u64,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);
        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-hostile", k1, t0).unwrap();
        resp.rotate("srv-hostile", k2, t0 + 10, 500).unwrap();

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
                    suspected_from: t0 + 5,
                },
                t0 + 20,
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

        let inc = resp.incident("inc-hostile").unwrap();
        prop_assert!(inc.peer_disabled);
        prop_assert!(inc.touches(&k1, "srv-hostile"));
        prop_assert!(inc.touches(&k2, "srv-hostile"));

        // Both prior keys are revoked/disabled; even a newly rotated key k3 is refused.
        prop_assert!(resp.decision(&k1, "srv-hostile", t0 + 25).is_err());
        prop_assert!(resp.decision(&k2, "srv-hostile", t0 + 25).is_err());
        resp.rotate("srv-hostile", k3, t0 + 25, 100).unwrap();
        prop_assert_eq!(
            resp.decision(&k3, "other-relay", t0 + 30),
            Err(Refusal::HostileLineage)
        );
    }
}

#[test]
fn declaration_and_enrollment_validation_guards() {
    let mut resp = TakeoverResponder::new();
    let k1 = [1u8; 32];
    let k_foreign = [9u8; 32];

    // Duplicate server rejected.
    resp.enroll_server("srv-1", k1, 10).unwrap();
    assert_eq!(
        resp.enroll_server("srv-1", [2u8; 32], 20),
        Err(TakeoverError::DuplicateServer("srv-1".to_owned()))
    );

    // Unknown server rejected on rotate and declare.
    assert_eq!(
        resp.rotate("missing", [2u8; 32], 20, 5),
        Err(TakeoverError::UnknownServer("missing".to_owned()))
    );

    // Empty KeyCompromise rejected with NoKeys.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "i-empty".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::new(),
                },
                suspected_from: 10,
            },
            20,
        ),
        Err(TakeoverError::NoKeys)
    );

    // Key outside lineage rejected with KeyNotInLineage.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "i-foreign".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::KeyCompromise {
                    keys: [k_foreign].into(),
                },
                suspected_from: 10,
            },
            20,
        ),
        Err(TakeoverError::KeyNotInLineage(k_foreign))
    );

    // suspected_from > now rejected with SuspicionAfterDetection.
    assert_eq!(
        resp.declare(
            Declaration {
                incident_id: "i-future".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: 30,
            },
            20,
        ),
        Err(TakeoverError::SuspicionAfterDetection)
    );

    // Labels are non-empty stable strings.
    assert_eq!(Cause::KeyCompromise.label(), "key_compromise");
    assert_eq!(Cause::ServerTakeover.label(), "server_takeover");
    assert_eq!(Cause::Indeterminate.label(), "indeterminate");
    assert_eq!(Window::Prior.label(), "prior");
    assert_eq!(Window::Suspect.label(), "suspect");
    assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");
}
