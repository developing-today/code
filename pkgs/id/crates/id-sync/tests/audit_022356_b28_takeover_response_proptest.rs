//! Property-based invariants for `federation::slices::b28_takeover_response`.
//!
//! Covers server enrollment and key rotation, immediate revocation on
//! `KeyCompromise` vs `ServerTakeover` vs `Undetermined`, `BlastRadius`
//! `Prior`/`Suspect` window partitioning by local admission time (ignoring
//! backdated `issuer_claimed_at`), `HostileLineage` enforcement against newly
//! rotated keys, `AttestingKeyInHostileLineage` revalidation blocking, and
//! all `TakeoverError` / `Refusal` paths.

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
    fn key_compromise_vs_takeover_blast_radius_and_revalidation_invariants(
        seed_k1 in any::<[u8; 32]>(),
        seed_k2 in any::<[u8; 32]>(),
        seed_k3 in any::<[u8; 32]>(),
        seed_ext in any::<[u8; 32]>(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        t_enroll in 10u64..1_000,
        step1 in 5u64..100,
        step2 in 5u64..100,
        step3 in 5u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed_k1);
        let sk2 = SigningKey::from_bytes(&seed_k2);
        let sk3 = SigningKey::from_bytes(&seed_k3);
        let sk_ext = SigningKey::from_bytes(&seed_ext);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        let vk3 = sk3.verifying_key().to_bytes();
        let vk_ext = sk_ext.verifying_key().to_bytes();
        prop_assume!(
            vk1 != vk2 && vk1 != vk3 && vk1 != vk_ext
                && vk2 != vk3 && vk2 != vk_ext && vk3 != vk_ext
        );

        let t_prior = t_enroll.saturating_add(step1);
        let t_suspect = t_prior.saturating_add(step2);
        let t_detect = t_suspect.saturating_add(step3);

        // Scenario A: KeyCompromise on k1 leaves server honest and k2 usable.
        let mut resp_kc = TakeoverResponder::new();
        prop_assert_eq!(resp_kc.enroll_server("srv-1", vk1, t_enroll), Ok(()));
        prop_assert_eq!(resp_kc.rotate("srv-1", vk2, t_prior, 20), Ok(()));
        prop_assert_eq!(resp_kc.server_count(), 1);
        prop_assert!(resp_kc.is_server_enrolled("srv-1"));

        prop_assert_eq!(
            resp_kc.admit("rec-prior", obj1, vk1, "srv-1", t_prior, Some(0), payload.clone()),
            Ok(())
        );
        // Backdated issuer_claimed_at (0) must NOT move a suspect record into Prior.
        prop_assert_eq!(
            resp_kc.admit("rec-suspect", obj2, vk1, "srv-1", t_suspect, Some(0), payload.clone()),
            Ok(())
        );

        let mut leaked = BTreeSet::new();
        leaked.insert(vk1);
        let br_res = resp_kc.declare(
            Declaration {
                incident_id: "inc-kc".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from: t_suspect,
            },
            t_detect,
        );
        prop_assert!(br_res.is_ok());
        let Ok(br) = br_res else {
            return Ok(());
        };
        prop_assert_eq!(br.cause, Cause::KeyCompromise);
        prop_assert!(!br.cause.server_hostile());
        prop_assert_eq!(br.record_count(), 2);
        prop_assert_eq!(br.count_in_window(Window::Prior), 1);
        prop_assert_eq!(br.count_in_window(Window::Suspect), 1);
        prop_assert!(br.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(br.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert_eq!(resp_kc.hostile_incident_count(), 0);

        // k1 refused, k2 still allowed after KeyCompromise.
        prop_assert_eq!(resp_kc.decision(&vk1, "srv-1", t_detect), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp_kc.decision(&vk2, "srv-1", t_detect), Ok(()));
        prop_assert_eq!(
            resp_kc.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // Honest server's newer key k2 can re-attest rec-suspect.
        let sig_k2 = sk2.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp_kc.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: vk2,
                    signature: sig_k2,
                },
                t_detect.saturating_add(1),
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(
            resp_kc.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Valid)
        );

        // Scenario B: ServerTakeover disables peer and blocks hostile-lineage keys.
        let mut resp_to = TakeoverResponder::new();
        prop_assert_eq!(resp_to.enroll_server("srv-1", vk1, t_enroll), Ok(()));
        prop_assert_eq!(
            resp_to.admit("rec-1", obj1, vk1, "srv-1", t_suspect, Some(0), payload.clone()),
            Ok(())
        );
        let to_res = resp_to.declare(
            Declaration {
                incident_id: "inc-to".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: t_suspect,
            },
            t_detect,
        );
        prop_assert!(to_res.is_ok());
        prop_assert_eq!(resp_to.hostile_incident_count(), 1);
        prop_assert_eq!(resp_to.incident_count(), 1);

        // Even a key enrolled later in the server's lineage is rejected as HostileLineage
        // and cannot attest for records touched by the takeover.
        prop_assert_eq!(resp_to.rotate("srv-1", vk3, t_detect.saturating_add(1), 10), Ok(()));
        prop_assert_eq!(
            resp_to.decision(&vk3, "other-peer", t_detect.saturating_add(2)),
            Err(Refusal::HostileLineage)
        );
        prop_assert_eq!(
            resp_to.decision(&vk_ext, "srv-1", t_detect.saturating_add(2)),
            Err(Refusal::DisabledPeer)
        );

        let sig_k3 = sk3.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp_to.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: vk3,
                    signature: sig_k3,
                },
                t_detect.saturating_add(2),
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // External unrevoked key can re-attest rec-1.
        let sig_ext = sk_ext.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp_to.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: vk_ext,
                    signature: sig_ext,
                },
                t_detect.saturating_add(2),
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    #[test]
    fn undetermined_conflated_with_takeover_and_error_paths(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t0 in 10u64..1_000,
    ) {
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.enroll_server("srv-a", vk1, t0), Ok(()));
        prop_assert_eq!(
            resp.enroll_server("srv-a", vk2, t0),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );
        prop_assert_eq!(
            resp.rotate("missing", vk2, t0.saturating_add(1), 5),
            Err(TakeoverError::UnknownServer("missing".to_owned()))
        );

        // Suspicion after detection
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i1".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: t0.saturating_add(10),
                },
                t0,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // KeyCompromise with empty keys or unknown key
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i2".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: t0,
                },
                t0,
            ),
            Err(TakeoverError::NoKeys)
        );

        let mut foreign = BTreeSet::new();
        foreign.insert(vk2);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i3".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: foreign },
                    suspected_from: t0,
                },
                t0,
            ),
            Err(TakeoverError::KeyNotInLineage(vk2))
        );

        // Undetermined gets Indeterminate cause and server_hostile() == true
        let ok_br = resp.declare(
            Declaration {
                incident_id: "i-undet".to_owned(),
                server: "srv-a".to_owned(),
                kind: IncidentKind::Undetermined,
                suspected_from: t0,
            },
            t0.saturating_add(5),
        );
        prop_assert!(ok_br.is_ok());
        if let Ok(br) = ok_br {
            prop_assert_eq!(br.cause, Cause::Indeterminate);
            prop_assert!(br.cause.server_hostile());
            prop_assert!(br.is_empty());
            prop_assert_eq!(br.object_count(), 0);
        }
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i-undet".to_owned(),
                    server: "srv-a".to_owned(),
                    kind: IncidentKind::Undetermined,
                    suspected_from: t0,
                },
                t0.saturating_add(6),
            ),
            Err(TakeoverError::DuplicateIncident("i-undet".to_owned()))
        );
    }
}

#[test]
fn enum_labels_are_stable() {
    assert_eq!(Cause::KeyCompromise.label(), "key_compromise");
    assert_eq!(Cause::ServerTakeover.label(), "server_takeover");
    assert_eq!(Cause::Indeterminate.label(), "indeterminate");
    assert_eq!(Window::Prior.label(), "prior");
    assert_eq!(Window::Suspect.label(), "suspect");
    assert_eq!(Refusal::RevokedKey.label(), "revoked_key");
    assert_eq!(Refusal::DisabledPeer.label(), "disabled_peer");
    assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");
}
