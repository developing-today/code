//! Property-based audit suite for `id-sync` slice B28 (`b28_takeover_response`).
//!
//! Verifies blast-radius window partitioning (`Prior` vs `Suspect`) independent of
//! signer-claimed timestamps, `ServerTakeover`/`Undetermined` vs `KeyCompromise`
//! post-incident rotation and revalidation boundaries, and declaration error guardrails
//! (Refs #10232, #4406).

use std::collections::BTreeSet;

use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn make_key(tag: u8, mut base: [u8; 32]) -> [u8; 32] {
    base[0] = tag;
    base
}

proptest! {
    #[test]
    fn prop_blast_radius_partitions_prior_and_suspect_windows(
        suspected_from in 100u64..1_000,
        detect_delta in 0u64..500,
        prior_count in 1usize..=6,
        suspect_count in 1usize..=6,
        cause_variant in 0u8..=2,
        key_seed in any::<[u8; 32]>(),
    ) {
        let mut resp = TakeoverResponder::new();
        let key_a = make_key(1, key_seed);
        let now = suspected_from + detect_delta;

        let enroll_res = resp.enroll_server("srv-alpha", key_a, 10);
        prop_assert!(enroll_res.is_ok());

        for i in 0..prior_count {
            let rec_id = format!("prior-{i}");
            let mut obj_id = [0u8; 32];
            obj_id[0] = 0x10;
            obj_id[1] = u8::try_from(i).unwrap_or(0);
            let admitted_at = suspected_from - 1 - u64::try_from(i).unwrap_or(0);
            // Supply a forward-dated signer claim to prove admission time alone governs windowing.
            let claimed_at = Some(now + 10_000);
            let admit_res = resp.admit(
                &rec_id,
                obj_id,
                key_a,
                "srv-alpha",
                admitted_at,
                claimed_at,
                vec![1, 2, 3],
            );
            prop_assert!(admit_res.is_ok());
        }

        for i in 0..suspect_count {
            let rec_id = format!("suspect-{i}");
            let mut obj_id = [0u8; 32];
            obj_id[0] = 0x20;
            obj_id[1] = u8::try_from(i).unwrap_or(0);
            let offset = if detect_delta == 0 {
                0
            } else {
                u64::try_from(i).unwrap_or(0) % (detect_delta + 1)
            };
            let admitted_at = suspected_from + offset;
            // Supply a backdated signer claim to prove signer timestamps cannot escape quarantine.
            let claimed_at = Some(1);
            let admit_res = resp.admit(
                &rec_id,
                obj_id,
                key_a,
                "srv-alpha",
                admitted_at,
                claimed_at,
                vec![4, 5, 6],
            );
            prop_assert!(admit_res.is_ok());
        }

        let (kind, expected_cause) = match cause_variant {
            0 => {
                let mut keys = BTreeSet::new();
                keys.insert(key_a);
                (IncidentKind::KeyCompromise { keys }, Cause::KeyCompromise)
            }
            1 => (IncidentKind::ServerTakeover, Cause::ServerTakeover),
            _ => (IncidentKind::Undetermined, Cause::Indeterminate),
        };

        let blast_res = resp.declare(
            Declaration {
                incident_id: "inc-r136-1".to_owned(),
                server: "srv-alpha".to_owned(),
                kind,
                suspected_from,
            },
            now,
        );
        let Ok(blast) = blast_res else {
            return Err(TestCaseError::fail("expected incident declaration to succeed"));
        };

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert_eq!(blast.cause.server_hostile(), cause_variant != 0);
        prop_assert_eq!(blast.record_count(), prior_count + suspect_count);
        prop_assert_eq!(blast.object_count(), prior_count + suspect_count);
        prop_assert!(!blast.is_empty());
        prop_assert_eq!(blast.count_in_window(Window::Prior), prior_count);
        prop_assert_eq!(blast.in_window(Window::Prior).len(), prior_count);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), suspect_count);
        prop_assert_eq!(blast.in_window(Window::Suspect).len(), suspect_count);
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), usize::from(cause_variant != 0));

        for (rec_id, exposure) in &blast.records {
            prop_assert_eq!(
                resp.historical_validity(rec_id),
                Some(HistoricalValidity::Indeterminate)
            );
            match exposure.window {
                Window::Prior => {
                    prop_assert!(exposure.admitted_at < suspected_from);
                    prop_assert!(matches!(exposure.status, RecordStatus::Flagged { .. }), "expected RecordStatus::Flagged");
                }
                Window::Suspect => {
                    prop_assert!(exposure.admitted_at >= suspected_from);
                    prop_assert!(matches!(exposure.status, RecordStatus::Quarantined { .. }), "expected RecordStatus::Quarantined");
                }
            }
        }

        prop_assert_eq!(
            resp.decision(&key_a, "srv-alpha", now),
            Err(Refusal::RevokedKey)
        );
    }

    #[test]
    fn prop_takeover_vs_key_compromise_rotation_and_revalidation(
        t_enroll in 10u64..100,
        admit_offset in 10u64..60,
        declare_offset in 0u64..60,
        is_takeover in any::<bool>(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let mut resp = TakeoverResponder::new();
        let key_1 = make_key(1, key_seed);
        let key_2 = make_key(2, key_seed);
        let key_3 = make_key(3, key_seed);

        let t_rot_1 = t_enroll + 5;
        let t_admit = t_enroll + admit_offset;
        let t_declare = t_admit + declare_offset;
        let t_rot_2 = t_declare + 5;

        prop_assert!(resp.enroll_server("srv-beta", key_1, t_enroll).is_ok());
        prop_assert!(resp.rotate("srv-beta", key_2, t_rot_1, 10).is_ok());
        prop_assert!(resp
            .admit(
                "rec-1",
                [0xAAu8; 32],
                key_1,
                "srv-beta",
                t_admit,
                None,
                b"signed-payload".to_vec(),
            )
            .is_ok());

        let kind = if is_takeover {
            IncidentKind::ServerTakeover
        } else {
            let mut keys = BTreeSet::new();
            keys.insert(key_1);
            IncidentKind::KeyCompromise { keys }
        };

        prop_assert!(resp
            .declare(
                Declaration {
                    incident_id: "inc-r136-2".to_owned(),
                    server: "srv-beta".to_owned(),
                    kind,
                    suspected_from: t_admit,
                },
                t_declare,
            )
            .is_ok(), "expected the asserted condition to hold");

        prop_assert_eq!(
            resp.decision(&key_1, "srv-beta", t_declare),
            Err(Refusal::RevokedKey)
        );

        if is_takeover {
            prop_assert_eq!(
                resp.decision(&key_2, "srv-beta", t_declare),
                Err(Refusal::RevokedKey)
            );
            prop_assert!(resp.rotate("srv-beta", key_3, t_rot_2, 10).is_ok());
            // Even when relayed by a different peer, a key enrolled later in a hostile lineage is refused.
            prop_assert_eq!(
                resp.decision(&key_3, "relay-neutral", t_rot_2),
                Err(Refusal::HostileLineage)
            );
            // No key from the hostile server's lineage may attest for touched records.
            prop_assert_eq!(
                resp.revalidate(
                    "rec-1",
                    &RevalidationEvidence::Reattested {
                        key: key_3,
                        signature: [0u8; 64],
                    },
                    t_rot_2 + 1,
                ),
                Err(TakeoverError::AttestingKeyInHostileLineage)
            );
        } else {
            // Honest server with a single leaked key retains its unrevoked rotated key.
            prop_assert_eq!(resp.decision(&key_2, "srv-beta", t_declare), Ok(()));
        }

        // Independent good-through witness covering admission clears the record to Valid.
        let reval = resp.revalidate(
            "rec-1",
            &RevalidationEvidence::WitnessedGoodThrough { through: t_admit },
            t_declare + 20,
        );
        prop_assert_eq!(reval, Ok(RevalidationMethod::IndependentWitness));
        prop_assert_eq!(
            resp.historical_validity("rec-1"),
            Some(HistoricalValidity::Valid)
        );
    }

    #[test]
    fn prop_declaration_guardrails_reject_invalid_inputs(
        now in 10u64..10_000,
        future_delta in 1u64..1_000,
        key_seed in any::<[u8; 32]>(),
    ) {
        let mut resp = TakeoverResponder::new();
        let enrolled_key = make_key(1, key_seed);
        let rogue_key = make_key(2, key_seed);

        prop_assert!(resp.enroll_server("srv-guard", enrolled_key, 1).is_ok());
        prop_assert_eq!(
            resp.enroll_server("srv-guard", rogue_key, 2),
            Err(TakeoverError::DuplicateServer("srv-guard".to_owned()))
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-future".to_owned(),
                    server: "srv-guard".to_owned(),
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
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-guard".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(rogue_key);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-rogue".to_owned(),
                    server: "srv-guard".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: bad_keys },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(rogue_key))
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-unknown".to_owned(),
                    server: "srv-missing".to_owned(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );
    }
}
