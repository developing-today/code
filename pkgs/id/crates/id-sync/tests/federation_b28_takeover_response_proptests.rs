//! Property-based tests for federation slice B28 (`b28_takeover_response`).
//!
//! Covers `TakeoverResponder` server enrollment/rotation, `KeyCompromise` vs
//! `ServerTakeover`/`Undetermined` declarations, hostile-lineage admission and
//! re-attestation refusals, blast-radius windowing, and error paths.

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
            resp.admit("r1", String::from("obj-1"), k1, "srv-a", t_rec1, None, vec![1])
                .is_ok()
        );
        prop_assert!(
            resp.admit("r2", String::from("obj-2"), k2, "srv-a", t_rec2, None, vec![2])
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
            prop_assert!(br.in_window(Window::InSuspectedWindow).contains("obj-1"));
            prop_assert!(!br.in_window(Window::InSuspectedWindow).contains("obj-2"));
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
                String::from("obj-h"),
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
