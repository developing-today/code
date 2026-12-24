//! Cross-module property-based tests for `b01_key_lifecycle`, `b02_key_revocation`,
//! and `b03_replay_guard` (`id-sync` audit batch `20261223-200548`).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, RecordStatus, RevalidationEvidence, RevalidationMethod, RevocationError,
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `KeyLineage` enrollment and rotation overlap windows preserve per-generation
    /// attribution while `ReplayGuard` enforces single admission, replay refusal,
    /// and binding-conflict detection on the same `EventId`.
    #[test]
    fn key_lineage_rotation_overlap_revocation_and_replay_guard_pipeline(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload_digest in any::<PayloadId>(),
        alt_digest in any::<PayloadId>(),
        t0 in 100u64..5_000u64,
        rot_delta in 10u64..200u64,
        overlap in 5u64..50u64,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        prop_assume!(payload_digest != alt_digest);
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2);

        let t_rot = t0 + rot_delta;
        let mut lineage = KeyLineage::new();
        let g1 = lineage
            .enroll(pk1, t0)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e}")))?;
        prop_assert_eq!(g1, 1);

        let g2 = lineage
            .rotate(pk2, t_rot, overlap)
            .map_err(|e| TestCaseError::fail(format!("rotate failed: {e}")))?;
        prop_assert_eq!(g2, 2);

        let msg1 = b"event-under-gen1";
        let sig1 = sk1.sign(msg1).to_bytes();
        let attr1 = lineage
            .verify_at(&pk1, msg1, &sig1, t_rot)
            .map_err(|e| TestCaseError::fail(format!("overlap verify_at failed: {e}")))?;
        prop_assert_eq!(attr1.generation, 1);

        // After overlap ends, gen1 is no longer valid.
        prop_assert!(matches!(
            lineage.verify_at(&pk1, msg1, &sig1, t_rot + overlap + 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected KeyNotValidAtTime");

        let msg2 = b"event-under-gen2";
        let sig2 = sk2.sign(msg2).to_bytes();
        let attr2 = lineage
            .verify_at(&pk2, msg2, &sig2, t_rot)
            .map_err(|e| TestCaseError::fail(format!("gen2 verify_at failed: {e}")))?;
        prop_assert_eq!(attr2.generation, 2);

        // Admit into ReplayGuard and verify replay + binding conflict detection.
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
            16,
        );
        let ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: t_rot,
        };
        let accepted = guard
            .admit(ev.clone(), t_rot + 1)
            .map_err(|e| TestCaseError::fail(format!("replay guard admit failed: {e}")))?;
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(guard.ledger_len(), 1);

        prop_assert!(matches!(
            guard.admit(ev, t_rot + 2),
            Err(ReplayError::Replay { .. })
        ), "expected Replay");

        let conflicting = PresentedEvent {
            event_id,
            payload_digest: alt_digest,
            issued_at: t_rot,
        };
        prop_assert!(matches!(
            guard.admit(conflicting, t_rot + 2),
            Err(ReplayError::BindingConflict { .. })
        ), "expected BindingConflict");
    }

    /// `RevocationRegistry::apply_revocation` flags pre-effective records, quarantines
    /// at/after-effective records, blocks future admissions, and enforces witness bounds
    /// during `revalidate`.
    #[test]
    fn revocation_sweep_quarantines_or_flags_and_revalidates_with_witness(
        seed in any::<[u8; 32]>(),
        t_before in 100u64..1_000u64,
        gap in 5u64..200u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let effective_from = t_before + gap;
        let t_after = effective_from + 1;

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-before".to_owned(),
            pk,
            "peer-1".to_owned(),
            t_before,
            1,
            Some(t_before),
            b"before".to_vec(),
        )
        .map_err(|e| TestCaseError::fail(format!("admit before failed: {e}")))?;

        reg.admit(
            "rec-after".to_owned(),
            pk,
            "peer-1".to_owned(),
            t_after,
            1,
            Some(t_after),
            b"after".to_vec(),
        )
        .map_err(|e| TestCaseError::fail(format!("admit after failed: {e}")))?;

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(pk),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_after + 5,
            })
            .map_err(|e| TestCaseError::fail(format!("apply_revocation failed: {e}")))?;
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-after".to_owned()]);

        let rec_before = reg
            .find_record("rec-before")
            .ok_or_else(|| TestCaseError::fail("missing rec-before"))?;
        let rec_after = reg
            .find_record("rec-after")
            .ok_or_else(|| TestCaseError::fail("missing rec-after"))?;

        prop_assert!(matches!(
            rec_before.status,
            RecordStatus::Flagged {
                cause: AffectCause::AdmittedBeforeRevocation,
                ..
            }
        ), "expected AdmittedBeforeRevocation");
        prop_assert!(matches!(
            rec_after.status,
            RecordStatus::Quarantined {
                cause: AffectCause::AdmittedUnderRevocation,
                ..
            }
        ), "expected AdmittedUnderRevocation");
        prop_assert!(!rec_after.status.is_releasable());
        prop_assert!(reg.is_key_blocked_at(&pk, t_after + 10));

        // New admission under revoked key is rejected.
        let blocked = reg.admit(
            "rec-blocked".to_owned(),
            pk,
            "peer-1".to_owned(),
            t_after + 10,
            1,
            None,
            b"blocked".to_vec(),
        );
        prop_assert_eq!(blocked.err(), Some(RevocationError::RevokedKey));

        // Witness earlier than admitted_at is rejected; witness >= admitted_at clears quarantine.
        let bad_wit = reg.revalidate(
            "rec-after",
            &RevalidationEvidence::WitnessedGoodThrough {
                through: t_after - 1,
            },
            t_after + 20,
        );
        prop_assert!(matches!(bad_wit, Err(RevocationError::InsufficientWitness { .. })), "expected InsufficientWitness");

        let ok_wit = reg
            .revalidate(
                "rec-after",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_after },
                t_after + 20,
            )
            .map_err(|e| TestCaseError::fail(format!("revalidate failed: {e}")))?;
        prop_assert_eq!(ok_wit, RevalidationMethod::IndependentWitness);
        let cleared = reg
            .find_record("rec-after")
            .ok_or_else(|| TestCaseError::fail("missing rec-after after revalidate"))?;
        prop_assert!(cleared.status.is_releasable());
    }

    /// `ReplayGuard` rejects zero `EventId`, expired events, future-skewed events,
    /// and backwards clock regression without mutating ledger size.
    #[test]
    fn replay_guard_freshness_malformed_and_clock_regression_guards(
        event_id in any::<EventId>(),
        payload_digest in any::<PayloadId>(),
        issued_at in 500u64..10_000u64,
        max_age in 10u64..100u64,
        max_future_skew in 5u64..50u64,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);

        // Zero EventId is malformed.
        let zero_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        prop_assert!(matches!(
            guard.admit(zero_ev, issued_at),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected MalformedEnvelope");

        // Future-skewed event is NotYetValid.
        let future_ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: issued_at + max_future_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_ev, issued_at),
            Err(ReplayError::NotYetValid { .. })
        ), "expected NotYetValid");

        // Stale event is Expired. Probe on a separate guard: production
        // admit() advances highest_now on every non-malformed presentation
        // (b03_replay_guard.rs:336), so a stale probe at a far-future `now`
        // would make the later valid admit a ClockRegressed on this guard.
        let stale_ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        let mut stale_guard = ReplayGuard::new(window, 8);
        prop_assert!(matches!(
            stale_guard.admit(stale_ev, issued_at + max_age + 1),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");
        prop_assert_eq!(stale_guard.ledger_len(), 0);

        // Valid admit advances highest_now; a regressed `now` fails closed.
        let valid_ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        prop_assert!(guard.admit(valid_ev, issued_at + 2).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        let mut next_id = event_id;
        next_id[0] ^= 0x01;
        prop_assume!(next_id != [0u8; 32]);
        let regressed_ev = PresentedEvent {
            event_id: next_id,
            payload_digest,
            issued_at,
        };
        prop_assert!(guard.admit(regressed_ev, issued_at + 1).is_err());
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}
