//! Property-based audit suite for `id-sync` slice B28 (`b28_takeover_response`).
//!
//! Covers server enrollment and key rotation, immediate revocation on incident
//! declaration, blast-radius window partitioning (`Prior` vs `Suspect`),
//! hostile-lineage refusal across rotated keys, and error-path validation
//! (Refs #10232).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
#[allow(dead_code)]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
#[allow(dead_code)]
mod b02_key_revocation;

#[path = "../src/federation/slices/b28_takeover_response.rs"]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b28_takeover_response::{
    Cause, Declaration, IncidentKind, KeyBytes, ObjectId, Refusal, TakeoverError,
    TakeoverResponder, Window,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn pubkey(seed: u8) -> KeyBytes {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

const fn obj(n: u8) -> ObjectId {
    [0xC0 | n; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn enrollment_rotation_and_error_paths(
        enroll_at in 100_u64..1_000,
        rot_delta in 10_u64..500,
        overlap in 0_u64..200,
    ) {
        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled("srv-a"));

        let k1 = pubkey(1);
        let k2 = pubkey(2);
        resp.enroll_server("srv-a", k1, enroll_at).unwrap();
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));
        prop_assert!(resp.lineage("srv-a").is_some());

        // Duplicate server enrollment is refused.
        prop_assert_eq!(
            resp.enroll_server("srv-a", k2, enroll_at + 1),
            Err(TakeoverError::DuplicateServer("srv-a".to_string()))
        );

        // Rotating unknown server fails.
        prop_assert_eq!(
            resp.rotate("missing", k2, enroll_at + rot_delta, overlap),
            Err(TakeoverError::UnknownServer("missing".to_string()))
        );

        resp.rotate("srv-a", k2, enroll_at + rot_delta, overlap).unwrap();
        prop_assert_eq!(resp.decision(&k2, "srv-a", enroll_at + rot_delta), Ok(()));
    }

    #[test]
    fn server_takeover_revokes_entire_lineage_and_partitions_blast_radius(
        prior_count in 0_usize..5,
        suspect_count in 0_usize..5,
        suspected_from in 1_200_u64..1_500,
    ) {
        let mut resp = TakeoverResponder::new();
        let k1 = pubkey(11);
        let k2 = pubkey(12);
        resp.enroll_server("srv-1", k1, 1_000).unwrap();
        resp.rotate("srv-1", k2, 1_100, 500).unwrap();

        let mut expected_prior = BTreeSet::new();
        let mut expected_suspect = BTreeSet::new();

        for i in 0..prior_count {
            let rid = format!("prior-{i}");
            let at = 1_100 + u64::try_from(i).unwrap();
            resp.admit(&rid, obj(u8::try_from(i).unwrap()), k1, "srv-1", at, None, vec![1])
                .unwrap();
            expected_prior.insert(rid);
        }

        for i in 0..suspect_count {
            let rid = format!("suspect-{i}");
            let at = suspected_from + u64::try_from(i).unwrap();
            resp.admit(&rid, obj(u8::try_from(i + 10).unwrap()), k2, "srv-1", at, None, vec![2])
                .unwrap();
            expected_suspect.insert(rid);
        }

        let declare_at = suspected_from + 100;
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-takeover".to_string(),
                    server: "srv-1".to_string(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                declare_at,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::ServerTakeover);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(blast.cause.label(), "server_takeover");
        prop_assert_eq!(blast.in_window(Window::Prior), expected_prior);
        prop_assert_eq!(blast.in_window(Window::Suspect), expected_suspect);
        prop_assert_eq!(blast.count_in_window(Window::Prior), prior_count);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), suspect_count);
        prop_assert_eq!(blast.record_count(), prior_count + suspect_count);
        prop_assert_eq!(blast.is_empty(), prior_count + suspect_count == 0);

        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        let radius = resp.blast_radius("inc-takeover");
        prop_assert_eq!(radius.as_ref(), Some(&blast));

        // After takeover, both keys and the server peer are immediately refused.
        prop_assert!(resp.decision(&k1, "srv-1", declare_at).is_err());
        prop_assert!(resp.decision(&k2, "srv-1", declare_at).is_err());
        prop_assert!(resp.decision(&k2, "relay-peer", declare_at).is_err());

        // Admitting new data under the hostile server fails with Refused(_).
        let post = resp.admit(
            "after-takeover",
            obj(99),
            k2,
            "srv-1",
            declare_at + 1,
            None,
            vec![3],
        );
        prop_assert!(matches!(post, Err(TakeoverError::Refused(_))));

        // Duplicate incident id is refused.
        let dup = resp.declare(
            Declaration {
                incident_id: "inc-takeover".to_string(),
                server: "srv-1".to_string(),
                kind: IncidentKind::ServerTakeover,
                suspected_from,
            },
            declare_at + 5,
        );
        prop_assert_eq!(
            dup,
            Err(TakeoverError::DuplicateIncident("inc-takeover".to_string()))
        );
    }

    #[test]
    fn key_compromise_isolates_leaked_key_and_validates_inputs(
        suspected_from in 1_100_u64..1_400,
    ) {
        let mut resp = TakeoverResponder::new();
        let k1 = pubkey(21);
        let k2 = pubkey(22);
        let stranger = pubkey(99);
        resp.enroll_server("srv-2", k1, 1_000).unwrap();
        resp.rotate("srv-2", k2, 1_050, 500).unwrap();

        // Empty key set -> NoKeys.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-empty".to_string(),
                    server: "srv-2".to_string(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from,
                },
                suspected_from + 10,
            ),
            Err(TakeoverError::NoKeys)
        );

        // Key not in lineage -> KeyNotInLineage.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-key".to_string(),
                    server: "srv-2".to_string(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::from([stranger]),
                    },
                    suspected_from,
                },
                suspected_from + 10,
            ),
            Err(TakeoverError::KeyNotInLineage(stranger))
        );

        // Suspicion after detection -> SuspicionAfterDetection.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-time".to_string(),
                    server: "srv-2".to_string(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: suspected_from + 50,
                },
                suspected_from,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Valid KeyCompromise on k1 only: k1 is revoked, k2 remains usable, server not hostile.
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-k1".to_string(),
                    server: "srv-2".to_string(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::from([k1]),
                    },
                    suspected_from,
                },
                suspected_from + 10,
            )
            .unwrap();
        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(
            resp.decision(&k1, "srv-2", suspected_from + 10),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(resp.decision(&k2, "srv-2", suspected_from + 10), Ok(()));
    }
}
