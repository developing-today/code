//! Property-based audit tests for `federation::slices::b02_key_revocation`
//! (Refs #10204, Refs #4406).
//!
//! Verifies interval validity and half-open coverage bounds, admission and
//! relay denial precedence, retroactive sweep flagging and quarantine with
//! byte/evidence immutability, sticky escalation without de-escalation,
//! bounded sweep exclusion, witness and Ed25519 re-attestation revalidation,
//! and `RevocationSummary` partition invariants.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn bumped_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    if let Some(first) = seed.first_mut() {
        *first = first.wrapping_add(bump);
    }
    seed
}

proptest! {
    #[test]
    fn prop_interval_validity_and_half_open_coverage(
        key in any::<[u8; 32]>(),
        from in 0u64..50_000u64,
        until in prop::option::of(0u64..50_000u64),
        at in 0u64..50_000u64,
        recorded_at in 0u64..50_000u64,
        reason in arb_reason(),
    ) {
        let rec = RevocationRecord {
            record_id: String::from("rev-1"),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at,
        };
        let valid = until.is_none_or(|u| from < u);
        prop_assert_eq!(rec.interval_valid(), valid);
        if valid {
            let expected_cover = at >= from && until.is_none_or(|u| at < u);
            prop_assert_eq!(rec.covers(at), expected_cover);
        }

        let mut reg = RevocationRegistry::new();
        let res = reg.apply_revocation(rec.clone());
        if valid {
            prop_assert_eq!(res, Ok(Vec::new()));
            prop_assert_eq!(
                reg.apply_revocation(rec),
                Err(RevocationError::DuplicateRevocationId(String::from("rev-1")))
            );
        } else {
            let expected_until = until.unwrap_or(from);
            prop_assert_eq!(
                res,
                Err(RevocationError::InvertedInterval {
                    from,
                    until: expected_until,
                })
            );
        }
    }

    #[test]
    fn prop_admission_and_relay_decisions_match_and_key_precedes_peer(
        key in any::<[u8; 32]>(),
        from_key in 0u64..10_000u64,
        from_peer in 0u64..10_000u64,
        at in 0u64..15_000u64,
        reason in arb_reason(),
    ) {
        let mut reg = RevocationRegistry::new();
        let peer = String::from("peer-alpha");
        let r_key = RevocationRecord {
            record_id: String::from("rk"),
            subject: RevocationSubject::Key(key),
            effective_from: from_key,
            effective_until: None,
            reason,
            recorded_at: from_key,
        };
        let r_peer = RevocationRecord {
            record_id: String::from("rp"),
            subject: RevocationSubject::Peer(peer.clone()),
            effective_from: from_peer,
            effective_until: None,
            reason,
            recorded_at: from_peer,
        };
        prop_assert!(reg.apply_revocation(r_key).is_ok());
        prop_assert!(reg.apply_revocation(r_peer).is_ok());

        let expected = if at >= from_key {
            Decision::Deny(DenyReason::RevokedKey)
        } else if at >= from_peer {
            Decision::Deny(DenyReason::DisabledPeer)
        } else {
            Decision::Allow
        };
        prop_assert_eq!(reg.admission_decision(&key, &peer, at), expected);
        prop_assert_eq!(reg.relay_decision(&key, &peer, at), expected);
    }

    #[test]
    fn prop_sweep_flags_before_quarantines_at_or_after_and_preserves_bytes(
        seed in any::<[u8; 32]>(),
        t_before in 0u64..10_000u64,
        gap1 in 1u64..5_000u64,
        gap2 in 0u64..5_000u64,
        claimed in prop::option::of(any::<u64>()),
        policy_ver in any::<u64>(),
        bytes_before in prop::collection::vec(any::<u8>(), 0..64),
        bytes_after in prop::collection::vec(any::<u8>(), 0..64),
        reason in arb_reason(),
    ) {
        let (_, key) = make_key(seed);
        let (_, other_key) = make_key(bumped_seed(seed, 1));
        let eff_from = t_before.saturating_add(gap1);
        let t_after = eff_from.saturating_add(gap2);

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit(
                String::from("rec-before"),
                key,
                String::from("peer-1"),
                t_before,
                policy_ver,
                claimed,
                bytes_before.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("rec-after"),
                key,
                String::from("peer-1"),
                t_after,
                policy_ver,
                claimed,
                bytes_after.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("rec-other"),
                other_key,
                String::from("peer-2"),
                t_after,
                policy_ver,
                claimed,
                vec![1, 2, 3],
            )
            .is_ok());

        let rev = RevocationRecord {
            record_id: String::from("rev-sweep"),
            subject: RevocationSubject::Key(key),
            effective_from: eff_from,
            effective_until: None,
            reason,
            recorded_at: t_after.saturating_add(1),
        };
        let affected = reg.apply_revocation(rev);
        prop_assert_eq!(
            affected,
            Ok(vec![String::from("rec-before"), String::from("rec-after")])
        );

        if let Some(before) = reg.find_record("rec-before") {
            prop_assert_eq!(before.signed_bytes.as_slice(), bytes_before.as_slice());
            prop_assert_eq!(before.admission_evidence.policy_version, policy_ver);
            prop_assert!(before.status.is_releasable());
            prop_assert_eq!(
                before.status.historical_validity(),
                HistoricalValidity::Indeterminate
            );
            prop_assert!(matches!(
                before.status,
                RecordStatus::Flagged {
                    cause: AffectCause::AdmittedBeforeRevocation,
                    ..
                }
            ), "expected the asserted status variant");
        } else {
            prop_assert!(false, "rec-before missing");
        }

        if let Some(after) = reg.find_record("rec-after") {
            prop_assert_eq!(after.signed_bytes.as_slice(), bytes_after.as_slice());
            prop_assert_eq!(after.admission_evidence.policy_version, policy_ver);
            prop_assert!(!after.status.is_releasable());
            prop_assert_eq!(
                after.status.historical_validity(),
                HistoricalValidity::Indeterminate
            );
            prop_assert!(matches!(
                after.status,
                RecordStatus::Quarantined {
                    cause: AffectCause::AdmittedUnderRevocation,
                    ..
                }
            ), "expected the asserted status variant");
        } else {
            prop_assert!(false, "rec-after missing");
        }

        if let Some(other) = reg.find_record("rec-other") {
            prop_assert_eq!(&other.status, &RecordStatus::Accepted);
            prop_assert!(other.status.is_releasable());
            prop_assert_eq!(other.status.historical_validity(), HistoricalValidity::Valid);
        } else {
            prop_assert!(false, "rec-other missing");
        }
    }

    #[test]
    fn prop_later_wider_revocation_escalates_flagged_and_never_deescalates(
        key in any::<[u8; 32]>(),
        t_mid in 10u64..10_000u64,
        narrow_offset in 1u64..5_000u64,
        wide_back in 0u64..10u64,
    ) {
        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit(
                String::from("r-mid"),
                key,
                String::from("p1"),
                t_mid,
                1,
                None,
                vec![9, 8, 7],
            )
            .is_ok());

        let narrow_from = t_mid.saturating_add(narrow_offset);
        let wide_from = t_mid.saturating_sub(wide_back);

        let r1 = RevocationRecord {
            record_id: String::from("rev-narrow"),
            subject: RevocationSubject::Key(key),
            effective_from: narrow_from,
            effective_until: None,
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: narrow_from,
        };
        prop_assert_eq!(reg.apply_revocation(r1), Ok(vec![String::from("r-mid")]));
        if let Some(rec) = reg.find_record("r-mid") {
            prop_assert!(matches!(rec.status, RecordStatus::Flagged { .. }), "expected the asserted status variant");
        }

        let r2 = RevocationRecord {
            record_id: String::from("rev-wide"),
            subject: RevocationSubject::Key(key),
            effective_from: wide_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: narrow_from.saturating_add(1),
        };
        prop_assert_eq!(reg.apply_revocation(r2), Ok(vec![String::from("r-mid")]));
        if let Some(rec) = reg.find_record("r-mid") {
            prop_assert!(matches!(rec.status, RecordStatus::Quarantined { .. }), "expected the asserted status variant");
        }

        let r3 = RevocationRecord {
            record_id: String::from("rev-later"),
            subject: RevocationSubject::Key(key),
            effective_from: narrow_from.saturating_add(10),
            effective_until: None,
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: narrow_from.saturating_add(10),
        };
        prop_assert_eq!(reg.apply_revocation(r3), Ok(Vec::new()));
        if let Some(rec) = reg.find_record("r-mid") {
            prop_assert!(matches!(rec.status, RecordStatus::Quarantined { .. }), "expected the asserted status variant");
        }
    }

    #[test]
    fn prop_bounded_revocation_sweep_ignores_records_admitted_at_or_after_until(
        key in any::<[u8; 32]>(),
        from in 0u64..10_000u64,
        span in 1u64..5_000u64,
        after_offset in 0u64..5_000u64,
    ) {
        let until = from.saturating_add(span);
        let admitted_at = until.saturating_add(after_offset);

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit(
                String::from("r-post"),
                key,
                String::from("peer-1"),
                admitted_at,
                1,
                None,
                vec![4, 5, 6],
            )
            .is_ok());

        let rev = RevocationRecord {
            record_id: String::from("rev-bounded"),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: until,
        };
        prop_assert_eq!(reg.apply_revocation(rev), Ok(Vec::new()));
        if let Some(rec) = reg.find_record("r-post") {
            prop_assert_eq!(&rec.status, &RecordStatus::Accepted);
        }
    }

    #[test]
    fn prop_witness_and_reattestation_revalidation_invariants(
        seed in any::<[u8; 32]>(),
        admitted_at in 1u64..10_000u64,
        now in 10_000u64..20_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        flip_idx in 0usize..64usize,
    ) {
        let (_, bad_vk) = make_key(seed);
        let (good_sk, good_vk) = make_key(bumped_seed(seed, 1));
        let (revoked_att_sk, revoked_att_vk) = make_key(bumped_seed(seed, 2));

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit(
                String::from("r-witness"),
                bad_vk,
                String::from("p1"),
                admitted_at,
                1,
                None,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("r-attest"),
                bad_vk,
                String::from("p1"),
                admitted_at,
                1,
                None,
                payload.clone(),
            )
            .is_ok());

        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-bad"),
                subject: RevocationSubject::Key(bad_vk),
                effective_from: admitted_at,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: admitted_at,
            })
            .is_ok(), "expected the revocation to apply");
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-att"),
                subject: RevocationSubject::Key(revoked_att_vk),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .is_ok(), "expected the revocation to apply");

        let short_through = admitted_at.saturating_sub(1);
        prop_assert_eq!(
            reg.revalidate(
                "r-witness",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: short_through,
                },
                now,
            ),
            Err(RevocationError::InsufficientWitness {
                through: short_through,
                admitted_at,
            })
        );
        prop_assert_eq!(
            reg.revalidate(
                "r-witness",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                now,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            reg.revalidate(
                "r-witness",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                now,
            ),
            Err(RevocationError::NotEligibleForRevalidation(String::from(
                "r-witness"
            )))
        );

        let rev_sig = revoked_att_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-attest",
                &RevalidationEvidence::Reattested {
                    key: revoked_att_vk,
                    signature: rev_sig,
                },
                now,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        let good_sig = good_sk.sign(&payload).to_bytes();
        let mut bad_sig = good_sig;
        if let Some(byte) = bad_sig.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(
            reg.revalidate(
                "r-attest",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: bad_sig,
                },
                now,
            ),
            Err(RevocationError::BadAttestationSignature)
        );
        prop_assert_eq!(
            reg.revalidate(
                "r-attest",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: good_sig,
                },
                now,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    #[test]
    fn prop_summary_partition_matches_record_and_revocation_counts(
        seed in any::<[u8; 32]>(),
        t0 in 10u64..1_000u64,
        probe in 0u64..5_000u64,
    ) {
        let (_, k1) = make_key(seed);
        let (_, k2) = make_key(bumped_seed(seed, 1));
        let mut reg = RevocationRegistry::new();

        prop_assert!(reg
            .admit(String::from("r1"), k1, String::from("p1"), t0.saturating_sub(5), 1, None, vec![1])
            .is_ok());
        prop_assert!(reg
            .admit(String::from("r2"), k1, String::from("p1"), t0, 1, None, vec![2])
            .is_ok());
        prop_assert!(reg
            .admit(String::from("r3"), k1, String::from("p1"), t0.saturating_add(1), 1, None, vec![3])
            .is_ok());
        prop_assert!(reg
            .admit(String::from("r4"), k2, String::from("p2"), t0, 1, None, vec![4])
            .is_ok());

        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-1"),
                subject: RevocationSubject::Key(k1),
                effective_from: t0,
                effective_until: Some(t0.saturating_add(100)),
                reason: RevocationReason::KeyCompromise,
                recorded_at: t0,
            })
            .is_ok(), "expected the revocation to apply");
        prop_assert!(reg
            .revalidate(
                "r3",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: t0.saturating_add(1),
                },
                t0.saturating_add(2),
            )
            .is_ok(), "expected the revalidation to apply");

        let summary = reg.summary_at(probe);
        prop_assert_eq!(summary.total_revocations, reg.revocations().len());
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(probe));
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
}
