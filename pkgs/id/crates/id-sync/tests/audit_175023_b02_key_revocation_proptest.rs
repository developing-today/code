#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AdmissionEvidence, AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus,
    RevalidationEvidence, RevalidationMethod, RevocationError, RevocationReason, RevocationRecord,
    RevocationRegistry, RevocationSubject,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_revocation_record_interval_and_covers(
        from in 0u64..10_000,
        until in prop::option::of(0u64..10_000),
        at in 0u64..10_000,
        recorded_at in 0u64..10_000,
        key in prop::array::uniform32(any::<u8>()),
        reason in arb_reason(),
    ) {
        prop_assert!(!reason.to_string().is_empty());

        let rec = RevocationRecord {
            record_id: "rev-0".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at,
        };

        let expected_valid = until.is_none_or(|u| from < u);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= from && until.is_none_or(|u| at < u);
        prop_assert_eq!(rec.covers(at), expected_covers);

        let mut reg = RevocationRegistry::new();
        let res = reg.apply_revocation(rec);
        if expected_valid {
            prop_assert!(res.is_ok());
            prop_assert_eq!(reg.revocations().len(), 1);
            prop_assert_eq!(reg.is_key_blocked_at(&key, at), expected_covers);
            prop_assert_eq!(reg.active_revocations_at(at), usize::from(expected_covers));
        } else {
            prop_assert_eq!(
                res,
                Err(RevocationError::InvertedInterval {
                    from,
                    until: until.unwrap_or(from),
                })
            );
            prop_assert!(reg.revocations().is_empty());
        }
    }

    #[test]
    fn prop_admission_and_relay_decision_key_precedence(
        k_from in 0u64..5_000,
        k_span in prop::option::of(1u64..2_000),
        p_from in 0u64..5_000,
        p_span in prop::option::of(1u64..2_000),
        at in 0u64..8_000,
        key in prop::array::uniform32(any::<u8>()),
        reason_k in arb_reason(),
        reason_p in arb_reason(),
    ) {
        let k_until = k_span.map(|s| k_from + s);
        let p_until = p_span.map(|s| p_from + s);
        let peer = "peer-alpha".to_owned();

        let mut reg = RevocationRegistry::new();
        let k_rev = RevocationRecord {
            record_id: "rev-k".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: k_from,
            effective_until: k_until,
            reason: reason_k,
            recorded_at: 1,
        };
        let p_rev = RevocationRecord {
            record_id: "rev-p".to_owned(),
            subject: RevocationSubject::Peer(peer.clone()),
            effective_from: p_from,
            effective_until: p_until,
            reason: reason_p,
            recorded_at: 2,
        };
        prop_assert!(reg.apply_revocation(k_rev.clone()).is_ok());
        prop_assert_eq!(
            reg.apply_revocation(k_rev.clone()),
            Err(RevocationError::DuplicateRevocationId("rev-k".to_owned()))
        );
        prop_assert!(reg.apply_revocation(p_rev.clone()).is_ok());

        let key_blocked = k_rev.covers(at);
        let peer_blocked = p_rev.covers(at);
        prop_assert_eq!(reg.is_key_blocked_at(&key, at), key_blocked);
        prop_assert_eq!(reg.is_peer_blocked_at(&peer, at), peer_blocked);

        let expected = if key_blocked {
            Decision::Deny(DenyReason::RevokedKey)
        } else if peer_blocked {
            Decision::Deny(DenyReason::DisabledPeer)
        } else {
            Decision::Allow
        };

        let adm = reg.admission_decision(&key, &peer, at);
        let rel = reg.relay_decision(&key, &peer, at);
        prop_assert_eq!(adm, expected);
        prop_assert_eq!(rel, expected);

        let res = reg.admit("rec-1".to_owned(), key, peer.clone(), at, 7, None, vec![1, 2, 3]);
        match expected {
            Decision::Allow => {
                prop_assert!(res.is_ok());
                prop_assert_eq!(reg.records().len(), 1);
                prop_assert_eq!(
                    reg.admit("rec-1".to_owned(), key, peer, at, 7, None, vec![1, 2, 3]),
                    Err(RevocationError::DuplicateRecordId("rec-1".to_owned()))
                );
            }
            Decision::Deny(DenyReason::RevokedKey) => {
                prop_assert_eq!(res, Err(RevocationError::RevokedKey));
                prop_assert!(reg.records().is_empty());
            }
            Decision::Deny(DenyReason::DisabledPeer) => {
                prop_assert_eq!(res, Err(RevocationError::DisabledPeer));
                prop_assert!(reg.records().is_empty());
            }
        }
    }

    #[test]
    fn prop_revocation_sweep_escalation_and_immutability(
        t_early in 10u64..1_000,
        gap1 in 1u64..1_000,
        gap2 in 1u64..1_000,
        policy_ver in 1u64..100,
        claimed_ts in prop::option::of(0u64..10_000),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        query_at in 0u64..4_000,
    ) {
        let t_mid = t_early + gap1;
        let t_late = t_mid + gap2;
        let key = [0x11u8; 32];
        let other_key = [0x22u8; 32];
        let peer = "peer-1".to_owned();
        let other_peer = "peer-2".to_owned();

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "early".to_owned(),
            key,
            peer.clone(),
            t_early,
            policy_ver,
            claimed_ts,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "mid".to_owned(),
            key,
            peer.clone(),
            t_mid,
            policy_ver,
            claimed_ts,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "late".to_owned(),
            key,
            peer,
            t_late,
            policy_ver,
            claimed_ts,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "other".to_owned(),
            other_key,
            other_peer,
            t_mid,
            policy_ver,
            claimed_ts,
            payload.clone(),
        )
        .unwrap();

        // Bounded revocation covering [t_mid, t_late): early -> Flagged, mid -> Quarantined, late -> untouched.
        let affected_1 = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_mid,
                effective_until: Some(t_late),
                reason: RevocationReason::AdministrativeDisable,
                recorded_at: t_late + 5,
            })
            .unwrap();
        prop_assert_eq!(affected_1, vec!["early".to_owned(), "mid".to_owned()]);

        let r_early = reg.find_record("early").unwrap();
        prop_assert_eq!(
            &r_early.status,
            &RecordStatus::Flagged {
                flagged_at: t_late + 5,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(r_early.status.is_releasable());
        prop_assert_eq!(r_early.status.historical_validity(), HistoricalValidity::Indeterminate);

        let r_mid = reg.find_record("mid").unwrap();
        prop_assert_eq!(
            &r_mid.status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 5,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!r_mid.status.is_releasable());
        prop_assert_eq!(r_mid.status.historical_validity(), HistoricalValidity::Indeterminate);

        let r_late = reg.find_record("late").unwrap();
        prop_assert_eq!(&r_late.status, &RecordStatus::Accepted);
        prop_assert!(r_late.status.is_releasable());
        prop_assert_eq!(r_late.status.historical_validity(), HistoricalValidity::Valid);

        let r_other = reg.find_record("other").unwrap();
        prop_assert_eq!(&r_other.status, &RecordStatus::Accepted);

        // Second unbounded revocation starting at t_early escalates Flagged -> Quarantined
        // and quarantines late, while leaving already-quarantined mid and unrelated other untouched.
        let affected_2 = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-2".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_early,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 10,
            })
            .unwrap();
        prop_assert_eq!(affected_2, vec!["early".to_owned(), "late".to_owned()]);

        let r_early_after = reg.find_record("early").unwrap();
        prop_assert_eq!(
            &r_early_after.status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 10,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        // mid keeps its original quarantine timestamp.
        let r_mid_after = reg.find_record("mid").unwrap();
        prop_assert_eq!(
            &r_mid_after.status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 5,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );

        // Signed bytes and admission evidence are preserved untouched across every transition.
        let expected_ev = AdmissionEvidence {
            revocations_seen: 0,
            policy_version: policy_ver,
        };
        for rec in reg.records() {
            prop_assert_eq!(&rec.signed_bytes, &payload);
            prop_assert_eq!(&rec.admission_evidence, &expected_ev);
            prop_assert_eq!(rec.issuer_claimed_at, claimed_ts);
        }

        // Summary invariants.
        let summary = reg.summary_at(query_at);
        prop_assert_eq!(summary.total_revocations, reg.revocations().len());
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(query_at));
        prop_assert_eq!(summary.total_records, reg.records().len());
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
    }

    #[test]
    fn prop_revalidation_witness_and_reattestation(
        seed_revoked in prop::array::uniform32(any::<u8>()),
        seed_good in prop::array::uniform32(any::<u8>()),
        admitted_at in 10u64..5_000,
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(seed_revoked != seed_good);

        let sk_revoked = SigningKey::from_bytes(&seed_revoked);
        let vk_revoked = sk_revoked.verifying_key().to_bytes();
        let sk_good = SigningKey::from_bytes(&seed_good);
        let vk_good = sk_good.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-w".to_owned(),
            vk_revoked,
            "peer-x".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-a".to_owned(),
            vk_revoked,
            "peer-x".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();

        // Accepted record cannot be revalidated; unknown record fails.
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_owned()))
        );

        // Revoke vk_revoked starting at admitted_at -> both records Quarantined.
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-k".to_owned(),
            subject: RevocationSubject::Key(vk_revoked),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

        // Witness strictly before admitted_at is insufficient.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );

        // Witness at admitted_at clears rec-w.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 3,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        let rec_w = reg.find_record("rec-w").unwrap();
        prop_assert_eq!(
            &rec_w.status,
            &RecordStatus::Revalidated {
                revalidated_at: admitted_at + 3,
                method: RevalidationMethod::IndependentWitness,
            }
        );
        prop_assert!(rec_w.status.is_releasable());
        prop_assert_eq!(rec_w.status.historical_validity(), HistoricalValidity::Valid);
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 4,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_owned()))
        );

        // Reattestation: bad signature fails.
        let mut bad_sig = sk_good.sign(&payload).to_bytes();
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: vk_good,
                    signature: bad_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Reattestation under currently revoked key fails with AttestingKeyRevoked.
        let revoked_sig = sk_revoked.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: vk_revoked,
                    signature: revoked_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Reattestation under unrevoked key succeeds and preserves signed_bytes.
        let good_sig = sk_good.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: vk_good,
                    signature: good_sig,
                },
                admitted_at + 6,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        let rec_a = reg.find_record("rec-a").unwrap();
        prop_assert_eq!(&rec_a.signed_bytes, &payload);
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 2);
    }
}
