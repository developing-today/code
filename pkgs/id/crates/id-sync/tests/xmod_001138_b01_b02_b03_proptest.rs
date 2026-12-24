//! Cross-module property-based tests for `id-sync` federation slices
//! B01 (`b01_key_lifecycle`), B02 (`b02_key_revocation`), and
//! B03 (`b03_replay_guard`).
//!
//! Run `20261223-001138` (Rank 3 seeded slice).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// B01: `KeyLineage` enrolls generation 1, rejects duplicate keys and
    /// non-monotonic rotation times, verifies both generations during overlap,
    /// and expires the old generation strictly at `rotate_at + overlap`.
    #[test]
    fn prop_b01_key_lineage_rotation_overlap_and_expiry(
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 1..96),
        enroll_at in 10u64..1_000,
        rotate_gap in 1u64..200,
        overlap in 1u64..200,
    ) {
        prop_assume!(seed_1 != seed_2);
        let sk1 = SigningKey::from_bytes(&seed_1);
        let pk1 = sk1.verifying_key().to_bytes();
        let sig1 = sk1.sign(&msg).to_bytes();

        let sk2 = SigningKey::from_bytes(&seed_2);
        let pk2 = sk2.verifying_key().to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        let rotate_at = enroll_at + rotate_gap;

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(pk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(pk2, enroll_at), Err(LifecycleError::AlreadyEnrolled));
        prop_assert_eq!(
            lineage.rotate(pk1, rotate_at, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert!(matches!(
            lineage.rotate(pk2, enroll_at, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. })
        ), "expected Err(NonMonotonicRotation)");

        prop_assert_eq!(lineage.rotate(pk2, rotate_at, overlap), Ok(2));

        // During overlap [rotate_at, rotate_at + overlap), both keys verify.
        let attr1 = match lineage.verify_at(&pk1, &msg, &sig1, rotate_at) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("pk1 verify in overlap failed: {err}"))),
        };
        prop_assert_eq!(attr1.generation, 1);

        let attr2 = match lineage.verify_at(&pk2, &msg, &sig2, rotate_at) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("pk2 verify in overlap failed: {err}"))),
        };
        prop_assert_eq!(attr2.generation, 2);

        // At rotate_at + overlap (exclusive bound), generation 1 is no longer valid.
        prop_assert!(matches!(
            lineage.verify_at(&pk1, &msg, &sig1, rotate_at + overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected Err(KeyNotValidAtTime)");
        prop_assert!(lineage.verify_at(&pk2, &msg, &sig2, rotate_at + overlap).is_ok());
    }

    /// B02: Retroactive revocation flags records admitted before `effective_from`
    /// (still releasable, historically `Indeterminate`) and quarantines records
    /// admitted at or after `effective_from` (withheld until explicit revalidation);
    /// re-attestation succeeds under an unrevoked key and fails under a revoked key.
    #[test]
    fn prop_b02_revocation_flag_quarantine_and_revalidation(
        bad_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        prior_at in 10u64..500,
        gap in 1u64..100,
    ) {
        prop_assume!(bad_seed != good_seed);
        let sk_bad = SigningKey::from_bytes(&bad_seed);
        let pk_bad = sk_bad.verifying_key().to_bytes();
        let sk_good = SigningKey::from_bytes(&good_seed);
        let pk_good = sk_good.verifying_key().to_bytes();

        let effective_from = prior_at + gap;
        let suspect_at = effective_from;
        let recorded_at = suspect_at + 10;

        let mut reg = RevocationRegistry::new();
        prop_assert!(
            reg.admit(
                "r-prior".to_owned(),
                pk_bad,
                "peer-1".to_owned(),
                prior_at,
                1,
                None,
                payload.clone(),
            )
            .is_ok()
        );
        prop_assert!(
            reg.admit(
                "r-suspect".to_owned(),
                pk_bad,
                "peer-1".to_owned(),
                suspect_at,
                1,
                None,
                payload.clone(),
            )
            .is_ok()
        );

        // Inverted interval is rejected.
        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(pk_bad),
            effective_from,
            effective_until: Some(effective_from),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at,
        };
        prop_assert!(matches!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err(InvertedInterval)");

        // Apply indefinite key compromise revocation.
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(pk_bad),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at,
        };
        let affected = match reg.apply_revocation(rev) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("apply_revocation failed: {err}"))),
        };
        prop_assert_eq!(affected.len(), 2);
        prop_assert_eq!(
            reg.admission_decision(&pk_bad, "peer-1", recorded_at),
            Decision::Deny(DenyReason::RevokedKey)
        );

        // Prior record is Flagged (still releasable, historically Indeterminate).
        let Some(rec_prior) = reg.find_record("r-prior") else {
            return Err(TestCaseError::fail("r-prior missing"));
        };
        prop_assert!(matches!(rec_prior.status, RecordStatus::Flagged { .. }), "expected Flagged");
        prop_assert!(rec_prior.status.is_releasable());
        prop_assert_eq!(rec_prior.status.historical_validity(), HistoricalValidity::Indeterminate);

        // Suspect record is Quarantined (not releasable).
        let Some(rec_suspect) = reg.find_record("r-suspect") else {
            return Err(TestCaseError::fail("r-suspect missing"));
        };
        prop_assert!(matches!(rec_suspect.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
        prop_assert!(!rec_suspect.status.is_releasable());

        // Revalidating with a revoked attesting key fails.
        let bad_attest = RevalidationEvidence::Reattested {
            key: pk_bad,
            signature: sk_bad.sign(&payload).to_bytes(),
        };
        prop_assert_eq!(
            reg.revalidate("r-suspect", &bad_attest, recorded_at + 1),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Revalidating with an unrevoked key clears quarantine.
        let good_attest = RevalidationEvidence::Reattested {
            key: pk_good,
            signature: sk_good.sign(&payload).to_bytes(),
        };
        prop_assert_eq!(
            reg.revalidate("r-suspect", &good_attest, recorded_at + 1),
            Ok(RevalidationMethod::Reattestation)
        );
        // Independent witness covering prior_at clears r-prior.
        prop_assert_eq!(
            reg.revalidate(
                "r-prior",
                &RevalidationEvidence::WitnessedGoodThrough { through: prior_at },
                recorded_at + 1,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
    }

    /// B03: `ReplayGuard` rejects all-zero event IDs, enforces freshness bounds,
    /// distinguishes `Replay` from `BindingConflict`, refuses saturation without
    /// evicting live entries, and fails closed on `ClockRegressed`.
    #[test]
    fn prop_b03_replay_guard_freshness_conflict_saturation_and_clock_guard(
        ev1_id in any::<[u8; 32]>(),
        ev2_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        max_age in 10u64..500,
        max_skew in 1u64..50,
    ) {
        prop_assume!(ev1_id != [0u8; 32]);
        prop_assume!(ev2_id != [0u8; 32]);
        prop_assume!(ev1_id != ev2_id);
        prop_assume!(digest_a != digest_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        // All-zero event ID is structurally malformed.
        let zero_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: digest_a,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(zero_ev, now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err(MalformedEnvelope)");

        // Future skew and expired events are rejected.
        let future_ev = PresentedEvent {
            event_id: ev1_id,
            payload_digest: digest_a,
            issued_at: now + max_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_ev, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected Err(NotYetValid)");

        let expired_ev = PresentedEvent {
            event_id: ev1_id,
            payload_digest: digest_a,
            issued_at: now - max_age - 1,
        };
        prop_assert!(matches!(
            guard.admit(expired_ev, now),
            Err(ReplayError::Expired { .. })
        ), "expected Err(Expired)");

        // First valid admission succeeds.
        let ev1 = PresentedEvent {
            event_id: ev1_id,
            payload_digest: digest_a,
            issued_at: now,
        };
        prop_assert!(guard.admit(ev1.clone(), now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical re-presentation yields Replay; altered digest yields BindingConflict.
        prop_assert!(matches!(guard.admit(ev1, now), Err(ReplayError::Replay { .. })), "expected Err(Replay)");
        let conflict = PresentedEvent {
            event_id: ev1_id,
            payload_digest: digest_b,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict { .. })
        ), "expected Err(BindingConflict)");

        // Capacity=1 is full with live ev1: new event fails with LedgerSaturated.
        let ev2 = PresentedEvent {
            event_id: ev2_id,
            payload_digest: digest_b,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(ev2.clone(), now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        ), "expected Err(LedgerSaturated)");

        // Clock regression fails closed.
        prop_assert!(matches!(
            guard.admit(ev2, now - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected Err(ClockRegressed)");
    }
}
