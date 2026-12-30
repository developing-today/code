//! Property-based tests for [`id_sync::federation::slices::b02_key_revocation`].
//!
//! Covers [`RevocationRegistry`] summary conservation, `Flagged -> Quarantined`
//! escalation without de-escalation, bounded-interval `effective_until` sweep
//! exclusion, `issuer_claimed_at` independence, immutable `signed_bytes` and
//! `admission_evidence`, and witness/Ed25519 revalidation error paths.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn sweep_escalation_summary_conservation_and_issuer_clock_independence(
        seed in any::<[u8; 32]>(),
        t_early in 10_u64..=100_u64,
        gap_mid in 1_u64..=100_u64,
        gap_late in 1_u64..=100_u64,
        claimed_a in prop::option::of(any::<u64>()),
        claimed_b in prop::option::of(any::<u64>()),
        payload_a in prop::collection::vec(any::<u8>(), 1..=32),
        payload_b in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let t_mid = t_early + gap_mid;
        let t_late = t_mid + gap_late;

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit(
                "rec-early".to_owned(),
                key,
                "peer-alpha".to_owned(),
                t_early,
                1,
                claimed_a,
                payload_a.clone(),
            ),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit(
                "rec-mid".to_owned(),
                key,
                "peer-alpha".to_owned(),
                t_mid,
                2,
                claimed_b,
                payload_b.clone(),
            ),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit(
                "rec-late".to_owned(),
                key,
                "peer-alpha".to_owned(),
                t_late,
                3,
                None,
                b"late".to_vec(),
            ),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit(
                "rec-early".to_owned(),
                key,
                "peer-alpha".to_owned(),
                t_late + 1,
                4,
                None,
                b"dup".to_vec(),
            ),
            Err(RevocationError::DuplicateRecordId("rec-early".to_owned()))
        );

        // Bounded revocation covering [t_mid, t_late): rec-early is Flagged,
        // rec-mid is Quarantined, rec-late (admitted at `until`) stays Accepted.
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_mid,
            effective_until: Some(t_late),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: t_late + 5,
        };
        let affected_1 = reg
            .apply_revocation(bounded)
            .map_err(|e| TestCaseError::fail(format!("bounded revocation failed: {e}")))?;
        prop_assert_eq!(
            affected_1,
            vec!["rec-early".to_owned(), "rec-mid".to_owned()]
        );

        let Some(r_early) = reg.find_record("rec-early") else {
            return Err(TestCaseError::fail("rec-early missing"));
        };
        // RecordStatus is not Copy and find_record returns a shared ref:
        // compare by reference.
        prop_assert_eq!(
            &r_early.status,
            &RecordStatus::Flagged {
                flagged_at: t_late + 5,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(r_early.status.is_releasable());
        prop_assert_eq!(
            r_early.status.historical_validity(),
            HistoricalValidity::Indeterminate
        );
        prop_assert_eq!(r_early.signed_bytes.as_slice(), payload_a.as_slice());
        prop_assert_eq!(r_early.admission_evidence.policy_version, 1);

        let Some(r_mid) = reg.find_record("rec-mid") else {
            return Err(TestCaseError::fail("rec-mid missing"));
        };
        prop_assert_eq!(
            &r_mid.status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 5,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!r_mid.status.is_releasable());
        prop_assert_eq!(
            r_mid.status.historical_validity(),
            HistoricalValidity::Indeterminate
        );

        let Some(r_late) = reg.find_record("rec-late") else {
            return Err(TestCaseError::fail("rec-late missing"));
        };
        prop_assert_eq!(&r_late.status, &RecordStatus::Accepted);
        prop_assert!(r_late.status.is_releasable());
        prop_assert_eq!(r_late.status.historical_validity(), HistoricalValidity::Valid);

        // Admission & relay decisions agree at every point.
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-alpha", t_mid),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-alpha", t_mid),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-alpha", t_late),
            Decision::Allow
        );

        // Earlier indefinite revocation escalates rec-early (Flagged -> Quarantined)
        // and quarantines rec-late, while leaving already-quarantined rec-mid untouched.
        let wider = RevocationRecord {
            record_id: "rev-wider".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_early,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_late + 10,
        };
        let affected_2 = reg
            .apply_revocation(wider)
            .map_err(|e| TestCaseError::fail(format!("wider revocation failed: {e}")))?;
        prop_assert_eq!(
            affected_2,
            vec!["rec-early".to_owned(), "rec-late".to_owned()]
        );

        let summary = reg.summary_at(t_late + 10);
        prop_assert_eq!(summary.total_revocations, 2);
        prop_assert_eq!(summary.active_revocations, 1);
        prop_assert_eq!(summary.total_records, 3);
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            summary.total_records
        );
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.revalidated_records,
            reg.releasable_count()
        );
        prop_assert_eq!(reg.quarantined_count(), 3);
        prop_assert_eq!(reg.releasable_count(), 0);

        // Stored bytes and admission evidence remain untouched after escalation.
        let Some(r_early_after) = reg.find_record("rec-early") else {
            return Err(TestCaseError::fail("rec-early missing after escalation"));
        };
        prop_assert_eq!(r_early_after.signed_bytes.as_slice(), payload_a.as_slice());
        prop_assert_eq!(r_early_after.admission_evidence.policy_version, 1);
        let Some(r_mid_after) = reg.find_record("rec-mid") else {
            return Err(TestCaseError::fail("rec-mid missing after escalation"));
        };
        prop_assert_eq!(r_mid_after.signed_bytes.as_slice(), payload_b.as_slice());
        prop_assert_eq!(r_mid_after.admission_evidence.policy_version, 2);
    }

    #[test]
    fn revalidation_enforces_witness_bounds_and_ed25519_attestation_rules(
        compromised_seed in any::<[u8; 32]>(),
        attesting_seed in any::<[u8; 32]>(),
        admitted_at in 50_u64..=5_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(compromised_seed != attesting_seed);

        let compromised_key = SigningKey::from_bytes(&compromised_seed);
        let attesting_key = SigningKey::from_bytes(&attesting_seed);
        let compromised_vk = compromised_key.verifying_key().to_bytes();
        let attesting_vk = attesting_key.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit(
                "r-good".to_owned(),
                compromised_vk,
                "peer-1".to_owned(),
                admitted_at,
                1,
                None,
                payload.clone(),
            ),
            Ok(())
        );
        // Accepted records are not eligible for revalidation.
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation(
                "r-good".to_owned()
            ))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 1,
            ),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );

        let rev = RevocationRecord {
            record_id: "rev-comp".to_owned(),
            subject: RevocationSubject::Key(compromised_vk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 10,
        };
        prop_assert!(reg.apply_revocation(rev).is_ok());

        // Insufficient witness fails without changing status.
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 20,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );

        // Revoked attesting key (compromised_key itself) fails with AttestingKeyRevoked.
        let self_sig = compromised_key.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::Reattested {
                    key: compromised_vk,
                    signature: self_sig,
                },
                admitted_at + 20,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Tampered attestation signature under unrevoked key fails with BadAttestationSignature.
        let valid_sig = attesting_key.sign(&payload).to_bytes();
        let mut tampered_sig = valid_sig;
        tampered_sig[0] ^= 0x80;
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::Reattested {
                    key: attesting_vk,
                    signature: tampered_sig,
                },
                admitted_at + 20,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid re-attestation under unrevoked key clears quarantine.
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::Reattested {
                    key: attesting_vk,
                    signature: valid_sig,
                },
                admitted_at + 20,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        let Some(cleared) = reg.find_record("r-good") else {
            return Err(TestCaseError::fail("r-good missing after revalidation"));
        };
        prop_assert!(cleared.status.is_releasable());
        prop_assert_eq!(cleared.status.historical_validity(), HistoricalValidity::Valid);
        prop_assert_eq!(cleared.signed_bytes.as_slice(), payload.as_slice());

        // Already revalidated record cannot be revalidated again.
        prop_assert_eq!(
            reg.revalidate(
                "r-good",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 25,
            ),
            Err(RevocationError::NotEligibleForRevalidation(
                "r-good".to_owned()
            ))
        );
    }
}
