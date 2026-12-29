//! Property-based tests for `id_sync::federation::slices::b02_key_revocation`:
//! revocation interval validity and `covers` boundaries, retroactive sweep
//! partitioning and summary conservation, witness and Ed25519 re-attestation
//! revalidation, and admission/relay denial semantics.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RecordStatus, RevalidationEvidence, RevalidationMethod, RevocationError,
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn revocation_interval_covers_and_rejects_inverted_or_duplicate(
        from in 0_u64..=10_000_u64,
        until_opt in prop::option::of(0_u64..=10_000_u64),
        at in 0_u64..=12_000_u64,
        key_seed in 1_u8..=250_u8,
    ) {
        let key = [key_seed; 32];
        let rec = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until_opt,
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };

        let expected_valid = until_opt.is_none_or(|u| from < u);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= from && until_opt.is_none_or(|u| at < u);
        prop_assert_eq!(rec.covers(at), expected_covers);

        let mut registry = RevocationRegistry::new();
        let res = registry.apply_revocation(rec.clone());
        if expected_valid {
            prop_assert!(res.is_ok());
            prop_assert_eq!(
                registry.apply_revocation(rec),
                Err(RevocationError::DuplicateRevocationId("rev-1".to_owned()))
            );
            prop_assert_eq!(registry.is_key_blocked_at(&key, at), expected_covers);
        } else {
            prop_assert_eq!(
                res,
                Err(RevocationError::InvertedInterval {
                    from,
                    until: until_opt.unwrap_or(from),
                })
            );
            prop_assert!(registry.revocations().is_empty());
        }
    }

    #[test]
    fn retroactive_sweep_partitions_flagged_quarantined_and_post_until_records(
        from in 100_u64..=5_000_u64,
        span in 10_u64..=2_000_u64,
        key_seed in 1_u8..=240_u8,
    ) {
        let until = from.saturating_add(span);
        let key = [key_seed; 32];
        let other_key = [key_seed.wrapping_add(1); 32];

        let mut registry = RevocationRegistry::new();
        let admissions = [
            ("r-before", key, "peer-a", from.saturating_sub(1)),
            ("r-at-from", key, "peer-a", from),
            ("r-mid", key, "peer-a", from.saturating_add(span / 2)),
            ("r-at-until", key, "peer-a", until),
            ("r-other", other_key, "peer-b", from),
        ];
        for (id, k, peer, ts) in admissions {
            let res = registry.admit(
                id.to_owned(),
                k,
                peer.to_owned(),
                ts,
                1,
                Some(ts),
                id.as_bytes().to_vec(),
            );
            prop_assert_eq!(res, Ok(()));
        }

        let affected = match registry.apply_revocation(RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: until.saturating_add(5),
        }) {
            Ok(a) => a,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "apply_revocation failed: {err:?}"
                )));
            }
        };

        prop_assert_eq!(
            affected,
            vec![
                "r-before".to_owned(),
                "r-at-from".to_owned(),
                "r-mid".to_owned()
            ]
        );

        let before = registry.find_record("r-before");
        prop_assert!(before.is_some_and(|r| matches!(r.status, RecordStatus::Flagged { .. }) && r.status.is_releasable()), "expected RecordStatus::Flagged");

        let at_from = registry.find_record("r-at-from");
        prop_assert!(at_from.is_some_and(|r| matches!(r.status, RecordStatus::Quarantined { .. }) && !r.status.is_releasable()), "expected RecordStatus::Quarantined");

        let at_until = registry.find_record("r-at-until");
        prop_assert!(at_until.is_some_and(|r| matches!(r.status, RecordStatus::Accepted)));

        let other = registry.find_record("r-other");
        prop_assert!(other.is_some_and(|r| matches!(r.status, RecordStatus::Accepted)));

        let summary = registry.summary_at(from);
        prop_assert_eq!(summary.total_revocations, 1);
        prop_assert_eq!(summary.active_revocations, 1);
        prop_assert_eq!(summary.total_records, 5);
        prop_assert_eq!(summary.accepted_records, 2);
        prop_assert_eq!(summary.flagged_records, 1);
        prop_assert_eq!(summary.quarantined_records, 2);
        prop_assert_eq!(summary.revalidated_records, 0);
        prop_assert_eq!(
            registry.quarantined_count() + registry.releasable_count(),
            registry.records().len()
        );
    }

    #[test]
    fn revalidation_enforces_witness_coverage_and_unrevoked_attestation(
        admitted_at in 50_u64..=10_000_u64,
        key_seed in 1_u8..=240_u8,
        attest_seed in 1_u8..=240_u8,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let subj_key = [key_seed; 32];
        let attest_sk = SigningKey::from_bytes(&[attest_seed.wrapping_add(5); 32]);
        let attest_vk = attest_sk.verifying_key().to_bytes();

        let mut registry = RevocationRegistry::new();
        prop_assert_eq!(
            registry.admit(
                "rec-w".to_owned(),
                subj_key,
                "peer-1".to_owned(),
                admitted_at,
                1,
                None,
                payload.clone(),
            ),
            Ok(())
        );
        prop_assert_eq!(
            registry.admit(
                "rec-a".to_owned(),
                subj_key,
                "peer-1".to_owned(),
                admitted_at,
                1,
                None,
                payload.clone(),
            ),
            Ok(())
        );

        let rev_res = registry.apply_revocation(RevocationRecord {
            record_id: "rev-k".to_owned(),
            subject: RevocationSubject::Key(subj_key),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at.saturating_add(1),
        });
        prop_assert!(rev_res.is_ok());

        // Witness before admission fails with InsufficientWitness.
        let short_witness = RevalidationEvidence::WitnessedGoodThrough {
            through: admitted_at.saturating_sub(1),
        };
        prop_assert_eq!(
            registry.revalidate("rec-w", &short_witness, admitted_at.saturating_add(2)),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at.saturating_sub(1),
                admitted_at,
            })
        );

        // Witness covering admission succeeds and second revalidation is rejected.
        let ok_witness = RevalidationEvidence::WitnessedGoodThrough {
            through: admitted_at,
        };
        prop_assert_eq!(
            registry.revalidate("rec-w", &ok_witness, admitted_at.saturating_add(2)),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            registry.revalidate("rec-w", &ok_witness, admitted_at.saturating_add(3)),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_owned()))
        );

        // Bad attestation signature fails with BadAttestationSignature.
        let mut bad_sig = attest_sk.sign(&payload).to_bytes();
        bad_sig[0] ^= 0xFF;
        let bad_ev = RevalidationEvidence::Reattested {
            key: attest_vk,
            signature: bad_sig,
        };
        prop_assert_eq!(
            registry.revalidate("rec-a", &bad_ev, admitted_at.saturating_add(2)),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid attestation succeeds when attesting key is unrevoked.
        let good_ev = RevalidationEvidence::Reattested {
            key: attest_vk,
            signature: attest_sk.sign(&payload).to_bytes(),
        };
        prop_assert_eq!(
            registry.revalidate("rec-a", &good_ev, admitted_at.saturating_add(2)),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    #[test]
    fn admission_and_relay_decisions_block_revoked_key_and_disabled_peer(
        from in 10_u64..=10_000_u64,
        key_seed in 1_u8..=250_u8,
    ) {
        let key = [key_seed; 32];
        let mut registry = RevocationRegistry::new();

        prop_assert!(
            registry
                .apply_revocation(RevocationRecord {
                    record_id: "rev-peer".to_owned(),
                    subject: RevocationSubject::Peer("peer-x".to_owned()),
                    effective_from: from,
                    effective_until: None,
                    reason: RevocationReason::PeerCompromise,
                    recorded_at: from,
                })
                .is_ok()
        , "expected the asserted condition to hold");

        prop_assert_eq!(
            registry.admission_decision(&key, "peer-x", from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            registry.relay_decision(&key, "peer-x", from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            registry.admit(
                "r-blocked".to_owned(),
                key,
                "peer-x".to_owned(),
                from,
                1,
                None,
                vec![1, 2, 3],
            ),
            Err(RevocationError::DisabledPeer)
        );
        prop_assert_eq!(
            registry.admission_decision(&key, "peer-x", from.saturating_sub(1)),
            Decision::Allow
        );
    }
}
