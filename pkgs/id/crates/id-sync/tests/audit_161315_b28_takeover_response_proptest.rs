//! Property-based audit suite for `id_sync::federation::slices::b28_takeover_response` (#10232).
//!
//! Covers:
//! - KeyCompromise revokes only named lineage keys and leaves other server keys usable.
//! - ServerTakeover and Undetermined disable the peer, revoke all lineage keys, and
//!   reject post-incident rotated keys via `Refusal::HostileLineage`.
//! - `BlastRadius` partitions touched records strictly by local `admitted_at` against
//!   `suspected_from`, ignoring arbitrary `issuer_claimed_at` values, and marks touched
//!   records `HistoricalValidity::Indeterminate`.
//! - Fail-closed validation errors leave responder state unchanged.
//!
//! Refs #10232.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b02_key_revocation::HistoricalValidity;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, KeyBytes, ObjectId, Refusal, TakeoverError,
    TakeoverResponder, Window,
};
use proptest::prelude::*;

fn make_bytes(tag: u8, seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[1] = seed;
    out[31] = tag.wrapping_mul(31).wrapping_add(seed);
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn key_compromise_scopes_revocation_and_blast_radius_by_admission_time(
        seed in any::<u8>(),
        t_prior in 10u64..500u64,
        gap in 1u64..500u64,
        suspect_offset in 0u64..500u64,
        claimed_prior in prop::option::of(any::<u64>()),
        claimed_suspect in prop::option::of(any::<u64>()),
    ) {
        let suspected_from = t_prior + gap;
        let t_suspect = suspected_from + suspect_offset;
        let now = t_suspect + 10;

        let k1: KeyBytes = make_bytes(1, seed);
        let k2: KeyBytes = make_bytes(2, seed);
        let obj1: ObjectId = make_bytes(10, seed);
        let obj2: ObjectId = make_bytes(11, seed);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-alpha", k1, 1).unwrap();
        resp.rotate("srv-alpha", k2, 2, 100).unwrap();

        resp.admit("rec-k1-prior", obj1, k1, "srv-alpha", t_prior, claimed_prior, vec![1]).unwrap();
        resp.admit("rec-k1-suspect", obj2, k1, "srv-alpha", t_suspect, claimed_suspect, vec![2]).unwrap();
        resp.admit("rec-k2-suspect", obj2, k2, "srv-alpha", t_suspect, claimed_suspect, vec![3]).unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let blast = resp.declare(
            Declaration {
                incident_id: "inc-kc-1".to_owned(),
                server: "srv-alpha".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from,
            },
            now,
        ).unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(blast.cause.label(), "key_compromise");
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-k1-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-k1-suspect"));
        prop_assert!(!blast.records.contains_key("rec-k2-suspect"));
        prop_assert_eq!(blast.object_count(), 2);
        prop_assert!(!blast.is_empty());

        prop_assert_eq!(
            resp.historical_validity("rec-k1-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-k1-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        prop_assert_eq!(resp.decision(&k1, "srv-alpha", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-alpha", now), Ok(()));
    }

    #[test]
    fn takeover_and_undetermined_block_peer_and_future_lineage_keys(
        seed in any::<u8>(),
        is_undetermined in any::<bool>(),
        suspected_from in 10u64..1_000u64,
        detect_delta in 0u64..1_000u64,
    ) {
        let now = suspected_from + detect_delta;
        let k1: KeyBytes = make_bytes(21, seed);
        let k2: KeyBytes = make_bytes(22, seed);
        let k3_after: KeyBytes = make_bytes(23, seed);
        let unrelated: KeyBytes = make_bytes(24, seed);
        let obj: ObjectId = make_bytes(30, seed);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-beta", k1, 1).unwrap();
        resp.rotate("srv-beta", k2, 2, 100).unwrap();
        resp.admit("rec-1", obj, k1, "srv-beta", suspected_from, Some(0), vec![9]).unwrap();
        resp.admit("rec-2", obj, k2, "srv-beta", suspected_from, Some(u64::MAX), vec![8]).unwrap();

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = resp.declare(
            Declaration {
                incident_id: "inc-hostile-1".to_owned(),
                server: "srv-beta".to_owned(),
                kind,
                suspected_from,
            },
            now,
        ).unwrap();

        let expected_cause = if is_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.object_count(), 1);

        let incident = resp.incident("inc-hostile-1").unwrap();
        prop_assert!(incident.peer_disabled);
        prop_assert!(incident.touches(&k1, "other-peer"));
        prop_assert!(incident.touches(&unrelated, "srv-beta"));

        prop_assert!(resp.decision(&k1, "srv-beta", now).is_err());
        prop_assert_eq!(resp.decision(&unrelated, "srv-beta", now), Err(Refusal::DisabledPeer));

        // Even if the hostile server enrolls a new key after the incident, HostileLineage blocks it.
        resp.rotate("srv-beta", k3_after, now + 1, 100).unwrap();
        prop_assert_eq!(
            resp.decision(&k3_after, "other-peer", now + 2),
            Err(Refusal::HostileLineage)
        );
        prop_assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");
        prop_assert_eq!(Window::Prior.label(), "prior");
        prop_assert_eq!(Window::Suspect.label(), "suspect");
    }

    #[test]
    fn validation_errors_fail_closed_without_mutating_incidents(
        seed in any::<u8>(),
        now in 10u64..10_000u64,
        future_delta in 1u64..1_000u64,
    ) {
        let k1: KeyBytes = make_bytes(41, seed);
        let foreign: KeyBytes = make_bytes(42, seed);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-gamma", k1, 1).unwrap();
        prop_assert_eq!(
            resp.enroll_server("srv-gamma", k1, 2),
            Err(TakeoverError::DuplicateServer("srv-gamma".to_owned()))
        );
        prop_assert_eq!(
            resp.rotate("missing", foreign, 3, 10),
            Err(TakeoverError::UnknownServer("missing".to_owned()))
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-bad-time".to_owned(),
                    server: "srv-gamma".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now + future_delta,
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-no-keys".to_owned(),
                    server: "srv-gamma".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(foreign);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-foreign".to_owned(),
                    server: "srv-gamma".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: bad_keys },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(foreign))
        );

        prop_assert_eq!(resp.incident_count(), 0);
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-gamma"));
    }
}
