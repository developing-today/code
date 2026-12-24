//! Property-based tests for federation slice B02 (`b02_key_revocation`).
//!
//! Covers `RevocationRecord` interval validity and coverage bounds,
//! immediate admission/relay blocking for revoked keys/peers, quarantine
//! and flagging of previously admitted records with byte preservation,
//! and witness/Ed25519 re-attestation revalidation invariants.

#[path = "../src/federation/slices/b02_key_revocation.rs"]
mod b02_key_revocation;

use b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    #[test]
    fn revocation_record_interval_validity_and_coverage_bounds(
        key in any::<[u8; 32]>(),
        from in 0u64..100_000u64,
        until in prop::option::of(0u64..100_000u64),
        at in 0u64..100_000u64,
        reason in arb_reason(),
    ) {
        let rec = RevocationRecord {
            record_id: String::from("rev-interval"),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at: from,
        };

        let expected_valid = until.is_none_or(|u| u >= from);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= from && until.is_none_or(|u| at <= u);
        prop_assert_eq!(rec.covers(at), expected_covers);

        if !expected_valid {
            let mut reg = RevocationRegistry::new();
            let err = reg.apply_revocation(rec);
            prop_assert!(matches!(err, Err(RevocationError::InvertedInterval { .. })), "expected Err(InvertedInterval)");
            prop_assert!(reg.revocations().is_empty());
        }
    }

    #[test]
    fn revocation_blocks_subject_immediately_and_spares_unrelated(
        revoked_key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        from in 100u64..10_000u64,
        reason in arb_reason(),
    ) {
        prop_assume!(revoked_key != other_key);
        let mut reg = RevocationRegistry::new();

        let rev = RevocationRecord {
            record_id: String::from("rev-1"),
            subject: RevocationSubject::Key(revoked_key),
            effective_from: from,
            effective_until: None,
            reason,
            recorded_at: from,
        };
        prop_assert!(reg.apply_revocation(rev.clone()).is_ok());
        // Duplicate revocation id is rejected.
        prop_assert_eq!(
            reg.apply_revocation(rev),
            Err(RevocationError::DuplicateRevocationId(String::from("rev-1")))
        );

        // At and after `from`, revoked key is denied for both admission and relay.
        prop_assert_eq!(
            reg.admission_decision(&revoked_key, "peer-a", from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&revoked_key, "peer-a", from.saturating_add(50)),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert!(reg.is_key_blocked_at(&revoked_key, from));
        prop_assert!(!reg.is_key_blocked_at(&revoked_key, from.saturating_sub(1)));

        // Admission of revoked key at `from` fails with RevokedKey.
        prop_assert_eq!(
            reg.admit(
                String::from("rec-denied"),
                revoked_key,
                String::from("peer-a"),
                from,
                1,
                None,
                vec![1, 2, 3],
            ),
            Err(RevocationError::RevokedKey)
        );

        // Unrelated key remains allowed.
        prop_assert_eq!(
            reg.admission_decision(&other_key, "peer-a", from),
            Decision::Allow
        );
        prop_assert!(
            reg.admit(
                String::from("rec-other"),
                other_key,
                String::from("peer-a"),
                from,
                1,
                Some(from.saturating_sub(5)),
                vec![4, 5, 6],
            )
            .is_ok()
        );
    }

    #[test]
    fn revocation_quarantines_and_flags_preserving_bytes_and_revalidates(
        revoked_seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        t_before in 100u64..1_000u64,
        delta in 1u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(revoked_seed != attest_seed);
        let revoked_sk = SigningKey::from_bytes(&revoked_seed);
        let revoked_pk = revoked_sk.verifying_key().to_bytes();
        let attest_sk = SigningKey::from_bytes(&attest_seed);
        let attest_pk = attest_sk.verifying_key().to_bytes();

        let effective_from = t_before.saturating_add(delta);
        let t_under = effective_from.saturating_add(delta);

        let mut reg = RevocationRegistry::new();
        prop_assert!(
            reg.admit(
                String::from("before"),
                revoked_pk,
                String::from("peer-1"),
                t_before,
                1,
                Some(9_999_999),
                payload.clone(),
            )
            .is_ok()
        );
        prop_assert!(
            reg.admit(
                String::from("under"),
                revoked_pk,
                String::from("peer-1"),
                t_under,
                1,
                Some(1),
                payload.clone(),
            )
            .is_ok()
        );

        let affected = reg.apply_revocation(RevocationRecord {
            record_id: String::from("rev-key"),
            subject: RevocationSubject::Key(revoked_pk),
            effective_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_under.saturating_add(10),
        });
        prop_assert!(affected.is_ok());

        if let Some(rec_before) = reg.find_record("before") {
            prop_assert_eq!(&rec_before.signed_bytes, &payload);
            prop_assert_eq!(rec_before.issuer_claimed_at, Some(9_999_999));
            prop_assert!(matches!(
                rec_before.status,
                RecordStatus::Flagged {
                    cause: AffectCause::AdmittedBeforeRevocation,
                    ..
                }
            ), "expected Flagged");
            prop_assert_eq!(
                rec_before.status.historical_validity(),
                HistoricalValidity::Indeterminate
            );
        }

        if let Some(rec_under) = reg.find_record("under") {
            prop_assert_eq!(&rec_under.signed_bytes, &payload);
            prop_assert!(matches!(
                rec_under.status,
                RecordStatus::Quarantined {
                    cause: AffectCause::AdmittedUnderRevocation,
                    ..
                }
            ), "expected Quarantined");
            prop_assert!(!rec_under.status.is_releasable());
        }

        // Independent witness covering `t_before` clears `before`.
        let now = t_under.saturating_add(20);
        prop_assert_eq!(
            reg.revalidate(
                "before",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_before },
                now,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );

        // Fresh Ed25519 re-attestation under unrevoked key clears `under`.
        let sig = attest_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "under",
                &RevalidationEvidence::Reattested {
                    key: attest_pk,
                    signature: sig,
                },
                now,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }
}
