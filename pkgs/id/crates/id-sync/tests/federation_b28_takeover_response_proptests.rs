//! Property-based tests for federation slice B28 (`b28_takeover_response`).
//!
//! Covers `TakeoverResponder` server enrollment/rotation, `KeyCompromise` vs
//! `ServerTakeover`/`Undetermined` declarations, hostile-lineage admission and
//! re-attestation refusals, blast-radius windowing, and error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
#[allow(dead_code)]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
#[allow(dead_code)]
mod b02_key_revocation;

#[path = "../src/federation/slices/b28_takeover_response.rs"]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b02_key_revocation::RevalidationEvidence;
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_compromise_revokes_only_leaked_key_and_keeps_server_honest(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        t0 in 100u64..1_000u64,
    ) {
        prop_assume!(seed_k1 != seed_k2);
        let k1 = SigningKey::from_bytes(&seed_k1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed_k2).verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        prop_assert!(resp.enroll_server("srv-a", k1, t0).is_ok());
        prop_assert_eq!(
            resp.enroll_server("srv-a", k2, t0.saturating_add(1)),
            Err(TakeoverError::DuplicateServer(String::from("srv-a")))
        );

        let t_rot = t0.saturating_add(50);
        prop_assert!(resp.rotate("srv-a", k2, t_rot, 100).is_ok());

        let t_rec1 = t0.saturating_add(10);
        let t_rec2 = t_rot.saturating_add(10);
        prop_assert!(
            resp.admit("r1", [1u8; 32], k1, "srv-a", t_rec1, None, vec![1])
                .is_ok()
        );
        prop_assert!(
            resp.admit("r2", [2u8; 32], k2, "srv-a", t_rec2, None, vec![2])
                .is_ok()
        );

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let now = t_rot.saturating_add(30);
        let blast = resp.declare(
            Declaration {
                incident_id: String::from("inc-k1"),
                server: String::from("srv-a"),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from: t0,
            },
            now,
        );
        prop_assert!(blast.is_ok());
        if let Ok(br) = blast {
            prop_assert!(br.in_window(Window::Suspect).contains("r1"));
            prop_assert!(!br.in_window(Window::Suspect).contains("r2"));
        }

        prop_assert_eq!(resp.incidents().len(), 1);
        prop_assert_eq!(resp.incidents()[0].cause, Cause::KeyCompromise);
        prop_assert!(!resp.incidents()[0].cause.server_hostile());
        prop_assert_eq!(resp.decision(&k1, "srv-a", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-a", now), Ok(()));
    }

    #[test]
    fn takeover_and_undetermined_mark_lineage_hostile_and_block_reattestation(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        undetermined in any::<bool>(),
        t0 in 100u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(seed_k1 != seed_k2);
        let sk1 = SigningKey::from_bytes(&seed_k1);
        let sk2 = SigningKey::from_bytes(&seed_k2);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        prop_assert!(resp.enroll_server("srv-h", k1, t0).is_ok());
        prop_assert!(resp.rotate("srv-h", k2, t0.saturating_add(20), 50).is_ok());
        prop_assert!(
            resp.admit(
                "rec-h",
                [7u8; 32],
                k1,
                "srv-h",
                t0.saturating_add(30),
                None,
                payload.clone(),
            )
            .is_ok()
        );

        let now = t0.saturating_add(60);
        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = resp.declare(
            Declaration {
                incident_id: String::from("inc-hostile"),
                server: String::from("srv-h"),
                kind,
                suspected_from: t0,
            },
            now,
        );
        prop_assert!(blast.is_ok());

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(resp.incidents()[0].cause, expected_cause);
        prop_assert!(resp.incidents()[0].cause.server_hostile());
        prop_assert!(resp.decision(&k1, "srv-h", now).is_err());
        prop_assert!(resp.decision(&k2, "srv-h", now).is_err());

        // Re-attestation from another key in the hostile lineage is refused.
        let sig = sk2.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-h",
                &RevalidationEvidence::Reattested {
                    key: k2,
                    signature: sig,
                },
                now.saturating_add(5),
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }

    #[test]
    fn declare_rejects_unknown_server_duplicate_incident_and_future_suspicion(
        seed in any::<[u8; 32]>(),
        t0 in 100u64..1_000u64,
    ) {
        let k1 = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut resp = TakeoverResponder::new();
        prop_assert!(resp.enroll_server("srv-1", k1, t0).is_ok());

        let now = t0.saturating_add(50);

        // Suspicion after detection.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: String::from("inc-future"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now.saturating_add(1),
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Unknown server.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: String::from("inc-unk"),
                    server: String::from("missing"),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: t0,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer(String::from("missing")))
        );

        // First valid declaration succeeds; duplicate incident_id is rejected.
        let decl = Declaration {
            incident_id: String::from("inc-dup"),
            server: String::from("srv-1"),
            kind: IncidentKind::ServerTakeover,
            suspected_from: t0,
        };
        prop_assert!(resp.declare(decl.clone(), now).is_ok());
        prop_assert_eq!(
            resp.declare(decl, now.saturating_add(1)),
            Err(TakeoverError::DuplicateIncident(String::from("inc-dup")))
        );
    }
}

// ---- Divergent union (r47): `id-sync-audit-20261223-061816-federation-b28-takeover-response-proptest-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Same #[path]-include universe as main; only the missing imports added, helpers renamed div_*. Inner allow added for patch unwrap()s.

use b02_key_revocation::{HistoricalValidity, RecordStatus, RevalidationMethod};
use b28_takeover_response::KeyBytes;

fn div_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn div_verifying_key(seed: u8) -> KeyBytes {
    div_signing_key(seed).verifying_key().to_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn blast_radius_partitions_by_admitted_at_ignoring_claimed_time(
        t_enroll in 1u64..1000u64,
        dt_prior in 1u64..500u64,
        dt_suspect_start in 1u64..500u64,
        dt_suspect_admit in 0u64..500u64,
        dt_detect in 0u64..500u64,
        claimed_prior in prop::option::of(any::<u64>()),
        claimed_suspect in prop::option::of(any::<u64>()),
        undetermined in any::<bool>(),
        obj_prior in prop::array::uniform32(any::<u8>()),
        obj_suspect in prop::array::uniform32(any::<u8>()),
    ) {
        let t_prior = t_enroll + dt_prior;
        let suspected_from = t_prior + dt_suspect_start;
        let t_suspect = suspected_from + dt_suspect_admit;
        let detected_at = t_suspect + dt_detect;

        let k1 = div_verifying_key(10);
        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-a", k1, t_enroll).unwrap();

        responder
            .admit("rec-prior", obj_prior, k1, "srv-a", t_prior, claimed_prior, b"prior-bytes".to_vec())
            .unwrap();
        responder
            .admit("rec-suspect", obj_suspect, k1, "srv-a", t_suspect, claimed_suspect, b"suspect-bytes".to_vec())
            .unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: String::from("inc-1"),
                    server: String::from("srv-a"),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());

        let prior_ids = blast.in_window(Window::Prior);
        let suspect_ids = blast.in_window(Window::Suspect);
        prop_assert!(prior_ids.contains("rec-prior"));
        prop_assert!(!prior_ids.contains("rec-suspect"));
        prop_assert!(suspect_ids.contains("rec-suspect"));
        prop_assert!(!suspect_ids.contains("rec-prior"));

        let prior_flagged = matches!(
            blast.records.get("rec-prior").unwrap().status,
            RecordStatus::Flagged { .. }
        );
        prop_assert!(prior_flagged);
        let suspect_quarantined = matches!(
            blast.records.get("rec-suspect").unwrap().status,
            RecordStatus::Quarantined { .. }
        );
        prop_assert!(suspect_quarantined);
        prop_assert_eq!(
            responder.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));
    }

    #[test]
    fn key_compromise_revokes_only_named_keys_and_allows_honest_rotation_reattestation(
        t_enroll in 1u64..1000u64,
        dt_rotate in 10u64..500u64,
        overlap in 1u64..200u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let sk1 = div_signing_key(31);
        let sk2 = div_signing_key(32);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();

        let t_rotate = t_enroll + dt_rotate;
        let t_admit = t_rotate + 1;
        let t_detect = t_admit + 5;

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-honest", k1, t_enroll).unwrap();
        responder.rotate("srv-honest", k2, t_rotate, overlap).unwrap();

        responder
            .admit("rec-k1", [1u8; 32], k1, "srv-honest", t_admit, None, payload.clone())
            .unwrap();
        responder
            .admit("rec-k2", [2u8; 32], k2, "srv-honest", t_admit, None, b"k2-data".to_vec())
            .unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: String::from("inc-leak"),
                    server: String::from("srv-honest"),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: t_admit,
                },
                t_detect,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert!(blast.records.contains_key("rec-k1"));
        prop_assert!(!blast.records.contains_key("rec-k2"));

        // Leaked key is refused; server's unrevoked rotated key stays allowed.
        prop_assert_eq!(
            responder.decision(&k1, "srv-honest", t_detect),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(responder.decision(&k2, "srv-honest", t_detect), Ok(()));

        // Honest server's newer key k2 can re-attest for rec-k1.
        let sig = sk2.sign(&payload).to_bytes();
        let method = responder
            .revalidate(
                "rec-k1",
                &RevalidationEvidence::Reattested {
                    key: k2,
                    signature: sig,
                },
                t_detect + 1,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            responder.historical_validity("rec-k1"),
            Some(HistoricalValidity::Valid)
        );
    }

    #[test]
    fn hostile_takeover_blocks_future_lineage_keys_and_hostile_attestations(
        undetermined in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        obj in prop::array::uniform32(any::<u8>()),
    ) {
        let sk1 = div_signing_key(41);
        let sk2 = div_signing_key(42);
        let sk_auditor = div_signing_key(99);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        let k_auditor = sk_auditor.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-hostile", k1, 100).unwrap();
        responder
            .admit("rec-1", obj, k1, "srv-hostile", 150, Some(50), payload.clone())
            .unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        responder
            .declare(
                Declaration {
                    incident_id: String::from("inc-takeover"),
                    server: String::from("srv-hostile"),
                    kind,
                    suspected_from: 140,
                },
                200,
            )
            .unwrap();

        // Even if the hostile server rotates to a brand-new key k2 after takeover,
        // k2 is refused via relay (HostileLineage) and via direct peer (DisabledPeer).
        responder.rotate("srv-hostile", k2, 210, 10).unwrap();
        prop_assert_eq!(
            responder.decision(&k2, "neutral-relay", 220),
            Err(Refusal::HostileLineage)
        );
        prop_assert_eq!(
            responder.decision(&k2, "srv-hostile", 220),
            Err(Refusal::DisabledPeer)
        );

        // Hostile lineage key k2 cannot attest for rec-1.
        let hostile_sig = sk2.sign(&payload).to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: k2,
                    signature: hostile_sig,
                },
                225,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // Independent auditor key can attest and restore Valid.
        let auditor_sig = sk_auditor.sign(&payload).to_bytes();
        let method = responder
            .revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: k_auditor,
                    signature: auditor_sig,
                },
                230,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            responder.historical_validity("rec-1"),
            Some(HistoricalValidity::Valid)
        );
    }

    #[test]
    fn error_paths_are_rejected_without_corrupting_state(
        suspected_offset in 1u64..1000u64,
        foreign_seed in 150u8..=250u8,
    ) {
        let k1 = div_verifying_key(51);
        let foreign_key = div_verifying_key(foreign_seed);
        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-1", k1, 100).unwrap();

        prop_assert_eq!(
            responder.enroll_server("srv-1", k1, 110),
            Err(TakeoverError::DuplicateServer(String::from("srv-1")))
        );
        prop_assert_eq!(
            responder.rotate("missing", foreign_key, 110, 10),
            Err(TakeoverError::UnknownServer(String::from("missing")))
        );
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-future"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 200 + suspected_offset,
                },
                200,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-empty"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: 150,
                },
                200,
            ),
            Err(TakeoverError::NoKeys)
        );
        let mut foreign_set = BTreeSet::new();
        foreign_set.insert(foreign_key);
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-foreign"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::KeyCompromise { keys: foreign_set },
                    suspected_from: 150,
                },
                200,
            ),
            Err(TakeoverError::KeyNotInLineage(foreign_key))
        );
        prop_assert!(responder.incidents().is_empty());

        let _ = responder
            .declare(
                Declaration {
                    incident_id: String::from("inc-ok"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 150,
                },
                200,
            )
            .unwrap();
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-ok"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: 150,
                },
                200,
            ),
            Err(TakeoverError::DuplicateIncident(String::from("inc-ok")))
        );
        prop_assert_eq!(responder.incidents().len(), 1);
    }
}
