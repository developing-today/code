//! Cross-module property-based tests for federation slices
//! `b01_key_lifecycle`, `b03_replay_guard`, and `b32_ingest_gate` (#4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow as ReplayFreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow as GateFreshnessWindow, IngestGate, IngressPath, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #[test]
    fn key_lineage_rotation_preserves_history_and_bounds_overlap(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        enroll_at in 10_u64..1_000,
        delta in 1_u64..500,
        overlap in 0_u64..200,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.rotate(vk_a, enroll_at, overlap), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(vk_a, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(vk_b, enroll_at + 1), Err(LifecycleError::AlreadyEnrolled));

        let sig_a = sk_a.sign(&payload).to_bytes();
        let sig_b = sk_b.sign(&payload).to_bytes();

        // Non-monotonic rotation is refused.
        prop_assert_eq!(
            lineage.rotate(vk_b, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: enroll_at,
                at: enroll_at,
            })
        );

        let rotate_at = enroll_at + delta;
        // Duplicate key rotation is refused.
        prop_assert_eq!(lineage.rotate(vk_a, rotate_at, overlap), Err(LifecycleError::DuplicateKey));
        prop_assert_eq!(lineage.rotate(vk_b, rotate_at, overlap), Ok(2));

        // Historical event signed during generation 1 still verifies and attributes to gen 1.
        let att_hist = lineage.verify_at(&vk_a, &payload, &sig_a, enroll_at).unwrap();
        prop_assert_eq!(att_hist.generation, 1);
        prop_assert_eq!(att_hist.fingerprint, lineage.generations()[0].fingerprint());

        // After overlap closes, generation 1 cannot sign new events.
        let after_overlap = rotate_at.saturating_add(overlap);
        prop_assert_eq!(
            lineage.verify_at(&vk_a, &payload, &sig_a, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: after_overlap,
            })
        );

        // Generation 2 is valid at and after rotate_at, invalid strictly before.
        prop_assert_eq!(
            lineage.verify_at(&vk_b, &payload, &sig_b, rotate_at - 1),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 2,
                at: rotate_at - 1,
            })
        );
        let att_new = lineage.verify_at(&vk_b, &payload, &sig_b, rotate_at).unwrap();
        prop_assert_eq!(att_new.generation, 2);
    }

    #[test]
    fn replay_guard_enforces_freshness_replay_binding_and_capacity(
        id_a in prop::array::uniform32(any::<u8>()),
        id_b in prop::array::uniform32(any::<u8>()),
        digest_a in prop::array::uniform32(any::<u8>()),
        digest_b in prop::array::uniform32(any::<u8>()),
        max_age in 10_u64..500,
        max_future_skew in 0_u64..100,
        now in 1_000_u64..10_000,
    ) {
        prop_assume!(id_a != [0u8; 32] && id_b != [0u8; 32] && id_a != id_b);
        prop_assume!(digest_a != digest_b);

        let window = ReplayFreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        // Null event ID is always MalformedEnvelope.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: digest_a,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(malformed, now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err");

        // First fresh admission succeeds.
        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest: digest_a,
            issued_at: now,
        };
        let accepted = guard.admit(ev_a, now).unwrap();
        prop_assert_eq!(accepted.fresh_until, now + max_age);
        prop_assert_eq!(guard.ledger_len(), 1);

        // Exact re-presentation is Replay.
        prop_assert_eq!(
            guard.admit(ev_a, now),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Same ID with changed payload digest is BindingConflict.
        let conflict = PresentedEvent {
            event_id: id_a,
            payload_digest: digest_b,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Capacity=1 is saturated while ev_a is live.
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest: digest_b,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(ev_b, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Regressed clock fails closed.
        prop_assert_eq!(
            guard.admit(ev_b, now - 1),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: now - 1,
            })
        );

        // Once ev_a ages out, ev_a is Expired (never re-admitted) and ev_b fits.
        let later = now + max_age + 1;
        prop_assert!(matches!(
            guard.admit(ev_a, later),
            Err(ReplayError::Expired { .. })
        ), "expected Err");
        let ev_b_later = PresentedEvent {
            event_id: id_b,
            payload_digest: digest_b,
            issued_at: later,
        };
        prop_assert!(guard.admit(ev_b_later, later).is_ok());
    }

    #[test]
    fn b01_b03_b32_agree_on_freshness_replay_and_path_uniformity(
        signer_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        max_age in 10_u64..500,
        max_future_skew in 0_u64..100,
        now in 2_000_u64..20_000,
        offset in -600_i64..600_i64,
        path in arb_ingress_path(),
    ) {
        prop_assume!(event_id != [0u8; 32]);

        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();

        let issued_at = now.saturating_add_signed(offset);

        // Enroll signer in B01 lineage covering all times >= 0.
        let mut lineage = KeyLineage::new();
        lineage.enroll(vk, 0).unwrap();

        let env = sign_envelope(&sk, "alice", "world:alpha", &payload, event_id, issued_at);
        // Verify B01 verifies the exact same preimage signature.
        let sig = env.signature.unwrap();
        let att = lineage.verify_at(&vk, &env.preimage(), &sig, issued_at).unwrap();
        prop_assert_eq!(att.generation, 1);

        let mut scopes = BTreeSet::new();
        scopes.insert("world:alpha".to_owned());
        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: vk,
            scopes,
        };

        let mut gate = IngestGate::new(
            vec![auth],
            GateFreshnessWindow {
                max_age,
                max_future_skew,
            },
        );
        let mut guard = ReplayGuard::new(
            ReplayFreshnessWindow {
                max_age,
                max_future_skew,
            },
            16,
        );

        let presented = PresentedEvent {
            event_id,
            payload_digest: payload_digest(&payload),
            issued_at,
        };

        let gate_res = gate.admit(path, &env, now);
        let guard_res = guard.admit(presented, now);

        // Both B32 and B03 must agree on accept vs. future-skew vs. stale.
        match (&gate_res, &guard_res) {
            (Ok(adm), Ok(_)) => {
                prop_assert_eq!(adm.path, path);
                prop_assert_eq!(adm.event_id, event_id);
                prop_assert!(gate.is_admitted(&event_id));
                // Replaying across EVERY ingress path must fail with RejectReason::Replay.
                for other_path in IngressPath::ALL {
                    prop_assert_eq!(gate.admit(other_path, &env, now), Err(RejectReason::Replay));
                }
            }
            (Err(RejectReason::FutureSkew), Err(ReplayError::NotYetValid { .. }))
            | (Err(RejectReason::Stale), Err(ReplayError::Expired { .. })) => {
                prop_assert_eq!(gate.admitted_count(), 0);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "B32/B03 freshness disagreement: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn ingest_gate_fails_closed_on_unsigned_mismatch_tamper_and_scope(
        signer_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let other_sk = SigningKey::from_bytes(&other_seed);
        let other_vk = other_sk.verifying_key().to_bytes();
        prop_assume!(vk != other_vk);

        let mut scopes = BTreeSet::new();
        scopes.insert("allowed".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            GateFreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );

        let base = sign_envelope(&sk, "alice", "allowed", &payload, event_id, 1_000);

        // 1. Unsigned
        let mut unsigned = base.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 1_000), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown = sign_envelope(&other_sk, "bob", "allowed", &payload, event_id, 1_000);
        prop_assert_eq!(gate.admit(path, &unknown, 1_000), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch
        let mismatch = sign_envelope(&sk, "mallory", "allowed", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &mismatch, 1_000),
            Err(RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. Tampered payload bytes (signature over digest still valid, semantic digest fails)
        let mut bad_payload = base.clone();
        bad_payload.payload[0] ^= 0xFF;
        prop_assert_eq!(
            gate.admit(path, &bad_payload, 1_000),
            Err(RejectReason::SemanticInvalid)
        );

        // 5. Unauthorized scope
        let unauth = sign_envelope(&sk, "alice", "forbidden", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &unauth, 1_000),
            Err(RejectReason::NotAuthorized {
                scope: "forbidden".to_owned(),
            })
        );

        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
