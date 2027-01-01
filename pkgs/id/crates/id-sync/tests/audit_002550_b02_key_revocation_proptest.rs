//! Property-based invariants for `federation::slices::b02_key_revocation`.
//!
//! Covers `RevocationRecord` interval validity and coverage bounds,
//! `RevocationRegistry` admission/relay decisions, retroactive sweep flagging
//! vs quarantine, independent-witness and Ed25519 re-attestation revalidation,
//! `RevocationSummary` accounting, and error paths.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn revocation_record_interval_and_covers_boundaries(
        from in 0u64..10_000,
        span in 1u64..5_000,
        probe in 0u64..20_000,
    ) {
        let until = from.saturating_add(span);
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert!(bounded.interval_valid());
        prop_assert_eq!(bounded.covers(probe), probe >= from && probe < until);

        let inverted = RevocationRecord {
            effective_until: Some(from),
            ..bounded
        };
        prop_assert!(!inverted.interval_valid());
    }

    #[test]
    fn admit_revoke_sweep_and_revalidate_lifecycle(
        victim_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        t_before in 10u64..500,
        gap in 1u64..200,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let victim_key = SigningKey::from_bytes(&victim_seed).verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let attest_sk = SigningKey::from_bytes(&attest_seed);
        let attest_vk = attest_sk.verifying_key().to_bytes();
        prop_assume!(victim_key != other_key && victim_key != attest_vk);

        let t_rev = t_before.saturating_add(gap);
        let t_after = t_rev.saturating_add(1);

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit("r-before".to_owned(), victim_key, "p1".to_owned(), t_before, 1, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-under".to_owned(), victim_key, "p1".to_owned(), t_after, 1, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-other".to_owned(), other_key, "p2".to_owned(), t_after, 1, None, payload.clone()),
            Ok(())
        );

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(victim_key),
            effective_from: t_rev,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_after.saturating_add(5),
        };
        let affected = reg.apply_revocation(rev);
        prop_assert_eq!(affected, Ok(vec!["r-before".to_owned(), "r-under".to_owned()]));

        prop_assert!(reg.is_key_blocked_at(&victim_key, t_rev));
        prop_assert!(!reg.is_key_blocked_at(&victim_key, t_before));
        prop_assert_eq!(
            reg.admission_decision(&victim_key, "p1", t_rev),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&victim_key, "p1", t_rev),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("r-denied".to_owned(), victim_key, "p1".to_owned(), t_rev, 1, None, vec![1]),
            Err(RevocationError::RevokedKey)
        );

        if let Some(rec_before) = reg.find_record("r-before") {
            prop_assert!(matches!(
                rec_before.status,
                RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
            ), "expected RecordStatus::Flagged");
            prop_assert!(rec_before.status.is_releasable());
            prop_assert_eq!(rec_before.status.historical_validity(), HistoricalValidity::Indeterminate);
        } else {
            prop_assert!(false, "missing r-before");
        }

        if let Some(rec_under) = reg.find_record("r-under") {
            prop_assert!(matches!(
                rec_under.status,
                RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
            ), "expected RecordStatus::Quarantined");
            prop_assert!(!rec_under.status.is_releasable());
            prop_assert_eq!(rec_under.status.historical_validity(), HistoricalValidity::Indeterminate);
        } else {
            prop_assert!(false, "missing r-under");
        }

        let summary = reg.summary_at(t_after);
        prop_assert_eq!(summary.total_records, 3);
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.quarantined_records + summary.revalidated_records,
            summary.total_records
        );
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(t_after));
        prop_assert_eq!(reg.releasable_count(), 2);

        // Insufficient witness fails, sufficient witness clears r-before.
        let bad_witness = RevalidationEvidence::WitnessedGoodThrough {
            through: t_before.saturating_sub(1),
        };
        prop_assert_eq!(
            reg.revalidate("r-before", &bad_witness, t_after),
            Err(RevocationError::InsufficientWitness {
                through: t_before.saturating_sub(1),
                admitted_at: t_before,
            })
        );
        let good_witness = RevalidationEvidence::WitnessedGoodThrough { through: t_before };
        prop_assert_eq!(
            reg.revalidate("r-before", &good_witness, t_after),
            Ok(RevalidationMethod::IndependentWitness)
        );

        // Re-attestation clears r-under using an unrevoked Ed25519 key.
        let sig = attest_sk.sign(&payload).to_bytes();
        let reattest = RevalidationEvidence::Reattested {
            key: attest_vk,
            signature: sig,
        };
        prop_assert_eq!(
            reg.revalidate("r-under", &reattest, t_after),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 3);
    }
}

#[test]
fn revocation_error_paths_and_peer_disable_boundaries() {
    let mut reg = RevocationRegistry::new();
    let bad_interval = RevocationRecord {
        record_id: "rev-bad".to_owned(),
        subject: RevocationSubject::Peer("peer-x".to_owned()),
        effective_from: 100,
        effective_until: Some(100),
        reason: RevocationReason::PeerCompromise,
        recorded_at: 100,
    };
    assert_eq!(
        reg.apply_revocation(bad_interval),
        Err(RevocationError::InvertedInterval {
            from: 100,
            until: 100
        })
    );

    let peer_rev = RevocationRecord {
        record_id: "rev-peer".to_owned(),
        subject: RevocationSubject::Peer("peer-x".to_owned()),
        effective_from: 50,
        effective_until: None,
        reason: RevocationReason::PeerCompromise,
        recorded_at: 50,
    };
    assert_eq!(reg.apply_revocation(peer_rev.clone()), Ok(Vec::new()));
    assert_eq!(
        reg.apply_revocation(peer_rev),
        Err(RevocationError::DuplicateRevocationId(
            "rev-peer".to_owned()
        ))
    );
    assert!(reg.is_peer_blocked_at("peer-x", 50));
    assert_eq!(
        reg.admit(
            "r1".to_owned(),
            [1u8; 32],
            "peer-x".to_owned(),
            50,
            1,
            None,
            vec![1]
        ),
        Err(RevocationError::DisabledPeer)
    );
    assert_eq!(
        reg.admit(
            "r-ok".to_owned(),
            [2u8; 32],
            "peer-y".to_owned(),
            50,
            1,
            None,
            vec![1]
        ),
        Ok(())
    );
    assert_eq!(
        reg.admit(
            "r-ok".to_owned(),
            [2u8; 32],
            "peer-y".to_owned(),
            51,
            1,
            None,
            vec![1]
        ),
        Err(RevocationError::DuplicateRecordId("r-ok".to_owned()))
    );
    assert_eq!(
        reg.revalidate(
            "missing",
            &RevalidationEvidence::WitnessedGoodThrough { through: 100 },
            60
        ),
        Err(RevocationError::UnknownRecord("missing".to_owned()))
    );
    assert_eq!(
        reg.revalidate(
            "r-ok",
            &RevalidationEvidence::WitnessedGoodThrough { through: 100 },
            60
        ),
        Err(RevocationError::NotEligibleForRevalidation(
            "r-ok".to_owned()
        ))
    );
}
