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

// ---- Divergent union (r47): `id-sync-audit-20261223-140817-fed-b02-key-revocation-proptest-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Main uses a #[path] include, patch used the public id_sync API; patch types aliased Div* and helpers div_* (arb_reason collided) so the two type universes do not collide.

use id_sync::federation::slices::b02_key_revocation::{
    AffectCause as DivAffectCause,
    Decision as DivDecision,
    DenyReason as DivDenyReason,
    HistoricalValidity as DivHistoricalValidity,
    RecordStatus as DivRecordStatus,
    RevalidationEvidence as DivRevalidationEvidence,
    RevalidationMethod as DivRevalidationMethod,
    RevocationError as DivRevocationError,
    RevocationReason as DivRevocationReason,
    RevocationRecord as DivRevocationRecord,
    RevocationRegistry as DivRevocationRegistry,
    RevocationSubject as DivRevocationSubject,
};

fn div_make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn div_distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

fn div_arb_reason() -> impl Strategy<Value = DivRevocationReason> {
    prop_oneof![
        Just(DivRevocationReason::KeyCompromise),
        Just(DivRevocationReason::PeerCompromise),
        Just(DivRevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    #[test]
    fn prop_revocation_record_interval_and_covers_boundaries(
        key in any::<[u8; 32]>(),
        from in any::<u64>(),
        until in prop::option::of(any::<u64>()),
        at in any::<u64>(),
        reason in div_arb_reason(),
        recorded_at in any::<u64>(),
    ) {
        let rec = DivRevocationRecord {
            record_id: String::from("rev-1"),
            subject: DivRevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at,
        };
        let expected_valid = match until {
            Some(u) => from < u,
            None => true,
        };
        let expected_covers = at >= from
            && match until {
                Some(u) => at < u,
                None => true,
            };
        prop_assert_eq!(rec.interval_valid(), expected_valid);
        prop_assert_eq!(rec.covers(at), expected_covers);
    }

    #[test]
    fn prop_inverted_interval_and_duplicate_revocation_rejected(
        key in any::<[u8; 32]>(),
        from in 1u64..=1_000_000u64,
        back in 0u64..=1_000_000u64,
        span in 1u64..=10_000u64,
        reason in div_arb_reason(),
    ) {
        let mut reg = DivRevocationRegistry::new();
        let bad_until = from.saturating_sub(back);
        let bad_rec = DivRevocationRecord {
            record_id: String::from("rev-bad"),
            subject: DivRevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(bad_until),
            reason,
            recorded_at: from,
        };
        prop_assert_eq!(
            reg.apply_revocation(bad_rec),
            Err(DivRevocationError::InvertedInterval {
                from,
                until: bad_until,
            })
        );
        prop_assert!(reg.revocations().is_empty());

        let ok_rec = DivRevocationRecord {
            record_id: String::from("rev-ok"),
            subject: DivRevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(from + span),
            reason,
            recorded_at: from,
        };
        prop_assert_eq!(reg.apply_revocation(ok_rec.clone()), Ok(Vec::new()));
        prop_assert_eq!(
            reg.apply_revocation(ok_rec),
            Err(DivRevocationError::DuplicateRevocationId(String::from("rev-ok")))
        );
        prop_assert_eq!(reg.revocations().len(), 1);
    }

    #[test]
    fn prop_admission_and_relay_decisions_match_and_key_precedes_peer(
        key in any::<[u8; 32]>(),
        k_from in 10u64..=1_000u64,
        k_span in 1u64..=500u64,
        p_from in 10u64..=1_000u64,
        p_span in 1u64..=500u64,
        probe in 0u64..=2_000u64,
        reason in div_arb_reason(),
    ) {
        let mut reg = DivRevocationRegistry::new();
        let peer = String::from("peer-alpha");
        let k_until = k_from + k_span;
        let p_until = p_from + p_span;

        let applied_rev_key = reg.apply_revocation(DivRevocationRecord {
                record_id: String::from("rev-key"),
                subject: DivRevocationSubject::Key(key),
                effective_from: k_from,
                effective_until: Some(k_until),
                reason,
                recorded_at: k_from,
            });
        prop_assert!(applied_rev_key.is_ok());
        let applied_rev_peer = reg.apply_revocation(DivRevocationRecord {
                record_id: String::from("rev-peer"),
                subject: DivRevocationSubject::Peer(peer.clone()),
                effective_from: p_from,
                effective_until: Some(p_until),
                reason,
                recorded_at: p_from,
            });
        prop_assert!(applied_rev_peer.is_ok());

        let key_blocked = probe >= k_from && probe < k_until;
        let peer_blocked = probe >= p_from && probe < p_until;
        prop_assert_eq!(reg.is_key_blocked_at(&key, probe), key_blocked);
        prop_assert_eq!(reg.is_peer_blocked_at(&peer, probe), peer_blocked);

        let expected = if key_blocked {
            DivDecision::Deny(DivDenyReason::RevokedKey)
        } else if peer_blocked {
            DivDecision::Deny(DivDenyReason::DisabledPeer)
        } else {
            DivDecision::Allow
        };
        prop_assert_eq!(reg.admission_decision(&key, &peer, probe), expected);
        prop_assert_eq!(reg.relay_decision(&key, &peer, probe), expected);

        let admit_res = reg.admit(
            String::from("rec-probe"),
            key,
            peer,
            probe,
            1,
            None,
            vec![1, 2, 3],
        );
        match expected {
            DivDecision::Allow => {
                prop_assert_eq!(admit_res, Ok(()));
                prop_assert_eq!(reg.records().len(), 1);
            }
            DivDecision::Deny(DivDenyReason::RevokedKey) => {
                prop_assert_eq!(admit_res, Err(DivRevocationError::RevokedKey));
                prop_assert!(reg.records().is_empty());
            }
            DivDecision::Deny(DivDenyReason::DisabledPeer) => {
                prop_assert_eq!(admit_res, Err(DivRevocationError::DisabledPeer));
                prop_assert!(reg.records().is_empty());
            }
        }
    }

    #[test]
    fn prop_apply_revocation_sweeps_flags_quarantines_escalates_and_preserves_bytes(
        seed in any::<[u8; 32]>(),
        t_early in 10u64..=10_000u64,
        gap1 in 1u64..=1_000u64,
        gap2 in 1u64..=1_000u64,
        policy_version in any::<u64>(),
        claimed in prop::option::of(any::<u64>()),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let (_, vk) = div_make_key(seed);
        let (_, other_vk) = div_make_key(div_distinct_seed(seed, 1));
        prop_assume!(vk != other_vk);

        let t_mid = t_early + gap1;
        let t_late = t_mid + gap2;
        let mut reg = DivRevocationRegistry::new();

        prop_assert!(reg
            .admit(
                String::from("r-early"),
                vk,
                String::from("peer-a"),
                t_early,
                policy_version,
                claimed,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("r-mid"),
                vk,
                String::from("peer-a"),
                t_mid,
                policy_version,
                claimed,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("r-late"),
                vk,
                String::from("peer-a"),
                t_late,
                policy_version,
                claimed,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("r-other"),
                other_vk,
                String::from("peer-b"),
                t_mid,
                policy_version,
                claimed,
                payload.clone(),
            )
            .is_ok());

        let affected1 = reg.apply_revocation(DivRevocationRecord {
            record_id: String::from("rev-bounded"),
            subject: DivRevocationSubject::Key(vk),
            effective_from: t_mid,
            effective_until: Some(t_late),
            reason: DivRevocationReason::KeyCompromise,
            recorded_at: t_late + 10,
        });
        prop_assert_eq!(
            affected1,
            Ok(vec![String::from("r-early"), String::from("r-mid")])
        );

        if let Some(r) = reg.find_record("r-early") {
            prop_assert_eq!(
                &r.status,
                &DivRecordStatus::Flagged {
                    flagged_at: t_late + 10,
                    cause: DivAffectCause::AdmittedBeforeRevocation,
                }
            );
            prop_assert!(r.status.is_releasable());
            prop_assert_eq!(r.status.historical_validity(), DivHistoricalValidity::Indeterminate);
            prop_assert_eq!(&r.signed_bytes, &payload);
            prop_assert_eq!(r.admission_evidence.policy_version, policy_version);
        }
        if let Some(r) = reg.find_record("r-mid") {
            prop_assert_eq!(
                &r.status,
                &DivRecordStatus::Quarantined {
                    quarantined_at: t_late + 10,
                    cause: DivAffectCause::AdmittedUnderRevocation,
                }
            );
            prop_assert!(!r.status.is_releasable());
            prop_assert_eq!(r.status.historical_validity(), DivHistoricalValidity::Indeterminate);
            prop_assert_eq!(&r.signed_bytes, &payload);
        }
        if let Some(r) = reg.find_record("r-late") {
            prop_assert_eq!(&r.status, &DivRecordStatus::Accepted);
        }
        if let Some(r) = reg.find_record("r-other") {
            prop_assert_eq!(&r.status, &DivRecordStatus::Accepted);
        }

        // Second wider revocation escalates r-early from Flagged -> Quarantined
        // and quarantines r-late while leaving r-mid sticky and r-other untouched.
        let affected2 = reg.apply_revocation(DivRevocationRecord {
            record_id: String::from("rev-wide"),
            subject: DivRevocationSubject::Key(vk),
            effective_from: t_early,
            effective_until: None,
            reason: DivRevocationReason::KeyCompromise,
            recorded_at: t_late + 20,
        });
        prop_assert_eq!(
            affected2,
            Ok(vec![String::from("r-early"), String::from("r-late")])
        );
        if let Some(r) = reg.find_record("r-early") {
            prop_assert_eq!(
                &r.status,
                &DivRecordStatus::Quarantined {
                    quarantined_at: t_late + 20,
                    cause: DivAffectCause::AdmittedUnderRevocation,
                }
            );
            prop_assert_eq!(&r.signed_bytes, &payload);
        }
        if let Some(r) = reg.find_record("r-other") {
            prop_assert_eq!(&r.status, &DivRecordStatus::Accepted);
        }
    }

    #[test]
    fn prop_revalidation_witness_and_reattestation_boundaries(
        seed in any::<[u8; 32]>(),
        admitted_at in 1u64..=100_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        flip_idx in 0usize..64usize,
    ) {
        let (revoked_sk, revoked_vk) = div_make_key(seed);
        let (attest_sk, attest_vk) = div_make_key(div_distinct_seed(seed, 1));
        prop_assume!(revoked_vk != attest_vk);

        let mut reg = DivRevocationRegistry::new();
        prop_assert!(reg
            .admit(
                String::from("r1"),
                revoked_vk,
                String::from("peer-1"),
                admitted_at,
                7,
                None,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                String::from("r2"),
                revoked_vk,
                String::from("peer-1"),
                admitted_at,
                7,
                None,
                payload.clone(),
            )
            .is_ok());
        let applied_rev_1 = reg.apply_revocation(DivRevocationRecord {
                record_id: String::from("rev-1"),
                subject: DivRevocationSubject::Key(revoked_vk),
                effective_from: admitted_at,
                effective_until: None,
                reason: DivRevocationReason::KeyCompromise,
                recorded_at: admitted_at + 1,
            });
        prop_assert!(applied_rev_1.is_ok());

        let now = admitted_at + 5;
        // Unknown record.
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &DivRevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                now,
            ),
            Err(DivRevocationError::UnknownRecord(String::from("missing")))
        );

        // Witness strictly before admitted_at is insufficient.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &DivRevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                now,
            ),
            Err(DivRevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );

        // Witness at admitted_at clears r1.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &DivRevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                now,
            ),
            Ok(DivRevalidationMethod::IndependentWitness)
        );
        if let Some(r1) = reg.find_record("r1") {
            prop_assert!(r1.status.is_releasable());
            prop_assert_eq!(r1.status.historical_validity(), DivHistoricalValidity::Valid);
            prop_assert_eq!(&r1.signed_bytes, &payload);
        }
        // Already revalidated -> not eligible.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &DivRevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                now,
            ),
            Err(DivRevocationError::NotEligibleForRevalidation(String::from("r1")))
        );

        // Re-attestation on r2: bad signature rejected, revoked key rejected, valid unrevoked key clears.
        let mut bad_sig = attest_sk.sign(&payload).to_bytes();
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &DivRevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: bad_sig,
                },
                now,
            ),
            Err(DivRevocationError::BadAttestationSignature)
        );

        let revoked_sig = revoked_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &DivRevalidationEvidence::Reattested {
                    key: revoked_vk,
                    signature: revoked_sig,
                },
                now,
            ),
            Err(DivRevocationError::AttestingKeyRevoked)
        );

        let good_sig = attest_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &DivRevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: good_sig,
                },
                now,
            ),
            Ok(DivRevalidationMethod::Reattestation)
        );
        if let Some(r2) = reg.find_record("r2") {
            prop_assert!(r2.status.is_releasable());
            prop_assert_eq!(r2.status.historical_validity(), DivHistoricalValidity::Valid);
            prop_assert_eq!(&r2.signed_bytes, &payload);
        }
    }

    #[test]
    fn prop_duplicate_record_id_and_display_non_empty(
        key in any::<[u8; 32]>(),
        at in 0u64..=10_000u64,
    ) {
        let mut reg = DivRevocationRegistry::new();
        prop_assert_eq!(
            reg.admit(
                String::from("dup-1"),
                key,
                String::from("peer-1"),
                at,
                1,
                None,
                vec![9],
            ),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit(
                String::from("dup-1"),
                key,
                String::from("peer-1"),
                at,
                1,
                None,
                vec![9],
            ),
            Err(DivRevocationError::DuplicateRecordId(String::from("dup-1")))
        );

        let reasons = [
            DivRevocationReason::KeyCompromise,
            DivRevocationReason::PeerCompromise,
            DivRevocationReason::AdministrativeDisable,
        ];
        for reason in reasons {
            let reason_display = format!("{reason}");
            prop_assert!(!reason_display.is_empty());
        }
        let errors = [
            DivRevocationError::DuplicateRevocationId(String::from("a")),
            DivRevocationError::DuplicateRecordId(String::from("b")),
            DivRevocationError::InvertedInterval { from: 5, until: 2 },
            DivRevocationError::RevokedKey,
            DivRevocationError::DisabledPeer,
            DivRevocationError::UnknownRecord(String::from("c")),
            DivRevocationError::NotEligibleForRevalidation(String::from("d")),
            DivRevocationError::InsufficientWitness {
                through: 1,
                admitted_at: 2,
            },
            DivRevocationError::AttestingKeyRevoked,
            DivRevocationError::BadAttestationSignature,
        ];
        for err in errors {
            let err_display = format!("{err}");
            prop_assert!(!err_display.is_empty());
        }
    }
}
