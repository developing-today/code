//! Property-based tests for `federation::slices::b28_takeover_response`.
//!
//! Run 98 (`id-sync-audit-064822-b28-takeover-response-v1`) — strictly additive
//! invariants for `TakeoverResponder` server enrollment/rotation, `declare`
//! validation, immediate revocation on takeover vs. key compromise, and
//! admission-time-only `BlastRadius` window partitioning.
//! Refs #10232, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, KeyBytes, ObjectId, Refusal, TakeoverError,
    TakeoverResponder, Window,
};
use proptest::prelude::*;

fn bytes32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(19).wrapping_add(7);
    out
}

proptest! {
    #[test]
    fn enrollment_and_declaration_validation_errors(
        k1_seed in 0u8..128u8,
        foreign_seed in 128u8..=255u8,
        now in 10u64..10_000u64,
        future_delta in 1u64..1_000u64,
    ) {
        let k1: KeyBytes = bytes32(k1_seed);
        let foreign: KeyBytes = bytes32(foreign_seed);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled("srv-a"));

        resp.enroll_server("srv-a", k1, 0).unwrap();
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));

        // Duplicate server enrollment refused
        prop_assert_eq!(
            resp.enroll_server("srv-a", foreign, 1),
            Err(TakeoverError::DuplicateServer("srv-a".to_string()))
        );

        // Suspected start after detection refused
        let bad_time = Declaration {
            incident_id: "inc-time".to_string(),
            server: "srv-a".to_string(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: now.saturating_add(future_delta),
        };
        prop_assert_eq!(resp.declare(bad_time, now), Err(TakeoverError::SuspicionAfterDetection));

        // Unknown server refused
        let bad_srv = Declaration {
            incident_id: "inc-unk".to_string(),
            server: "srv-missing".to_string(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: now,
        };
        prop_assert_eq!(
            resp.declare(bad_srv, now),
            Err(TakeoverError::UnknownServer("srv-missing".to_string()))
        );

        // Empty key set in KeyCompromise refused
        let no_keys = Declaration {
            incident_id: "inc-nokeys".to_string(),
            server: "srv-a".to_string(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::new(),
            },
            suspected_from: now,
        };
        prop_assert_eq!(resp.declare(no_keys, now), Err(TakeoverError::NoKeys));

        // Foreign key not in server's lineage refused
        let bad_key = Declaration {
            incident_id: "inc-foreign".to_string(),
            server: "srv-a".to_string(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([foreign]),
            },
            suspected_from: now,
        };
        prop_assert_eq!(resp.declare(bad_key, now), Err(TakeoverError::KeyNotInLineage(foreign)));
        prop_assert_eq!(resp.incident_count(), 0);
    }

    #[test]
    fn hostile_takeover_revokes_all_keys_and_partitions_blast_radius_by_admission_time(
        k1_seed in 0u8..80u8,
        k2_seed in 80u8..160u8,
        suspected_from in 20u64..200u64,
        detect_delta in 0u64..100u64,
        use_undetermined in any::<bool>(),
        admit_times in prop::collection::vec(10u64..300u64, 1..=8),
    ) {
        let k1: KeyBytes = bytes32(k1_seed);
        let k2: KeyBytes = bytes32(k2_seed);
        let detected_at = suspected_from.saturating_add(detect_delta);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-a", k1, 0).unwrap();
        resp.rotate("srv-a", k2, 10, 5).unwrap();

        let mut exp_prior = 0usize;
        let mut exp_suspect = 0usize;
        for (i, &t) in admit_times.iter().enumerate() {
            let rec_id = format!("rec-{i}");
            let obj_id: ObjectId = bytes32(u8::try_from(i).unwrap_or(0));
            let key = if i % 2 == 0 { k1 } else { k2 };
            // Deliberately supply an adversarial issuer_claimed_at on the opposite side of suspected_from
            let fake_claimed = if t < suspected_from {
                Some(suspected_from.saturating_add(500))
            } else {
                Some(0)
            };
            resp.admit(&rec_id, obj_id, key, "srv-a", t, fake_claimed, vec![1, 2])
                .unwrap();
            if t < suspected_from {
                exp_prior += 1;
            } else {
                exp_suspect += 1;
            }
        }

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let decl = Declaration {
            incident_id: "inc-hostile".to_string(),
            server: "srv-a".to_string(),
            kind,
            suspected_from,
        };
        let radius = resp.declare(decl.clone(), detected_at).unwrap();
        prop_assert!(radius.cause.server_hostile());
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert_eq!(radius.record_count(), admit_times.len());
        prop_assert_eq!(radius.count_in_window(Window::Prior), exp_prior);
        prop_assert_eq!(radius.count_in_window(Window::Suspect), exp_suspect);
        prop_assert_eq!(
            radius.count_in_window(Window::Prior) + radius.count_in_window(Window::Suspect),
            radius.record_count()
        );
        prop_assert_eq!(resp.blast_radius("inc-hostile"), Some(radius));

        // Duplicate incident id is refused
        prop_assert_eq!(
            resp.declare(decl, detected_at),
            Err(TakeoverError::DuplicateIncident("inc-hostile".to_string()))
        );

        // Both keys and peer are immediately refused at detected_at
        prop_assert!(resp.decision(&k1, "srv-a", detected_at).is_err());
        prop_assert!(resp.decision(&k2, "srv-a", detected_at).is_err());
        prop_assert!(matches!(
            resp.admit("rec-post", bytes32(250), k2, "srv-a", detected_at, None, vec![9]),
            Err(TakeoverError::Refused(_))
        ));
    }

    #[test]
    fn key_compromise_revokes_only_leaked_key_and_preserves_honest_server(
        k1_seed in 0u8..80u8,
        k2_seed in 80u8..160u8,
        k_other_seed in 160u8..=255u8,
        now in 20u64..1_000u64,
    ) {
        let k1: KeyBytes = bytes32(k1_seed);
        let k2: KeyBytes = bytes32(k2_seed);
        let k_other: KeyBytes = bytes32(k_other_seed);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-a", k1, 0).unwrap();
        resp.rotate("srv-a", k2, 10, 5).unwrap();
        resp.enroll_server("srv-b", k_other, 0).unwrap();

        resp.admit("rec-a1", bytes32(1), k1, "srv-a", 15, None, vec![1]).unwrap();
        resp.admit("rec-a2", bytes32(2), k2, "srv-a", 16, None, vec![2]).unwrap();
        resp.admit("rec-b1", bytes32(3), k_other, "srv-b", 17, None, vec![3]).unwrap();

        let decl = Declaration {
            incident_id: "inc-leak".to_string(),
            server: "srv-a".to_string(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([k1]),
            },
            suspected_from: 12,
        };
        let radius = resp.declare(decl, now).unwrap();
        prop_assert_eq!(radius.cause, Cause::KeyCompromise);
        prop_assert!(!radius.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(radius.record_count(), 1);
        prop_assert!(radius.records.contains_key("rec-a1"));
        prop_assert!(!radius.records.contains_key("rec-a2"));
        prop_assert!(!radius.records.contains_key("rec-b1"));

        // Leaked key is revoked; uncompromised key and other server remain allowed
        prop_assert_eq!(resp.decision(&k1, "srv-a", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-a", now), Ok(()));
        prop_assert_eq!(resp.decision(&k_other, "srv-b", now), Ok(()));
        prop_assert_eq!(Window::Prior.label(), "prior");
        prop_assert_eq!(Window::Suspect.label(), "suspect");
        prop_assert_eq!(Refusal::RevokedKey.label(), "revoked_key");
    }
}
