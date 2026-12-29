#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, Incident, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8, salt: u8) -> [u8; 32] {
    let mut k = [seed; 32];
    k[0] = seed.wrapping_add(salt);
    k[31] = seed ^ salt.wrapping_mul(31);
    k
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_key_compromise_revokes_only_named_keys_and_preserves_honest_server(
        seed in 0u8..=250u8,
        enroll_at in 1u64..1000u64,
        rot_delta in 1u64..500u64,
        overlap in 1u64..500u64,
        prior_delta in 0u64..200u64,
        suspect_gap in 1u64..200u64,
        suspect_offset in 0u64..200u64,
        detect_offset in 0u64..200u64,
        backdated_claim in proptest::option::of(any::<u64>()),
    ) {
        let k1 = key_from_seed(seed, 1);
        let k2 = key_from_seed(seed, 2);
        prop_assume!(k1 != k2);

        let rot_at = enroll_at.saturating_add(rot_delta);
        let prior_at = rot_at.saturating_add(prior_delta);
        let suspected_from = prior_at.saturating_add(suspect_gap);
        let suspect_at = suspected_from.saturating_add(suspect_offset);
        let now = suspect_at.saturating_add(detect_offset);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", k1, enroll_at).unwrap();
        resp.rotate("srv-honest", k2, rot_at, overlap).unwrap();

        let obj_prior = key_from_seed(seed, 10);
        let obj_suspect = key_from_seed(seed, 11);
        let obj_clean = key_from_seed(seed, 12);

        resp.admit("rec-prior", obj_prior, k1, "srv-honest", prior_at, backdated_claim, vec![1, 2]).unwrap();
        resp.admit("rec-suspect", obj_suspect, k1, "srv-honest", suspect_at, backdated_claim, vec![3, 4]).unwrap();
        resp.admit("rec-clean", obj_clean, k2, "srv-honest", suspect_at, backdated_claim, vec![5, 6]).unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let br = resp.declare(
            Declaration {
                incident_id: "inc-kc".to_owned(),
                server: "srv-honest".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from,
            },
            now,
        ).unwrap();

        prop_assert_eq!(br.cause, Cause::KeyCompromise);
        prop_assert!(!br.cause.server_hostile());
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert!(!resp.incident("inc-kc").unwrap().peer_disabled);

        // Compromised key refused at/after suspected_from; honest rotated key still allowed.
        prop_assert_eq!(resp.decision(&k1, "srv-honest", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-honest", now), Ok(()));

        // Blast radius includes only k1 records, partitioned by local admitted_at.
        prop_assert_eq!(br.record_count(), 2);
        prop_assert!(!br.is_empty());
        prop_assert_eq!(br.count_in_window(Window::Prior), 1);
        prop_assert_eq!(br.count_in_window(Window::Suspect), 1);
        prop_assert_eq!(br.in_window(Window::Prior).len(), 1);
        prop_assert_eq!(br.in_window(Window::Suspect).len(), 1);
        prop_assert!(br.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(br.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(!br.records.contains_key("rec-clean"));
        prop_assert_eq!(br.object_count(), br.objects.len());

        let exp_prior = &br.records["rec-prior"];
        prop_assert!(matches!(exp_prior.status, RecordStatus::Flagged { .. }), "expected Flagged record status");
        let exp_suspect = &br.records["rec-suspect"];
        prop_assert!(matches!(exp_suspect.status, RecordStatus::Quarantined { .. }), "expected Quarantined record status");

        prop_assert_eq!(resp.historical_validity("rec-prior"), Some(HistoricalValidity::Indeterminate));
        prop_assert_eq!(resp.historical_validity("rec-suspect"), Some(HistoricalValidity::Indeterminate));
        prop_assert_eq!(resp.historical_validity("rec-clean"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn prop_takeover_and_undetermined_conflate_to_hostile_and_block_future_rotations(
        seed in 0u8..=250u8,
        is_undetermined in any::<bool>(),
        enroll_at in 1u64..500u64,
        rot_delta in 1u64..200u64,
        overlap in 1u64..200u64,
        suspected_offset in 0u64..200u64,
        detect_offset in 0u64..200u64,
        sig_byte in any::<u8>(),
    ) {
        let k1 = key_from_seed(seed, 3);
        let k2 = key_from_seed(seed, 4);
        let k3 = key_from_seed(seed, 5);
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let rot1_at = enroll_at.saturating_add(rot_delta);
        let suspected_from = rot1_at.saturating_add(suspected_offset);
        let now = suspected_from.saturating_add(detect_offset);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-bad", k1, enroll_at).unwrap();
        resp.rotate("srv-bad", k2, rot1_at, overlap).unwrap();
        resp.admit("rec-1", key_from_seed(seed, 20), k1, "srv-bad", rot1_at, Some(0), vec![9]).unwrap();
        resp.admit("rec-2", key_from_seed(seed, 21), k2, "srv-bad", now, Some(u64::MAX), vec![8]).unwrap();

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

        let br = resp.declare(
            Declaration {
                incident_id: "inc-hostile".to_owned(),
                server: "srv-bad".to_owned(),
                kind,
                suspected_from,
            },
            now,
        ).unwrap();

        prop_assert_eq!(br.cause, expected_cause);
        prop_assert!(br.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert_eq!(br.record_count(), 2);

        let inc = resp.incident("inc-hostile").unwrap();
        prop_assert!(inc.peer_disabled);
        prop_assert!(inc.keys.contains(&k1));
        prop_assert!(inc.keys.contains(&k2));

        // Even if the hostile server rotates to a brand-new key k3 later,
        // hostile lineage blocks admission/relay via another peer and blocks re-attestation.
        let rot2_at = now.saturating_add(10);
        resp.rotate("srv-bad", k3, rot2_at, overlap).unwrap();
        prop_assert_eq!(resp.decision(&k3, "other-peer", rot2_at), Err(Refusal::HostileLineage));
        prop_assert_eq!(
            resp.admit("rec-3", key_from_seed(seed, 22), k3, "other-peer", rot2_at, None, vec![7]),
            Err(TakeoverError::Refused(Refusal::HostileLineage))
        );

        let ev = RevalidationEvidence::Reattested {
            key: k3,
            signature: [sig_byte; 64],
        };
        prop_assert_eq!(
            resp.revalidate("rec-1", &ev, rot2_at),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }

    #[test]
    fn prop_witnessed_good_through_clears_only_when_covering_admission(
        seed in 0u8..=250u8,
        admitted_at in 10u64..1000u64,
        gap in 1u64..500u64,
        witness_through in 0u64..2000u64,
    ) {
        let k1 = key_from_seed(seed, 6);
        let suspected_from = admitted_at.saturating_add(gap);
        let now = suspected_from.saturating_add(10);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-w", k1, 1).unwrap();
        resp.admit("rec-w", key_from_seed(seed, 30), k1, "srv-w", admitted_at, None, vec![1, 2, 3]).unwrap();

        let mut keys = BTreeSet::new();
        keys.insert(k1);
        resp.declare(
            Declaration {
                incident_id: "inc-w".to_owned(),
                server: "srv-w".to_owned(),
                kind: IncidentKind::KeyCompromise { keys },
                suspected_from,
            },
            now,
        ).unwrap();

        prop_assert_eq!(resp.historical_validity("rec-w"), Some(HistoricalValidity::Indeterminate));
        let ev = RevalidationEvidence::WitnessedGoodThrough { through: witness_through };
        let res = resp.revalidate("rec-w", &ev, now);
        if witness_through >= admitted_at {
            prop_assert_eq!(res, Ok(RevalidationMethod::IndependentWitness));
            prop_assert_eq!(resp.historical_validity("rec-w"), Some(HistoricalValidity::Valid));
        } else {
            prop_assert!(matches!(res, Err(TakeoverError::Revocation(_))));
            prop_assert_eq!(resp.historical_validity("rec-w"), Some(HistoricalValidity::Indeterminate));
        }
    }

    #[test]
    fn prop_declaration_validation_rejects_invalid_inputs(
        seed in 0u8..=250u8,
        now in 10u64..1000u64,
        future_delta in 1u64..500u64,
    ) {
        let k1 = key_from_seed(seed, 7);
        let foreign = key_from_seed(seed, 8);
        prop_assume!(k1 != foreign);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-v", k1, 1).unwrap();

        // Duplicate server enrollment rejected.
        prop_assert_eq!(
            resp.enroll_server("srv-v", foreign, 2),
            Err(TakeoverError::DuplicateServer("srv-v".to_owned()))
        );
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-v"));
        prop_assert!(!resp.is_server_enrolled("srv-missing"));

        // Unknown server declaration rejected.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-unknown".to_owned(),
                    server: "srv-missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        // Suspicion after detection rejected.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-future".to_owned(),
                    server: "srv-v".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now.saturating_add(future_delta),
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Empty KeyCompromise rejected.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-v".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        // Foreign key outside lineage rejected.
        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(foreign);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-foreign".to_owned(),
                    server: "srv-v".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: bad_keys },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(foreign))
        );

        // None of the rejected declarations mutated incident_count.
        prop_assert_eq!(resp.incident_count(), 0);

        // Duplicate incident id rejected after a valid declaration.
        resp.declare(
            Declaration {
                incident_id: "inc-ok".to_owned(),
                server: "srv-v".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: now,
            },
            now,
        ).unwrap();
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-ok".to_owned(),
                    server: "srv-v".to_owned(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::DuplicateIncident("inc-ok".to_owned()))
        );
        prop_assert_eq!(resp.incident_count(), 1);
    }

    #[test]
    fn prop_issuer_claimed_at_never_alters_blast_radius_window(
        seed in 0u8..=250u8,
        admitted_at in 1u64..1000u64,
        suspected_from in 1u64..1000u64,
        claim_a in proptest::option::of(any::<u64>()),
        claim_b in proptest::option::of(any::<u64>()),
    ) {
        let k1 = key_from_seed(seed, 9);
        let now = admitted_at.max(suspected_from);

        let mut resp_a = TakeoverResponder::new();
        resp_a.enroll_server("srv-c", k1, 0).unwrap();
        resp_a.admit("rec-c", key_from_seed(seed, 40), k1, "srv-c", admitted_at, claim_a, vec![42]).unwrap();
        let br_a = resp_a.declare(
            Declaration {
                incident_id: "inc-c".to_owned(),
                server: "srv-c".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from,
            },
            now,
        ).unwrap();

        let mut resp_b = TakeoverResponder::new();
        resp_b.enroll_server("srv-c", k1, 0).unwrap();
        resp_b.admit("rec-c", key_from_seed(seed, 40), k1, "srv-c", admitted_at, claim_b, vec![42]).unwrap();
        let br_b = resp_b.declare(
            Declaration {
                incident_id: "inc-c".to_owned(),
                server: "srv-c".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from,
            },
            now,
        ).unwrap();

        let expected_window = if admitted_at >= suspected_from {
            Window::Suspect
        } else {
            Window::Prior
        };
        prop_assert_eq!(br_a.records["rec-c"].window, expected_window);
        prop_assert_eq!(br_b.records["rec-c"].window, expected_window);
        prop_assert_eq!(br_a.records["rec-c"].window, br_b.records["rec-c"].window);
    }

    #[test]
    fn prop_incident_touches_matches_key_or_disabled_peer(
        key_seed in any::<u8>(),
        query_seed in any::<u8>(),
        peer_disabled in any::<bool>(),
        same_peer in any::<bool>(),
    ) {
        let revoked_key = key_from_seed(key_seed, 1);
        let query_key = key_from_seed(query_seed, 1);
        let mut keys = BTreeSet::new();
        keys.insert(revoked_key);
        let incident = Incident {
            id: "inc-t".to_owned(),
            server: "srv-alpha".to_owned(),
            cause: if peer_disabled { Cause::ServerTakeover } else { Cause::KeyCompromise },
            keys,
            peer_disabled,
            suspected_from: 10,
            detected_at: 20,
        };
        let query_peer = if same_peer { "srv-alpha" } else { "srv-beta" };
        let expected = (query_key == revoked_key) || (peer_disabled && same_peer);
        prop_assert_eq!(incident.touches(&query_key, query_peer), expected);
    }

    #[test]
    fn prop_enum_labels_are_stable_nonempty_snake_case(_unit in Just(())) {
        let cause_labels = [
            Cause::KeyCompromise.label(),
            Cause::ServerTakeover.label(),
            Cause::Indeterminate.label(),
        ];
        let window_labels = [Window::Prior.label(), Window::Suspect.label()];
        let refusal_labels = [
            Refusal::RevokedKey.label(),
            Refusal::DisabledPeer.label(),
            Refusal::HostileLineage.label(),
        ];
        let all: Vec<&str> = cause_labels
            .into_iter()
            .chain(window_labels)
            .chain(refusal_labels)
            .collect();
        let unique: BTreeSet<&str> = all.iter().copied().collect();
        prop_assert_eq!(unique.len(), all.len());
        for label in all {
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
