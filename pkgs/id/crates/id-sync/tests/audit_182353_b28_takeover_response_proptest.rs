#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_key_compromise_scopes_to_named_keys_and_allows_honest_server_reattestation(
        seed_leaked in prop::array::uniform32(any::<u8>()),
        seed_fresh in prop::array::uniform32(any::<u8>()),
        t_prior in 10u64..1_000,
        gap1 in 1u64..500,
        gap2 in 1u64..500,
        obj_prior in prop::array::uniform32(any::<u8>()),
        obj_suspect in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(seed_leaked != seed_fresh);

        let sk_leaked = SigningKey::from_bytes(&seed_leaked);
        let vk_leaked = sk_leaked.verifying_key().to_bytes();
        let sk_fresh = SigningKey::from_bytes(&seed_fresh);
        let vk_fresh = sk_fresh.verifying_key().to_bytes();

        let suspected_from = t_prior + gap1;
        let detected_at = suspected_from + gap2;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", vk_leaked, 1).unwrap();
        prop_assert_eq!(
            resp.enroll_server("srv-honest", vk_leaked, 1),
            Err(TakeoverError::DuplicateServer("srv-honest".to_owned()))
        );
        resp.rotate("srv-honest", vk_fresh, 2, 100).unwrap();

        resp.admit("rec-prior", obj_prior, vk_leaked, "srv-honest", t_prior, None, payload.clone())
            .unwrap();
        resp.admit(
            "rec-suspect",
            obj_suspect,
            vk_leaked,
            "srv-honest",
            suspected_from,
            None,
            payload.clone(),
        )
        .unwrap();
        resp.admit(
            "rec-clean",
            [0xEE; 32],
            vk_fresh,
            "srv-honest",
            suspected_from,
            None,
            payload.clone(),
        )
        .unwrap();

        // Validation failures: empty keys, unknown key, suspicion after detection.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-empty".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from,
                },
                detected_at,
            ),
            Err(TakeoverError::NoKeys)
        );
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "bad-after".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::from([vk_leaked]),
                    },
                    suspected_from: detected_at + 1,
                },
                detected_at,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::from([vk_leaked]),
                    },
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert_eq!(blast.in_window(Window::Prior), BTreeSet::from(["rec-prior".to_owned()]));
        prop_assert_eq!(blast.in_window(Window::Suspect), BTreeSet::from(["rec-suspect".to_owned()]));
        prop_assert!(!blast.records.contains_key("rec-clean"));
        prop_assert_eq!(resp.historical_validity("rec-prior"), Some(HistoricalValidity::Indeterminate));
        prop_assert_eq!(resp.historical_validity("rec-suspect"), Some(HistoricalValidity::Indeterminate));
        prop_assert_eq!(resp.historical_validity("rec-clean"), Some(HistoricalValidity::Valid));

        // Leaked key is refused; server itself and fresh key remain allowed.
        prop_assert_eq!(
            resp.decision(&vk_leaked, "srv-honest", detected_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(resp.decision(&vk_fresh, "srv-honest", detected_at), Ok(()));

        // Honest server's unrevoked fresh key MAY re-attest the quarantined record.
        let sig = sk_fresh.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: vk_fresh,
                    signature: sig,
                },
                detected_at + 1,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(resp.historical_validity("rec-suspect"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn prop_takeover_and_undetermined_block_hostile_lineage_and_attestation(
        seed_k1 in prop::array::uniform32(any::<u8>()),
        seed_k2_post in prop::array::uniform32(any::<u8>()),
        seed_ext in prop::array::uniform32(any::<u8>()),
        undetermined in any::<bool>(),
        suspected_from in 10u64..1_000,
        delta in 0u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(seed_k1 != seed_k2_post && seed_k1 != seed_ext && seed_k2_post != seed_ext);

        let sk1 = SigningKey::from_bytes(&seed_k1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sk2_post = SigningKey::from_bytes(&seed_k2_post);
        let vk2_post = sk2_post.verifying_key().to_bytes();
        let sk_ext = SigningKey::from_bytes(&seed_ext);
        let vk_ext = sk_ext.verifying_key().to_bytes();

        let detected_at = suspected_from + delta;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-bad", vk1, 1).unwrap();
        resp.admit("r-bad", [0x10; 32], vk1, "srv-bad", suspected_from, None, payload.clone())
            .unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert_eq!(blast.record_count(), 1);
        prop_assert_eq!(blast.object_count(), 1);
        prop_assert!(
            matches!(
                resp.record("r-bad").unwrap().status,
                RecordStatus::Quarantined { .. }
            ),
            "expected Quarantined"
        );

        // Duplicate incident id rejected.
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "inc-takeover".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                detected_at,
            ),
            Err(TakeoverError::DuplicateIncident("inc-takeover".to_owned()))
        );

        // Even if the hostile server rotates to a new key later, its lineage is still refused
        // even when supplied via a different peer id.
        resp.rotate("srv-bad", vk2_post, detected_at + 1, 100).unwrap();
        prop_assert_eq!(
            resp.decision(&vk2_post, "other-relay", detected_at + 2),
            Err(Refusal::HostileLineage)
        );
        prop_assert_eq!(
            resp.decision(&vk_ext, "srv-bad", detected_at + 2),
            Err(Refusal::DisabledPeer)
        );

        // Post-takeover key of the hostile server CANNOT attest for the quarantined record.
        let hostile_sig = sk2_post.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "r-bad",
                &RevalidationEvidence::Reattested {
                    key: vk2_post,
                    signature: hostile_sig,
                },
                detected_at + 3,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // An independent external unrevoked key CAN re-attest it.
        let ext_sig = sk_ext.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "r-bad",
                &RevalidationEvidence::Reattested {
                    key: vk_ext,
                    signature: ext_sig,
                },
                detected_at + 4,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(resp.historical_validity("r-bad"), Some(HistoricalValidity::Valid));
    }
}
