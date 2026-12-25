//! Property-based tests for federation slice B28 (`b28_takeover_response`).
//!
//! Covers server enrollment/rotation errors, `KeyCompromise` vs `ServerTakeover`
//! vs `Undetermined` distinction (S1.87), `BlastRadius` `Prior`/`Suspect`
//! partitioning independent of signer-claimed time, and hostile-lineage
//! admission and revalidation refusals.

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

use b02_key_revocation::{HistoricalValidity, RevalidationEvidence};
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

proptest! {
    #[test]
    fn blast_radius_partitions_prior_and_suspect_ignoring_claimed_time(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        suspected_from in 100u64..10_000,
        claimed_prior in any::<Option<u64>>(),
        claimed_suspect in any::<Option<u64>>(),
        use_undetermined in any::<bool>(),
    ) {
        let k1 = SigningKey::from_bytes(&seed_k1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed_k2).verifying_key().to_bytes();
        prop_assume!(k1 != k2);

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-a", k1, 10).unwrap();
        prop_assert_eq!(
            responder.enroll_server("srv-a", k2, 11),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );
        responder.rotate("srv-a", k2, 20, 50).unwrap();

        let prior_t = suspected_from.saturating_sub(1);
        let suspect_t = suspected_from;
        let detect_t = suspected_from.saturating_add(10);

        responder
            .admit("rec-prior", obj_prior, k1, "srv-a", prior_t, claimed_prior, b"p".to_vec())
            .unwrap();
        responder
            .admit("rec-suspect", obj_suspect, k2, "srv-a", suspect_t, claimed_suspect, b"s".to_vec())
            .unwrap();

        // Suspicion after detection is rejected.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-bad".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: detect_t.saturating_add(1),
                },
                detect_t,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-a".to_owned(),
                    kind,
                    suspected_from,
                },
                detect_t,
            )
            .unwrap();

        let expected_cause = if use_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));
        prop_assert_eq!(
            responder.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // After a takeover/undetermined incident, even a newly rotated key in
        // the server's lineage is refused for admission and attestation.
        let k3_signing = SigningKey::from_bytes(&[0x77; 32]);
        let k3 = k3_signing.verifying_key().to_bytes();
        prop_assume!(k3 != k1 && k3 != k2);
        responder.rotate("srv-a", k3, detect_t.saturating_add(1), 10).unwrap();
        prop_assert_eq!(
            responder.decision(&k3, "other-peer", detect_t.saturating_add(2)),
            Err(Refusal::HostileLineage)
        );
        let sig = k3_signing.sign(b"s").to_bytes();
        prop_assert_eq!(
            responder.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested { key: k3, signature: sig },
                detect_t.saturating_add(2),
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }

    #[test]
    fn key_compromise_revokes_only_named_keys_and_validates_lineage(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        seed_foreign in any::<[u8; 32]>(),
    ) {
        let k1 = SigningKey::from_bytes(&seed_k1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed_k2).verifying_key().to_bytes();
        let foreign = SigningKey::from_bytes(&seed_foreign).verifying_key().to_bytes();
        prop_assume!(k1 != k2 && foreign != k1 && foreign != k2);

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-honest", k1, 10).unwrap();
        responder.rotate("srv-honest", k2, 20, 50).unwrap();

        // Empty key set -> NoKeys.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-empty".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: 25,
                },
                30,
            ),
            Err(TakeoverError::NoKeys)
        );

        // Foreign key -> KeyNotInLineage.
        let mut foreign_set = BTreeSet::new();
        foreign_set.insert(foreign);
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-foreign".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: foreign_set },
                    suspected_from: 25,
                },
                30,
            ),
            Err(TakeoverError::KeyNotInLineage(foreign))
        );

        // Revoking only k1 leaves k2 and srv-honest enabled.
        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-k1".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: 25,
                },
                30,
            )
            .unwrap();
        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(responder.decision(&k1, "srv-honest", 31), Err(Refusal::RevokedKey));
        prop_assert!(responder.decision(&k2, "srv-honest", 31).is_ok());
    }
}
