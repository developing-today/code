//! Property-based tests for `id_sync::federation::slices::b28_takeover_response` (S1.83-S1.87).
//!
//! Covers:
//! 1. Enrollment, rotation, and declaration validation boundaries (fail-closed state preservation).
//! 2. `KeyCompromise` vs. `ServerTakeover` vs. `Undetermined` posture, revocation scope, and counters.
//! 3. `BlastRadius` `Prior`/`Suspect` window partitioning independent of `issuer_claimed_at`.
//! 4. Post-takeover rotation refusals (`Refusal::HostileLineage`) and hostile re-attestation rejection.
//! 5. Honest-server rotation and re-attestation after `KeyCompromise`, plus witness boundary checks.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::LifecycleError;
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod, RevocationError,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn distinct_keys_4(
    s0: [u8; 32],
    mut s1: [u8; 32],
    mut s2: [u8; 32],
    mut s3: [u8; 32],
) -> (SigningKey, SigningKey, SigningKey, SigningKey) {
    let k0 = SigningKey::from_bytes(&s0);
    let pk0 = k0.verifying_key().to_bytes();

    while SigningKey::from_bytes(&s1).verifying_key().to_bytes() == pk0 {
        s1[0] = s1[0].wrapping_add(1);
    }
    let k1 = SigningKey::from_bytes(&s1);
    let pk1 = k1.verifying_key().to_bytes();

    while {
        let pk = SigningKey::from_bytes(&s2).verifying_key().to_bytes();
        pk == pk0 || pk == pk1
    } {
        s2[0] = s2[0].wrapping_add(1);
    }
    let k2 = SigningKey::from_bytes(&s2);
    let pk2 = k2.verifying_key().to_bytes();

    while {
        let pk = SigningKey::from_bytes(&s3).verifying_key().to_bytes();
        pk == pk0 || pk == pk1 || pk == pk2
    } {
        s3[0] = s3[0].wrapping_add(1);
    }
    let k3 = SigningKey::from_bytes(&s3);

    (k0, k1, k2, k3)
}

fn require_ok<T, E: std::fmt::Debug>(res: Result<T, E>, ctx: &str) -> Result<T, TestCaseError> {
    res.map_err(|err| TestCaseError::fail(format!("{ctx}: unexpected error {err:?}")))
}

proptest! {
    #[test]
    fn prop_enroll_rotate_and_declaration_validation_boundaries(
        s0 in any::<[u8; 32]>(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        enroll_at in 10u64..10_000,
        delta in 1u64..5_000,
        overlap in 0u64..5_000,
    ) {
        let (sk0, sk1, sk2, _sk3) = distinct_keys_4(s0, s1, s2, s3);
        let pk0 = sk0.verifying_key().to_bytes();
        let pk1 = sk1.verifying_key().to_bytes();
        let pk_foreign = sk2.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled("srv-a"));

        // Rotating an unknown server fails cleanly.
        prop_assert_eq!(
            resp.rotate("srv-a", pk1, enroll_at.saturating_add(delta), overlap),
            Err(TakeoverError::UnknownServer("srv-a".to_owned()))
        );

        require_ok(resp.enroll_server("srv-a", pk0, enroll_at), "enroll srv-a")?;
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));

        // Duplicate server enrollment is rejected.
        prop_assert_eq!(
            resp.enroll_server("srv-a", pk1, enroll_at.saturating_add(1)),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );

        // Non-monotonic rotation and duplicate key rotation are rejected.
        prop_assert_eq!(
            resp.rotate("srv-a", pk1, enroll_at, overlap),
            Err(TakeoverError::Lineage(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: enroll_at,
            }))
        );
        let rot_at = enroll_at.saturating_add(delta);
        prop_assert_eq!(
            resp.rotate("srv-a", pk0, rot_at, overlap),
            Err(TakeoverError::Lineage(LifecycleError::DuplicateKey))
        );
        require_ok(resp.rotate("srv-a", pk1, rot_at, overlap), "rotate srv-a")?;

        // Invalid declarations must fail closed without mutating incidents or revocations.
        let detect_at = rot_at.saturating_add(delta);

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-unknown".to_owned(),
                    server: "srv-missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: rot_at,
                },
                detect_at,
            ),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-future".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: detect_at.saturating_add(1),
                },
                detect_at,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-empty-keys".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: rot_at,
                },
                detect_at,
            ),
            Err(TakeoverError::NoKeys)
        );

        let mut foreign_set = BTreeSet::new();
        foreign_set.insert(pk_foreign);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-foreign-key".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: foreign_set },
                    suspected_from: rot_at,
                },
                detect_at,
            ),
            Err(TakeoverError::KeyNotInLineage(pk_foreign))
        );

        prop_assert_eq!(resp.incident_count(), 0);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert!(resp.registry().revocations().is_empty());

        // Valid declaration followed by duplicate incident id rejection.
        let mut leaked = BTreeSet::new();
        leaked.insert(pk0);
        let _blast = require_ok(
            resp.declare(
                Declaration {
                    incident_id: "inc-ok".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked.clone() },
                    suspected_from: detect_at,
                },
                detect_at,
            ),
            "declare inc-ok",
        )?;
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-ok".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: detect_at,
                },
                detect_at,
            ),
            Err(TakeoverError::DuplicateIncident("inc-ok".to_owned()))
        );
        prop_assert_eq!(resp.incident_count(), 1);
    }

    #[test]
    fn prop_takeover_vs_undetermined_vs_key_compromise_posture_and_counters(
        s0 in any::<[u8; 32]>(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        suspected_from in 100u64..20_000,
        detect_offset in 0u64..5_000,
        mode in 0u8..3u8,
    ) {
        let (sk0, sk1, sk2, sk3) = distinct_keys_4(s0, s1, s2, s3);
        let pk0 = sk0.verifying_key().to_bytes();
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        let pk_other = sk3.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        require_ok(resp.enroll_server("srv-a", pk0, 10), "enroll srv-a")?;
        require_ok(resp.rotate("srv-a", pk1, 20, 100), "rotate 1")?;
        require_ok(resp.rotate("srv-a", pk2, 30, 100), "rotate 2")?;
        require_ok(resp.enroll_server("srv-b", pk_other, 10), "enroll srv-b")?;

        let detect_at = suspected_from.saturating_add(detect_offset);
        let (kind, expected_cause, expected_hostile) = match mode {
            0 => {
                let mut leaked = BTreeSet::new();
                leaked.insert(pk0);
                (
                    IncidentKind::KeyCompromise { keys: leaked },
                    Cause::KeyCompromise,
                    false,
                )
            }
            1 => (IncidentKind::ServerTakeover, Cause::ServerTakeover, true),
            _ => (IncidentKind::Undetermined, Cause::Indeterminate, true),
        };

        let blast = require_ok(
            resp.declare(
                Declaration {
                    incident_id: "inc-mode".to_owned(),
                    server: "srv-a".to_owned(),
                    kind,
                    suspected_from,
                },
                detect_at,
            ),
            "declare incident",
        )?;

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert_eq!(blast.cause.server_hostile(), expected_hostile);
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), usize::from(expected_hostile));

        let Some(inc) = resp.incident("inc-mode") else {
            return Err(TestCaseError::fail("incident inc-mode missing after declare"));
        };
        prop_assert_eq!(inc.peer_disabled, expected_hostile);
        prop_assert_eq!(inc.suspected_from, suspected_from);
        prop_assert_eq!(inc.detected_at, detect_at);

        // Leaked key pk0 is always refused at or after suspected_from.
        prop_assert_eq!(
            resp.decision(&pk0, "srv-a", detect_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(
            resp.decision(&pk0, "srv-b", detect_at),
            Err(Refusal::RevokedKey)
        );

        if expected_hostile {
            // All keys in srv-a's lineage are revoked, and srv-a is disabled as a peer.
            prop_assert_eq!(inc.keys.len(), 3);
            prop_assert_eq!(
                resp.decision(&pk1, "srv-b", detect_at),
                Err(Refusal::RevokedKey)
            );
            prop_assert_eq!(
                resp.decision(&pk2, "srv-b", detect_at),
                Err(Refusal::RevokedKey)
            );
            prop_assert_eq!(
                resp.decision(&pk_other, "srv-a", detect_at),
                Err(Refusal::DisabledPeer)
            );
        } else {
            // KeyCompromise leaves non-leaked keys and srv-a as an enabled peer.
            prop_assert_eq!(inc.keys.len(), 1);
            prop_assert_eq!(resp.decision(&pk1, "srv-a", detect_at), Ok(()));
            prop_assert_eq!(resp.decision(&pk2, "srv-a", detect_at), Ok(()));
            prop_assert_eq!(resp.decision(&pk_other, "srv-a", detect_at), Ok(()));
        }

        // Unrelated honest server and key remain unaffected in all modes.
        prop_assert_eq!(resp.decision(&pk_other, "srv-b", detect_at), Ok(()));
    }

    #[test]
    fn prop_blast_radius_window_partition_ignores_issuer_claimed_time(
        s0 in any::<[u8; 32]>(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        suspected_from in 100u64..50_000,
        claimed_times in prop::array::uniform4(any::<Option<u64>>()),
        use_undetermined in any::<bool>(),
    ) {
        let (sk0, sk1, sk2, _sk3) = distinct_keys_4(s0, s1, s2, s3);
        let pk0 = sk0.verifying_key().to_bytes();
        let pk1 = sk1.verifying_key().to_bytes();
        let pk_other = sk2.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        require_ok(resp.enroll_server("srv-a", pk0, 10), "enroll srv-a")?;
        require_ok(resp.rotate("srv-a", pk1, 20, 100), "rotate srv-a")?;
        require_ok(resp.enroll_server("srv-b", pk_other, 10), "enroll srv-b")?;

        let t_prior_1 = suspected_from.saturating_sub(50);
        let t_prior_2 = suspected_from.saturating_sub(1);
        let t_boundary = suspected_from;
        let t_after = suspected_from.saturating_add(5);
        let detect_at = suspected_from.saturating_add(20);

        // Two prior records and two suspect records (including exact boundary t == suspected_from),
        // plus one unrelated record from srv-b.
        require_ok(
            resp.admit("r-prior-1", obj_a, pk0, "srv-a", t_prior_1, claimed_times[0], b"p1".to_vec()),
            "admit r-prior-1",
        )?;
        require_ok(
            resp.admit("r-prior-2", obj_b, pk1, "srv-a", t_prior_2, claimed_times[1], b"p2".to_vec()),
            "admit r-prior-2",
        )?;
        require_ok(
            resp.admit("r-suspect-eq", obj_a, pk0, "srv-a", t_boundary, claimed_times[2], b"s1".to_vec()),
            "admit r-suspect-eq",
        )?;
        require_ok(
            resp.admit("r-suspect-gt", obj_b, pk1, "srv-a", t_after, claimed_times[3], b"s2".to_vec()),
            "admit r-suspect-gt",
        )?;
        require_ok(
            resp.admit("r-unrelated", obj_a, pk_other, "srv-b", t_boundary, Some(u64::MAX), b"ok".to_vec()),
            "admit r-unrelated",
        )?;

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = require_ok(
            resp.declare(
                Declaration {
                    incident_id: "inc-blast".to_owned(),
                    server: "srv-a".to_owned(),
                    kind,
                    suspected_from,
                },
                detect_at,
            ),
            "declare inc-blast",
        )?;

        prop_assert!(!blast.is_empty());
        prop_assert_eq!(blast.record_count(), 4);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 2);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 2);

        let prior_ids = blast.in_window(Window::Prior);
        let suspect_ids = blast.in_window(Window::Suspect);
        prop_assert!(prior_ids.is_disjoint(&suspect_ids));
        prop_assert!(prior_ids.contains("r-prior-1"));
        prop_assert!(prior_ids.contains("r-prior-2"));
        prop_assert!(suspect_ids.contains("r-suspect-eq"));
        prop_assert!(suspect_ids.contains("r-suspect-gt"));
        prop_assert!(!blast.records.contains_key("r-unrelated"));

        let expected_objects: BTreeSet<[u8; 32]> = [obj_a, obj_b].into_iter().collect();
        prop_assert_eq!(&blast.objects, &expected_objects);
        prop_assert_eq!(blast.object_count(), blast.objects.len());

        // Prior records are Flagged; Suspect records are Quarantined; all touched are Indeterminate.
        for id in &prior_ids {
            let Some(exp) = blast.records.get(id) else {
                return Err(TestCaseError::fail("missing prior exposure"));
            };
            prop_assert_eq!(exp.window, Window::Prior);
            prop_assert!(matches!(exp.status, RecordStatus::Flagged { .. }), "expected RecordStatus::Flagged");
            prop_assert_eq!(resp.historical_validity(id), Some(HistoricalValidity::Indeterminate));
        }
        for id in &suspect_ids {
            let Some(exp) = blast.records.get(id) else {
                return Err(TestCaseError::fail("missing suspect exposure"));
            };
            prop_assert_eq!(exp.window, Window::Suspect);
            prop_assert!(matches!(exp.status, RecordStatus::Quarantined { .. }), "expected RecordStatus::Quarantined");
            prop_assert_eq!(resp.historical_validity(id), Some(HistoricalValidity::Indeterminate));
        }

        // Unrelated record stays Accepted and historically Valid.
        prop_assert_eq!(
            resp.historical_validity("r-unrelated"),
            Some(HistoricalValidity::Valid)
        );
    }

    #[test]
    fn prop_post_takeover_rotation_refuses_admission_and_hostile_reattestation(
        s0 in any::<[u8; 32]>(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        suspected_from in 100u64..10_000,
        use_undetermined in any::<bool>(),
    ) {
        let (sk_initial, sk_post, sk_honest, _sk3) = distinct_keys_4(s0, s1, s2, s3);
        let pk_initial = sk_initial.verifying_key().to_bytes();
        let pk_post = sk_post.verifying_key().to_bytes();
        let pk_honest = sk_honest.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        require_ok(resp.enroll_server("srv-a", pk_initial, 10), "enroll srv-a")?;
        require_ok(resp.enroll_server("srv-b", pk_honest, 10), "enroll srv-b")?;

        let admitted_at = suspected_from;
        let detect_at = suspected_from.saturating_add(10);
        require_ok(
            resp.admit("rec-q", obj, pk_initial, "srv-a", admitted_at, None, payload.clone()),
            "admit rec-q",
        )?;

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let _blast = require_ok(
            resp.declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-a".to_owned(),
                    kind,
                    suspected_from,
                },
                detect_at,
            ),
            "declare takeover",
        )?;

        // Even if srv-a rotates to a brand-new key after the takeover,
        // both admission (even via honest peer srv-b) and re-attestation must be refused.
        let post_rot_at = detect_at.saturating_add(5);
        require_ok(resp.rotate("srv-a", pk_post, post_rot_at, 100), "post-takeover rotate")?;

        let probe_at = post_rot_at.saturating_add(1);
        prop_assert_eq!(
            resp.decision(&pk_post, "srv-b", probe_at),
            Err(Refusal::HostileLineage)
        );
        prop_assert_eq!(
            resp.admit("rec-new", obj, pk_post, "srv-b", probe_at, None, payload.clone()),
            Err(TakeoverError::Refused(Refusal::HostileLineage))
        );

        let hostile_sig = sk_post.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-q",
                &RevalidationEvidence::Reattested {
                    key: pk_post,
                    signature: hostile_sig,
                },
                probe_at,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-q"),
            Some(HistoricalValidity::Indeterminate)
        );

        // An independent honest server's valid signature clears the quarantined record.
        let honest_sig = sk_honest.sign(&payload).to_bytes();
        let method = require_ok(
            resp.revalidate(
                "rec-q",
                &RevalidationEvidence::Reattested {
                    key: pk_honest,
                    signature: honest_sig,
                },
                probe_at,
            ),
            "honest reattestation",
        )?;
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            resp.historical_validity("rec-q"),
            Some(HistoricalValidity::Valid)
        );
    }

    #[test]
    fn prop_key_compromise_allows_honest_rotation_reattestation_and_witness_boundaries(
        s0 in any::<[u8; 32]>(),
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        suspected_from in 100u64..10_000,
    ) {
        let (sk_leaked, sk_fresh, _sk2, _sk3) = distinct_keys_4(s0, s1, s2, s3);
        let pk_leaked = sk_leaked.verifying_key().to_bytes();
        let pk_fresh = sk_fresh.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        require_ok(resp.enroll_server("srv-a", pk_leaked, 10), "enroll srv-a")?;

        let prior_at = suspected_from.saturating_sub(10);
        let suspect_at = suspected_from;
        let detect_at = suspected_from.saturating_add(10);

        require_ok(
            resp.admit("rec-prior", obj, pk_leaked, "srv-a", prior_at, None, payload.clone()),
            "admit rec-prior",
        )?;
        require_ok(
            resp.admit("rec-suspect", obj, pk_leaked, "srv-a", suspect_at, None, payload.clone()),
            "admit rec-suspect",
        )?;

        let mut leaked = BTreeSet::new();
        leaked.insert(pk_leaked);
        let _blast = require_ok(
            resp.declare(
                Declaration {
                    incident_id: "inc-leak".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from,
                },
                detect_at,
            ),
            "declare key compromise",
        )?;

        // Honest server rotates to a fresh key; admission under fresh key is allowed.
        let rot_at = detect_at.saturating_add(5);
        require_ok(resp.rotate("srv-a", pk_fresh, rot_at, 100), "rotate honest server")?;
        let reval_at = rot_at.saturating_add(1);
        prop_assert_eq!(resp.decision(&pk_fresh, "srv-a", reval_at), Ok(()));

        // Witness boundary on rec-prior: through < prior_at fails; through == prior_at succeeds.
        let short_through = prior_at.saturating_sub(1);
        prop_assert_eq!(
            resp.revalidate(
                "rec-prior",
                &RevalidationEvidence::WitnessedGoodThrough { through: short_through },
                reval_at,
            ),
            Err(TakeoverError::Revocation(RevocationError::InsufficientWitness {
                through: short_through,
                admitted_at: prior_at,
            }))
        );
        let witness_method = require_ok(
            resp.revalidate(
                "rec-prior",
                &RevalidationEvidence::WitnessedGoodThrough { through: prior_at },
                reval_at,
            ),
            "witness revalidation at exact boundary",
        )?;
        prop_assert_eq!(witness_method, RevalidationMethod::IndependentWitness);
        prop_assert_eq!(
            resp.historical_validity("rec-prior"),
            Some(HistoricalValidity::Valid)
        );

        // Tampered signature under pk_fresh is rejected; valid signature clears rec-suspect.
        let mut bad_sig = sk_fresh.sign(&payload).to_bytes();
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(
            resp.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: pk_fresh,
                    signature: bad_sig,
                },
                reval_at,
            ),
            Err(TakeoverError::Revocation(RevocationError::BadAttestationSignature))
        );

        let good_sig = sk_fresh.sign(&payload).to_bytes();
        let reattest_method = require_ok(
            resp.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: pk_fresh,
                    signature: good_sig,
                },
                reval_at,
            ),
            "honest server fresh-key reattestation",
        )?;
        prop_assert_eq!(reattest_method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            resp.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Valid)
        );
    }
}
