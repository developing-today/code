//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers `TakeoverResponder` enrollment and key rotation, `KeyCompromise` vs
//! `ServerTakeover`/`Undetermined` declarations, blast-radius windowing based
//! strictly on local admission time (ignoring backdated `issuer_claimed_at`),
//! hostile-lineage refusal for post-incident rotations and re-attestations,
//! and error/label contracts.
//!
//! Refs #10232.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn key_compromise_partitions_blast_radius_and_allows_honest_key_reattestation(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        t0 in 100_u64..=2_000,
        backdated_claim in 0_u64..=99,
        payload in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(seed_k1 != seed_k2);
        let sk1 = SigningKey::from_bytes(&seed_k1);
        let sk2 = SigningKey::from_bytes(&seed_k2);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        prop_assert_eq!(responder.server_count(), 0);
        prop_assert!(!responder.is_server_enrolled("srv-alpha"));

        prop_assert_eq!(responder.enroll_server("srv-alpha", k1, t0), Ok(()));
        prop_assert_eq!(responder.server_count(), 1);
        prop_assert!(responder.is_server_enrolled("srv-alpha"));
        prop_assert!(responder.lineage("srv-alpha").is_some());

        let t_rot = t0.saturating_add(40);
        prop_assert_eq!(responder.rotate("srv-alpha", k2, t_rot, 100), Ok(()));

        // Admit one prior record (t0 + 10), one suspect record (t0 + 60) with
        // backdated issuer_claimed_at, and one unaffected k2 record.
        let t_prior = t0.saturating_add(10);
        let t_suspected_from = t0.saturating_add(50);
        let t_suspect = t0.saturating_add(60);
        let t_clean = t0.saturating_add(65);
        let now = t0.saturating_add(80);

        prop_assert_eq!(
            responder.admit("rec-prior", obj_prior, k1, "srv-alpha", t_prior, Some(backdated_claim), payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            responder.admit("rec-suspect", obj_suspect, k1, "srv-alpha", t_suspect, Some(backdated_claim), payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            responder.admit("rec-k2", obj_prior, k2, "srv-alpha", t_clean, None, payload.clone()),
            Ok(())
        );

        let leaked = BTreeSet::from([k1]);
        let blast_res = responder.declare(
            Declaration {
                incident_id: String::from("inc-leak-1"),
                server: String::from("srv-alpha"),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from: t_suspected_from,
            },
            now,
        );
        let Ok(blast) = blast_res else {
            return Err(TestCaseError::fail("key compromise declaration failed"));
        };

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.is_empty());
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(!blast.records.contains_key("rec-k2"));
        let expected_objects = if obj_prior == obj_suspect { 1 } else { 2 };
        prop_assert_eq!(blast.object_count(), expected_objects);

        // Responder counters and incident lookup match.
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 0);
        prop_assert!(responder.incident("inc-leak-1").is_some());
        prop_assert_eq!(responder.blast_radius("inc-leak-1"), Some(blast));

        // Leaked key is refused; honest rotated key remains allowed.
        prop_assert_eq!(responder.decision(&k1, "srv-alpha", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(responder.decision(&k2, "srv-alpha", now), Ok(()));
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // Honest later key k2 may re-attest for k1's quarantined record.
        let sig = sk2.sign(&payload).to_bytes();
        let reval = responder.revalidate(
            "rec-suspect",
            &RevalidationEvidence::Reattested {
                key: k2,
                signature: sig,
            },
            now.saturating_add(5),
        );
        prop_assert_eq!(reval, Ok(RevalidationMethod::Reattestation));
    }

    #[test]
    fn takeover_and_undetermined_block_future_rotations_and_hostile_reattestations(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        seed_k3 in any::<[u8; 32]>(),
        seed_ext in any::<[u8; 32]>(),
        undetermined in any::<bool>(),
        t0 in 100_u64..=2_000,
        payload in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(seed_k1 != seed_k2 && seed_k1 != seed_k3 && seed_k2 != seed_k3);
        prop_assume!(seed_ext != seed_k1 && seed_ext != seed_k2 && seed_ext != seed_k3);

        let sk1 = SigningKey::from_bytes(&seed_k1);
        let sk2 = SigningKey::from_bytes(&seed_k2);
        let sk3 = SigningKey::from_bytes(&seed_k3);
        let sk_ext = SigningKey::from_bytes(&seed_ext);
        let k1 = sk1.verifying_key().to_bytes();
        let k2 = sk2.verifying_key().to_bytes();
        let k3 = sk3.verifying_key().to_bytes();
        let k_ext = sk_ext.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        prop_assert_eq!(responder.enroll_server("srv-hostile", k1, t0), Ok(()));
        prop_assert_eq!(responder.rotate("srv-hostile", k2, t0.saturating_add(20), 50), Ok(()));
        prop_assert_eq!(responder.enroll_server("srv-clean", k_ext, t0), Ok(()));

        prop_assert_eq!(
            responder.admit(
                "rec-h1",
                [9_u8; 32],
                k1,
                "srv-hostile",
                t0.saturating_add(30),
                None,
                payload.clone(),
            ),
            Ok(())
        );

        let now = t0.saturating_add(60);
        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast_res = responder.declare(
            Declaration {
                incident_id: String::from("inc-hostile-1"),
                server: String::from("srv-hostile"),
                kind,
                suspected_from: t0,
            },
            now,
        );
        prop_assert!(blast_res.is_ok());

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 1);
        if let Some(inc) = responder.incident("inc-hostile-1") {
            prop_assert_eq!(inc.cause, expected_cause);
            prop_assert!(inc.cause.server_hostile());
            prop_assert!(inc.peer_disabled);
            prop_assert!(inc.touches(&k1, "other-peer"));
            prop_assert!(inc.touches(&k_ext, "srv-hostile"));
        } else {
            return Err(TestCaseError::fail("incident missing after declare"));
        }

        // Existing keys and peer are refused.
        prop_assert!(responder.decision(&k1, "srv-hostile", now).is_err());
        prop_assert!(responder.decision(&k2, "srv-hostile", now).is_err());
        prop_assert_eq!(
            responder.decision(&k_ext, "srv-hostile", now),
            Err(Refusal::DisabledPeer)
        );

        // Even a key rotated onto the hostile lineage AFTER declaration is refused as HostileLineage.
        prop_assert_eq!(responder.rotate("srv-hostile", k3, now.saturating_add(10), 50), Ok(()));
        prop_assert_eq!(
            responder.decision(&k3, "other-relay", now.saturating_add(15)),
            Err(Refusal::HostileLineage)
        );

        // Re-attestation by post-takeover key k3 is refused; independent k_ext succeeds.
        let sig_k3 = sk3.sign(&payload).to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-h1",
                &RevalidationEvidence::Reattested {
                    key: k3,
                    signature: sig_k3,
                },
                now.saturating_add(20),
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        let sig_ext = sk_ext.sign(&payload).to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-h1",
                &RevalidationEvidence::Reattested {
                    key: k_ext,
                    signature: sig_ext,
                },
                now.saturating_add(20),
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    #[test]
    fn takeover_responder_error_paths_and_labels(
        seed_k1 in any::<[u8; 32]>(),
        seed_outside in any::<[u8; 32]>(),
        t0 in 100_u64..=2_000,
    ) {
        prop_assume!(seed_k1 != seed_outside);
        let k1 = SigningKey::from_bytes(&seed_k1).verifying_key().to_bytes();
        let k_out = SigningKey::from_bytes(&seed_outside).verifying_key().to_bytes();

        // Low-cardinality telemetry labels.
        prop_assert_eq!(Cause::KeyCompromise.label(), "key_compromise");
        prop_assert_eq!(Cause::ServerTakeover.label(), "server_takeover");
        prop_assert_eq!(Cause::Indeterminate.label(), "indeterminate");
        prop_assert_eq!(Window::Prior.label(), "prior");
        prop_assert_eq!(Window::Suspect.label(), "suspect");
        prop_assert_eq!(Refusal::RevokedKey.label(), "revoked_key");
        prop_assert_eq!(Refusal::DisabledPeer.label(), "disabled_peer");
        prop_assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");

        let mut responder = TakeoverResponder::new();
        prop_assert_eq!(responder.enroll_server("srv-1", k1, t0), Ok(()));
        prop_assert_eq!(
            responder.enroll_server("srv-1", k_out, t0.saturating_add(1)),
            Err(TakeoverError::DuplicateServer(String::from("srv-1")))
        );
        prop_assert_eq!(
            responder.rotate("missing", k_out, t0.saturating_add(5), 10),
            Err(TakeoverError::UnknownServer(String::from("missing")))
        );

        let now = t0.saturating_add(50);
        // NoKeys.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-empty"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: t0,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );
        // KeyNotInLineage.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: String::from("inc-outside"),
                    server: String::from("srv-1"),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::from([k_out]) },
                    suspected_from: t0,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(k_out))
        );
        // SuspicionAfterDetection.
        prop_assert_eq!(
            responder.declare(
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
        // UnknownServer.
        prop_assert_eq!(
            responder.declare(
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

        // Valid declaration with zero admitted records yields empty BlastRadius.
        let decl = Declaration {
            incident_id: String::from("inc-zero"),
            server: String::from("srv-1"),
            kind: IncidentKind::ServerTakeover,
            suspected_from: t0,
        };
        let blast_res = responder.declare(decl.clone(), now);
        let Ok(blast) = blast_res else {
            return Err(TestCaseError::fail("expected empty blast radius"));
        };
        prop_assert!(blast.is_empty());
        prop_assert_eq!(blast.record_count(), 0);
        prop_assert_eq!(blast.object_count(), 0);

        // DuplicateIncident.
        prop_assert_eq!(
            responder.declare(decl, now.saturating_add(1)),
            Err(TakeoverError::DuplicateIncident(String::from("inc-zero")))
        );

        // Post-revocation admit is refused.
        prop_assert_eq!(
            responder.admit("rec-late", [1_u8; 32], k1, "srv-1", now.saturating_add(2), None, vec![1]),
            Err(TakeoverError::Refused(Refusal::RevokedKey))
        );
        prop_assert!(responder.record("rec-late").is_none());
        prop_assert!(responder.historical_validity("rec-late").is_none());
    }
}
