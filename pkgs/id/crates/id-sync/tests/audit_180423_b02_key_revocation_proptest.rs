//! Property-based tests for `id_sync::federation::slices::b02_key_revocation` (Refs #10204).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn signing_key(seed_byte: u8) -> SigningKey {
    let mut seed = [0u8; 32];
    seed[0] = seed_byte;
    seed[15] = seed_byte.wrapping_mul(19).wrapping_add(7);
    seed[31] = seed_byte ^ 0x5A;
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn revocation_interval_covers_and_admission_relay_parity(
        key_seed in any::<u8>(),
        from in 10u64..10_000,
        span in 1u64..1_000,
        probe in 0u64..12_000,
    ) {
        let vk = signing_key(key_seed).verifying_key().to_bytes();
        let until = from.saturating_add(span);

        let rev = RevocationRecord {
            record_id: "rev-1".to_string(),
            subject: RevocationSubject::Key(vk),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };
        prop_assert!(rev.interval_valid());
        prop_assert_eq!(rev.covers(probe), probe >= from && probe < until);

        // Inverted interval fails closed.
        let bad = RevocationRecord {
            record_id: "rev-bad".to_string(),
            subject: RevocationSubject::Key(vk),
            effective_from: until,
            effective_until: Some(from),
            reason: RevocationReason::KeyCompromise,
            recorded_at: until,
        };
        prop_assert!(!bad.interval_valid());

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.apply_revocation(bad),
            Err(RevocationError::InvertedInterval { from: until, until: from })
        );

        reg.apply_revocation(rev.clone()).unwrap();
        prop_assert_eq!(
            reg.apply_revocation(rev),
            Err(RevocationError::DuplicateRevocationId("rev-1".to_string()))
        );

        let adm = reg.admission_decision(&vk, "peer-a", probe);
        let rel = reg.relay_decision(&vk, "peer-a", probe);
        prop_assert_eq!(adm, rel);

        if probe >= from && probe < until {
            prop_assert_eq!(adm, Decision::Deny(DenyReason::RevokedKey));
            prop_assert!(reg.is_key_blocked_at(&vk, probe));
            prop_assert_eq!(reg.active_revocations_at(probe), 1);
        } else {
            prop_assert_eq!(adm, Decision::Allow);
            prop_assert!(!reg.is_key_blocked_at(&vk, probe));
            prop_assert_eq!(reg.active_revocations_at(probe), 0);
        }
    }

    #[test]
    fn retroactive_sweep_quarantine_flag_escalation_and_summary_conservation(
        key_seed in 0u8..250,
        t_before in 1u64..1_000,
        gap1 in 1u64..1_000,
        gap2 in 1u64..1_000,
        gap3 in 1u64..1_000,
    ) {
        let vk_target = signing_key(key_seed).verifying_key().to_bytes();
        let vk_other = signing_key(key_seed.wrapping_add(1)).verifying_key().to_bytes();

        let t_rev_start = t_before.saturating_add(gap1);
        let t_in_window = t_rev_start.saturating_add(gap2);
        let t_rev_end = t_in_window.saturating_add(gap3);
        let t_after = t_rev_end.saturating_add(1);

        let mut reg = RevocationRegistry::new();
        reg.admit("r-before".to_string(), vk_target, "p1".to_string(), t_before, 1, None, b"b".to_vec()).unwrap();
        reg.admit("r-in".to_string(), vk_target, "p1".to_string(), t_in_window, 1, None, b"i".to_vec()).unwrap();
        reg.admit("r-after".to_string(), vk_target, "p1".to_string(), t_after, 1, None, b"a".to_vec()).unwrap();
        reg.admit("r-other".to_string(), vk_other, "p2".to_string(), t_in_window, 1, None, b"o".to_vec()).unwrap();

        // Duplicate record id fails closed.
        prop_assert_eq!(
            reg.admit("r-before".to_string(), vk_other, "p2".to_string(), t_after, 1, None, vec![]),
            Err(RevocationError::DuplicateRecordId("r-before".to_string()))
        );

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-window".to_string(),
                subject: RevocationSubject::Key(vk_target),
                effective_from: t_rev_start,
                effective_until: Some(t_rev_end),
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_after,
            })
            .unwrap();

        prop_assert_eq!(affected, vec!["r-before".to_string(), "r-in".to_string()]);
        prop_assert_eq!(
            &reg.find_record("r-before").unwrap().status,
            &RecordStatus::Flagged {
                flagged_at: t_after,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert_eq!(
            &reg.find_record("r-in").unwrap().status,
            &RecordStatus::Quarantined {
                quarantined_at: t_after,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert_eq!(&reg.find_record("r-after").unwrap().status, &RecordStatus::Accepted);
        prop_assert_eq!(&reg.find_record("r-other").unwrap().status, &RecordStatus::Accepted);

        let summary = reg.summary_at(t_in_window);
        prop_assert_eq!(
            summary.total_records,
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records
        );
        prop_assert_eq!(reg.quarantined_count(), summary.quarantined_records);
        // Production `RecordStatus::is_releasable` releases everything
        // but Quarantined -- Flagged records are "still releasable" --
        // so flagged records count toward releasable_count.
        prop_assert_eq!(
            reg.releasable_count(),
            summary.accepted_records
                + summary.flagged_records
                + summary.revalidated_records
        );

        // Escalate previously flagged record with an earlier effective revocation.
        let escalated = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-earlier".to_string(),
                subject: RevocationSubject::Peer("p1".to_string()),
                effective_from: 0,
                effective_until: Some(t_rev_start),
                reason: RevocationReason::PeerCompromise,
                recorded_at: t_after.saturating_add(1),
            })
            .unwrap();
        prop_assert_eq!(escalated, vec!["r-before".to_string()]);
        prop_assert!(
            matches!(
                reg.find_record("r-before").unwrap().status,
                RecordStatus::Quarantined {
                    cause: AffectCause::AdmittedUnderRevocation,
                    ..
                }
            ),
            "r-before must be quarantined with cause AdmittedUnderRevocation"
        );
    }

    #[test]
    fn revalidation_witness_and_reattestation_invariants(
        key_seed in 0u8..240,
        admitted_at in 10u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let compromised = signing_key(key_seed);
        let attestor = signing_key(key_seed.wrapping_add(5));
        let comp_vk = compromised.verifying_key().to_bytes();
        let att_vk = attestor.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit("rec-w".to_string(), comp_vk, "p1".to_string(), admitted_at, 1, None, payload.clone()).unwrap();
        reg.admit("rec-a".to_string(), comp_vk, "p1".to_string(), admitted_at, 1, None, payload.clone()).unwrap();

        // Accepted record is not eligible for revalidation.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_string()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::UnknownRecord("missing".to_string()))
        );

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-comp".to_string(),
            subject: RevocationSubject::Key(comp_vk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

        prop_assert!(!reg.find_record("rec-w").unwrap().status.is_releasable());
        prop_assert_eq!(
            reg.find_record("rec-w").unwrap().status.historical_validity(),
            HistoricalValidity::Indeterminate
        );

        // Insufficient witness fails closed.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at - 1 },
                admitted_at + 2,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );

        // Covering witness revalidates.
        let method_w = reg
            .revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 2,
            )
            .unwrap();
        prop_assert_eq!(method_w, RevalidationMethod::IndependentWitness);
        prop_assert!(reg.find_record("rec-w").unwrap().status.is_releasable());
        prop_assert_eq!(
            reg.find_record("rec-w").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        // Reattestation under revoked key fails closed with AttestingKeyRevoked.
        let sig_revoked = compromised.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: comp_vk,
                    signature: sig_revoked,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Tampered signature fails closed with BadAttestationSignature.
        let mut sig_good = attestor.sign(&payload).to_bytes();
        sig_good[0] ^= 0xFF;
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: att_vk,
                    signature: sig_good,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid reattestation under unrevoked key succeeds.
        let sig_valid = attestor.sign(&payload).to_bytes();
        let method_a = reg
            .revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: att_vk,
                    signature: sig_valid,
                },
                admitted_at + 3,
            )
            .unwrap();
        prop_assert_eq!(method_a, RevalidationMethod::Reattestation);
        prop_assert!(reg.find_record("rec-a").unwrap().status.is_releasable());
    }
}
