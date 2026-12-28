#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b02_key_revocation`] (Run 127).
//!
//! Covers `RevocationRecord::covers`/`interval_valid`, fail-closed admission
//! and relay decisions (`RevokedKey` precedence over `DisabledPeer`), bounded
//! revocation sweeps (`Accepted -> Flagged -> Quarantined` one-way escalation
//! with byte/evidence immutability), and explicit revalidation via
//! `WitnessedGoodThrough` and `Reattested`.
//!
//! Refs #10204, #9110.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn revocation_interval_admission_sweep_escalation_and_immutability(
        key_bytes in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        payload_before in prop::collection::vec(any::<u8>(), 1..32),
        payload_during in prop::collection::vec(any::<u8>(), 1..32),
        payload_after in prop::collection::vec(any::<u8>(), 1..32),
        eff_from in 100u64..5_000,
        window_len in 10u64..1_000,
        policy_ver in any::<u64>(),
    ) {
        prop_assume!(key_bytes != other_key);
        let eff_until = eff_from + window_len;
        let t_before = eff_from - 10;
        let t_during = eff_from + 1;
        let t_after = eff_until;

        let mut reg = RevocationRegistry::new();

        // Inverted bounded interval is refused before mutating registry.
        let bad_rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: eff_until,
            effective_until: Some(eff_from),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_until,
        };
        prop_assert!(!bad_rev.interval_valid());
        prop_assert_eq!(
            reg.apply_revocation(bad_rev),
            Err(RevocationError::InvertedInterval {
                from: eff_until,
                until: eff_from,
            })
        );

        // Admit records before, during, and after the window, plus an unrelated subject.
        reg.admit(
            "rec-before".to_owned(),
            key_bytes,
            "peer-a".to_owned(),
            t_before,
            policy_ver,
            Some(999_999),
            payload_before.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-during".to_owned(),
            key_bytes,
            "peer-a".to_owned(),
            t_during,
            policy_ver,
            Some(1),
            payload_during.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-after".to_owned(),
            key_bytes,
            "peer-a".to_owned(),
            t_after,
            policy_ver,
            None,
            payload_after.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-other".to_owned(),
            other_key,
            "peer-b".to_owned(),
            t_during,
            policy_ver,
            None,
            b"other".to_vec(),
        )
        .unwrap();

        // Duplicate record id is rejected.
        prop_assert_eq!(
            reg.admit(
                "rec-before".to_owned(),
                other_key,
                "peer-b".to_owned(),
                t_before,
                policy_ver,
                None,
                Vec::new(),
            ),
            Err(RevocationError::DuplicateRecordId("rec-before".to_owned()))
        );

        let rev1 = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: eff_from,
            effective_until: Some(eff_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: eff_until + 5,
        };
        prop_assert!(rev1.interval_valid());
        prop_assert!(!rev1.covers(eff_from - 1));
        prop_assert!(rev1.covers(eff_from));
        prop_assert!(!rev1.covers(eff_until));

        let affected = reg.apply_revocation(rev1.clone()).unwrap();
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-during".to_owned()]);
        prop_assert_eq!(
            reg.apply_revocation(rev1),
            Err(RevocationError::DuplicateRevocationId("rev-1".to_owned()))
        );

        // Verify sweep transitions and byte immutability.
        let r_before = reg.find_record("rec-before").unwrap();
        prop_assert_eq!(
            r_before.status.clone(),
            RecordStatus::Flagged {
                flagged_at: eff_until + 5,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(r_before.status.is_releasable());
        prop_assert_eq!(r_before.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(r_before.signed_bytes.as_slice(), payload_before.as_slice());

        let r_during = reg.find_record("rec-during").unwrap();
        prop_assert_eq!(
            r_during.status.clone(),
            RecordStatus::Quarantined {
                quarantined_at: eff_until + 5,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!r_during.status.is_releasable());
        prop_assert_eq!(r_during.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(r_during.signed_bytes.as_slice(), payload_during.as_slice());

        prop_assert_eq!(reg.find_record("rec-after").unwrap().status.clone(), RecordStatus::Accepted);
        prop_assert_eq!(reg.find_record("rec-other").unwrap().status.clone(), RecordStatus::Accepted);

        // Earlier revocation escalates Flagged -> Quarantined one-way.
        let rev2 = RevocationRecord {
            record_id: "rev-2".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: t_before,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: eff_until + 10,
        };
        let escalated = reg.apply_revocation(rev2).unwrap();
        prop_assert_eq!(escalated, vec!["rec-before".to_owned(), "rec-after".to_owned()]);
        prop_assert!(!reg.find_record("rec-before").unwrap().status.is_releasable());
        prop_assert!(!reg.find_record("rec-after").unwrap().status.is_releasable());

        // When both key and peer are blocked, RevokedKey takes precedence; relay == admission.
        prop_assert_eq!(
            reg.admission_decision(&key_bytes, "peer-a", t_during),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key_bytes, "peer-a", t_during),
            Decision::Deny(DenyReason::RevokedKey)
        );
        // After key suspension ends, peer disable still blocks.
        prop_assert_eq!(
            reg.admission_decision(&key_bytes, "peer-a", eff_until),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.relay_decision(&key_bytes, "peer-a", eff_until),
            Decision::Deny(DenyReason::DisabledPeer)
        );
    }

    #[test]
    fn revalidation_witness_and_reattestation_invariants(
        orig_seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        admitted_at in 50u64..5_000,
    ) {
        prop_assume!(orig_seed != attest_seed);
        let orig_key = SigningKey::from_bytes(&orig_seed);
        let attest_key = SigningKey::from_bytes(&attest_seed);
        let orig_vk = orig_key.verifying_key().to_bytes();
        let attest_vk = attest_key.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-1".to_owned(),
            orig_vk,
            "peer-1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-2".to_owned(),
            orig_vk,
            "peer-1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();

        // Accepted record is not eligible for revalidation.
        prop_assert_eq!(
            reg.revalidate(
                "rec-1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 10,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-1".to_owned()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 10,
            ),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-orig".to_owned(),
            subject: RevocationSubject::Key(orig_vk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

        // Witness before admission is insufficient; witness at admission clears rec-1.
        prop_assert_eq!(
            reg.revalidate(
                "rec-1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );
        prop_assert_eq!(
            reg.revalidate(
                "rec-1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 5,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        // Already revalidated record cannot be revalidated again.
        prop_assert_eq!(
            reg.revalidate(
                "rec-1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 6,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-1".to_owned()))
        );

        // Reattestation under revoked original key fails AttestingKeyRevoked.
        let orig_sig = orig_key.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-2",
                &RevalidationEvidence::Reattested {
                    key: orig_vk,
                    signature: orig_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Bad signature fails BadAttestationSignature.
        let mut bad_sig = attest_key.sign(&payload).to_bytes();
        bad_sig[0] ^= 0xff;
        prop_assert_eq!(
            reg.revalidate(
                "rec-2",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: bad_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid signature under unrevoked attest_key clears rec-2.
        let good_sig = attest_key.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-2",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: good_sig,
                },
                admitted_at + 5,
            ),
            Ok(RevalidationMethod::Reattestation)
        );

        let summary = reg.summary_at(admitted_at + 10);
        prop_assert_eq!(summary.total_records, 2);
        prop_assert_eq!(summary.revalidated_records, 2);
        prop_assert_eq!(summary.quarantined_records, 0);
        prop_assert_eq!(reg.releasable_count(), 2);
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            summary.total_records
        );
    }
}
