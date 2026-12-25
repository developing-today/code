//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers server enrollment/rotation guards, `KeyCompromise` vs `ServerTakeover`
//! vs `Undetermined` response posture, blast-radius window partitioning
//! independent of `issuer_claimed_at`, hostile-lineage refusal for post-takeover
//! keys, and revalidation rules (witness vs hostile-lineage re-attestation).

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

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn blast_radius_partitions_prior_and_suspect_ignoring_issuer_claimed_time(
        seed in any::<[u8; 32]>(),
        suspected_from in 10u64..1_000u64,
        detect_delta in 0u64..500u64,
        admit_times in prop::collection::vec(1u64..1_500u64, 1..12),
        claimed_times in prop::collection::vec(prop::option::of(any::<u64>()), 1..12),
        use_undetermined in any::<bool>()
    ) {
        let detected_at = suspected_from.saturating_add(detect_delta);
        let sk = signing_key_from_seed(seed);
        let vk = sk.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-1", vk, 0).unwrap();
        prop_assert!(responder.is_server_enrolled("srv-1"));
        prop_assert_eq!(responder.server_count(), 1);
        prop_assert_eq!(
            responder.enroll_server("srv-1", vk, 0),
            Err(TakeoverError::DuplicateServer("srv-1".to_owned()))
        );

        let mut expected_prior = 0usize;
        let mut expected_suspect = 0usize;
        for (idx, &admitted_at) in admit_times.iter().enumerate() {
            let rec_id = format!("rec-{idx}");
            let mut obj_id = [0u8; 32];
            obj_id[0] = u8::try_from(idx % 256).unwrap_or(0);
            let claimed = claimed_times[idx % claimed_times.len()];
            responder
                .admit(&rec_id, obj_id, vk, "srv-1", admitted_at, claimed, b"payload".to_vec())
                .unwrap();
            if admitted_at < suspected_from {
                expected_prior += 1;
            } else {
                expected_suspect += 1;
            }
        }

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();

        let expected_cause = if use_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(blast.record_count(), admit_times.len());
        prop_assert_eq!(blast.count_in_window(Window::Prior), expected_prior);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), expected_suspect);
        prop_assert_eq!(
            blast.in_window(Window::Prior).len() + blast.in_window(Window::Suspect).len(),
            blast.record_count()
        );
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 1);

        for (rec_id, exp) in &blast.records {
            prop_assert_eq!(
                responder.historical_validity(rec_id),
                Some(HistoricalValidity::Indeterminate)
            );
            if exp.admitted_at < suspected_from {
                prop_assert_eq!(exp.window, Window::Prior);
                prop_assert!(matches!(exp.status, RecordStatus::Flagged { .. }), "expected RecordStatus::Flagged");
            } else {
                prop_assert_eq!(exp.window, Window::Suspect);
                prop_assert!(matches!(exp.status, RecordStatus::Quarantined { .. }), "expected RecordStatus::Quarantined");
            }
        }

        // Duplicate incident id must fail.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                detected_at,
            ),
            Err(TakeoverError::DuplicateIncident("inc-1".to_owned()))
        );
    }

    #[test]
    fn key_compromise_keeps_server_enabled_while_takeover_blocks_later_lineage_keys(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        admitted_at in 5u64..50u64,
        suspected_from in 50u64..100u64
    ) {
        prop_assume!(seed_a != seed_b && seed_b != seed_c && seed_a != seed_c);
        let sk_a = signing_key_from_seed(seed_a);
        let sk_b = signing_key_from_seed(seed_b);
        let sk_c = signing_key_from_seed(seed_c);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();
        let vk_c = sk_c.verifying_key().to_bytes();

        // KeyCompromise: only leaked key vk_a is revoked; rotated key vk_b remains usable.
        let mut kc = TakeoverResponder::new();
        kc.enroll_server("srv-kc", vk_a, 0).unwrap();
        kc.rotate("srv-kc", vk_b, 10, 5).unwrap();
        let payload = b"signed-record-bytes".to_vec();
        kc.admit("r1", [1u8; 32], vk_a, "srv-kc", admitted_at, None, payload.clone())
            .unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(vk_a);
        kc.declare(
            Declaration {
                incident_id: "kc-1".to_owned(),
                server: "srv-kc".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from,
            },
            suspected_from,
        )
        .unwrap();

        prop_assert_eq!(kc.hostile_incident_count(), 0);
        prop_assert_eq!(kc.decision(&vk_a, "srv-kc", suspected_from), Err(Refusal::RevokedKey));
        prop_assert_eq!(kc.decision(&vk_b, "srv-kc", suspected_from), Ok(()));

        // Honest rotated key vk_b may re-attest r1.
        let sig_b = sk_b.sign(&payload).to_bytes();
        let method = kc
            .revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: vk_b,
                    signature: sig_b,
                },
                suspected_from + 1,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(kc.historical_validity("r1"), Some(HistoricalValidity::Valid));

        // ServerTakeover: even a key enrolled later (vk_c) is refused and cannot re-attest.
        let mut to = TakeoverResponder::new();
        to.enroll_server("srv-to", vk_a, 0).unwrap();
        to.admit("r2", [2u8; 32], vk_a, "srv-to", admitted_at, None, payload.clone())
            .unwrap();
        to.declare(
            Declaration {
                incident_id: "to-1".to_owned(),
                server: "srv-to".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from,
            },
            suspected_from,
        )
        .unwrap();
        to.rotate("srv-to", vk_c, suspected_from + 1, 0).unwrap();
        prop_assert_eq!(
            to.decision(&vk_c, "other-peer", suspected_from + 2),
            Err(Refusal::HostileLineage)
        );
        let sig_c = sk_c.sign(&payload).to_bytes();
        prop_assert_eq!(
            to.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: vk_c,
                    signature: sig_c,
                },
                suspected_from + 2,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
        // Independent witness clears r2 when through >= admitted_at.
        let witness_method = to
            .revalidate(
                "r2",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                suspected_from + 2,
            )
            .unwrap();
        prop_assert_eq!(witness_method, RevalidationMethod::IndependentWitness);
        prop_assert_eq!(to.historical_validity("r2"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn declaration_validation_guards_hold(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        now in 0u64..10_000u64,
        future_delta in 1u64..100u64
    ) {
        prop_assume!(seed != other_seed);
        let vk = signing_key_from_seed(seed).verifying_key().to_bytes();
        let other_vk = signing_key_from_seed(other_seed).verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv", vk, 0).unwrap();

        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "i1".to_owned(),
                    server: "srv".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now.saturating_add(future_delta),
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "i2".to_owned(),
                    server: "missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("missing".to_owned()))
        );
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "i3".to_owned(),
                    server: "srv".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::new(),
                    },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );
        let mut foreign = BTreeSet::new();
        foreign.insert(other_vk);
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "i4".to_owned(),
                    server: "srv".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: foreign },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(other_vk))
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
