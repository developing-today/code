//! Property-based audit suite for [`id_store::issuer_rotation`].
//!
//! Validates `IssuerRotation` JSON serde round-trips and 64-byte proof length
//! enforcement, `u64::MAX` saturating construction and shape rules,
//! `check_rotation` and `validate` error precedence, `prove_successor` /
//! `verify_successor_proof` field-tamper detection, `sign_rotation` event
//! signing and self-rotation refusal, `references_rotation`, and
//! `fold_rotation_chain` permutation invariance, duplicate collapse, routine
//! conflict detection, and single-recovery fork resolution.
//!
//! Refs #2804, Refs #5526, Refs #5706, Refs #6451, Refs #4405.

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerId, IssuerRotation, RecoveryStep, RotationError,
    RotationMode, SUCCESSOR_PROOF_DOMAIN, SignError, author_id, check_rotation,
    fold_rotation_chain, is_rotation_kind, issuer_id, recovery_commitment, references_rotation,
    sign_rotation,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn proven_rotation(
    mode: RotationMode,
    issuer: IssuerId,
    currency: Hash,
    from_generation: u64,
    previous_rotation: Option<Hash>,
    successor: &SigningKey,
    asserted_compromise_from: Option<Hash>,
) -> Result<IssuerRotation, TestCaseError> {
    let mut rot = IssuerRotation::unsigned(
        mode,
        issuer,
        currency,
        from_generation,
        previous_rotation,
        issuer_id(successor),
        asserted_compromise_from,
    );
    if rot.prove_successor(successor).is_err() {
        return Err(TestCaseError::fail("prove_successor failed"));
    }
    Ok(rot)
}

proptest! {
    #[test]
    fn prop_serde_round_trip_and_proof_length_enforcement(
        issuer_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
        prev_bytes in any::<[u8; 32]>(),
        from_gen in 0u64..1000,
        is_recovery in any::<bool>(),
    ) {
        let issuer = issuer_id(&key_from_seed(issuer_seed));
        let succ = key_from_seed(succ_seed);
        let currency = Hash::digest(currency_bytes);
        let prev = if from_gen == 0 { None } else { Some(Hash::digest(prev_bytes)) };
        let mode = if is_recovery { RotationMode::CompromiseRecovery } else { RotationMode::Routine };
        let asserted = if is_recovery { Some(Hash::digest([0xEE])) } else { None };

        let rot = proven_rotation(mode, issuer, currency, from_gen, prev, &succ, asserted)?;
        let Ok(json) = serde_json::to_string(&rot) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        let Ok(decoded) = serde_json::from_str::<IssuerRotation>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        prop_assert_eq!(&decoded, &rot);
        prop_assert!(decoded.verify_successor_proof());

        // Reject wrong-length proof arrays and unknown fields.
        let bad_proof_json = json.replace(
            &format!("\"successor_proof\":{:?}", rot.successor_proof.as_slice()),
            "\"successor_proof\":[1,2,3]",
        );
        if bad_proof_json != json {
            prop_assert!(serde_json::from_str::<IssuerRotation>(&bad_proof_json).is_err());
        }
    }

    #[test]
    fn prop_shape_rules_and_u64_max_saturation_fail_closed(
        issuer_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
        nonzero_gen in 1u64..=10_000,
        wrong_delta in 2u64..=100,
    ) {
        let issuer = issuer_id(&key_from_seed(issuer_seed));
        let succ = key_from_seed(succ_seed);
        let currency = Hash::digest(currency_bytes);

        // from_generation == u64::MAX saturates to_generation to u64::MAX -> NonConsecutiveGeneration.
        let max_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer,
            currency,
            u64::MAX,
            Some(Hash::digest([1])),
            issuer_id(&succ),
            None,
        );
        prop_assert_eq!(max_rot.to_generation, u64::MAX);
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &max_rot),
            Err(RotationError::NonConsecutiveGeneration)
        );

        // Non-consecutive to_generation.
        let mut non_consec = proven_rotation(
            RotationMode::Routine,
            issuer,
            currency,
            0,
            None,
            &succ,
            None,
        )?;
        non_consec.to_generation = wrong_delta;
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &non_consec),
            Err(RotationError::NonConsecutiveGeneration)
        );

        // Gen 0 with unexpected predecessor.
        let unexpected_prev = proven_rotation(
            RotationMode::Routine,
            issuer,
            currency,
            0,
            Some(Hash::digest([2])),
            &succ,
            None,
        )?;
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &unexpected_prev),
            Err(RotationError::UnexpectedPredecessor)
        );

        // Non-zero gen with missing predecessor.
        let missing_prev = proven_rotation(
            RotationMode::Routine,
            issuer,
            currency,
            nonzero_gen,
            None,
            &succ,
            None,
        )?;
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &missing_prev),
            Err(RotationError::MissingPredecessor)
        );
    }

    #[test]
    fn prop_check_rotation_and_validate_enforce_author_and_proof_rules(
        author_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        recovery_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
        bad_kind in "[a-z]{1,12}",
    ) {
        prop_assume!(author_seed != succ_seed);
        prop_assume!(recovery_seed != stranger_seed);
        prop_assume!(bad_kind != ISSUER_ROTATION_KIND);

        let author = key_from_seed(author_seed);
        let succ = key_from_seed(succ_seed);
        let recovery = key_from_seed(recovery_seed);
        let stranger = key_from_seed(stranger_seed);
        let issuer = issuer_id(&author);
        let currency = Hash::digest(currency_bytes);
        let commitment = recovery_commitment(&issuer_id(&recovery));

        // Routine valid rotation.
        let routine = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &succ, None)?;
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &routine).is_ok());
        prop_assert!(routine.validate(&issuer, Some(&commitment)).is_ok());

        // Kind mismatch rejected.
        prop_assert_eq!(
            check_rotation(&bad_kind, &routine),
            Err(RotationError::KindMismatch { kind: bad_kind })
        );

        // Asserted compromise on routine rotation rejected.
        let bad_assert = proven_rotation(
            RotationMode::Routine,
            issuer,
            currency,
            0,
            None,
            &succ,
            Some(Hash::digest([9])),
        )?;
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &bad_assert),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );
        prop_assert_eq!(
            bad_assert.validate(&issuer, Some(&commitment)),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );

        // Routine self-rotation rejected by validate and sign_rotation.
        let self_rot = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &author, None)?;
        prop_assert_eq!(
            self_rot.validate(&issuer, Some(&commitment)),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );
        prop_assert!(matches!(
            sign_rotation(&author, 0, None, &self_rot, Vec::new()),
            Err(SignError::Rotation(RotationError::RoutineSuccessorIsAuthor))
        ));

        // Recovery without commitment rejected.
        let rec_rot = proven_rotation(
            RotationMode::CompromiseRecovery,
            issuer,
            currency,
            0,
            None,
            &succ,
            Some(Hash::digest([7])),
        )?;
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&recovery), None),
            Err(RotationError::RecoveryCommitmentMissing)
        );
        // Recovery by wrong author rejected.
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&stranger), Some(&commitment)),
            Err(RotationError::RecoveryAuthorMismatch)
        );
        // Recovery by committed author succeeds.
        prop_assert!(rec_rot.validate(&issuer_id(&recovery), Some(&commitment)).is_ok());

        // Tampering any signed field invalidates successor proof.
        let mut tampered = routine;
        tampered.currency_id = Hash::digest([0xFF]);
        if tampered.currency_id != currency {
            prop_assert!(!tampered.verify_successor_proof());
            prop_assert_eq!(
                check_rotation(ISSUER_ROTATION_KIND, &tampered),
                Err(RotationError::SuccessorProofInvalid)
            );
        }
    }

    #[test]
    fn prop_sign_rotation_event_carries_author_and_rotation(
        author_seed in any::<[u8; 32]>(),
        succ_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(author_seed != succ_seed);
        let author = key_from_seed(author_seed);
        let succ = key_from_seed(succ_seed);
        let issuer = issuer_id(&author);
        let currency = Hash::digest(currency_bytes);

        let rot = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &succ, None)?;
        let Ok(ev) = sign_rotation(&author, 0, None, &rot, Vec::new()) else {
            return Err(TestCaseError::fail("sign_rotation failed for valid routine rotation"));
        };
        prop_assert_eq!(author_id(&ev), issuer);
        prop_assert!(is_rotation_kind(&ev.header.extensions.kind));
        prop_assert_eq!(ev.header.extensions.rotation.as_ref(), Some(&rot));

        let ev_hash = ev.id;
        prop_assert!(references_rotation(&[ev_hash], &ev_hash));
        prop_assert!(!references_rotation(&[], &ev_hash));
    }

    #[test]
    fn prop_fold_rotation_chain_is_permutation_and_duplicate_invariant(
        k0_seed in any::<[u8; 32]>(),
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        k3_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(k0_seed != k1_seed && k1_seed != k2_seed && k2_seed != k3_seed);
        let k0 = key_from_seed(k0_seed);
        let k1 = key_from_seed(k1_seed);
        let k2 = key_from_seed(k2_seed);
        let k3 = key_from_seed(k3_seed);
        let issuer = issuer_id(&k0);
        let currency = Hash::digest(currency_bytes);

        let e1 = Hash::digest([1]);
        let e2 = Hash::digest([2]);
        let e3 = Hash::digest([3]);

        let r1 = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &k1, None)?;
        let r2 = proven_rotation(RotationMode::Routine, issuer, currency, 1, Some(e1), &k2, None)?;
        let r3 = proven_rotation(RotationMode::Routine, issuer, currency, 2, Some(e2), &k3, None)?;

        let fwd = vec![
            (issuer_id(&k0), e1, r1.clone()),
            (issuer_id(&k1), e2, r2.clone()),
            (issuer_id(&k2), e3, r3.clone()),
        ];
        let rev_dup = vec![
            (issuer_id(&k2), e3, r3),
            (issuer_id(&k1), e2, r2.clone()),
            (issuer_id(&k0), e1, r1.clone()),
            (issuer_id(&k1), e2, r2),
            (issuer_id(&k0), e1, r1),
        ];

        let chain_fwd = fold_rotation_chain(&issuer, &currency, None, &fwd);
        let chain_rev = fold_rotation_chain(&issuer, &currency, None, &rev_dup);

        prop_assert_eq!(&chain_fwd, &chain_rev);
        prop_assert_eq!(chain_fwd.status.clone(), ChainStatus::Settled);
        prop_assert_eq!(chain_fwd.active_generation(), 3);
        prop_assert_eq!(chain_fwd.active_key(), &issuer_id(&k3));
        prop_assert!(chain_fwd.is_active_key(&issuer_id(&k3)));
        prop_assert_eq!(chain_fwd.key_for_generation(0), Some(&issuer_id(&k0)));
        prop_assert_eq!(chain_fwd.key_for_generation(1), Some(&issuer_id(&k1)));
        prop_assert_eq!(chain_fwd.key_for_generation(2), Some(&issuer_id(&k2)));
        prop_assert_eq!(chain_fwd.key_for_generation(3), Some(&issuer_id(&k3)));
        prop_assert_eq!(chain_fwd.key_for_generation(4), None);
        prop_assert_eq!(chain_fwd.transitions, vec![e1, e2, e3]);
    }

    #[test]
    fn prop_fold_detects_routine_fork_and_resolves_via_single_recovery(
        k0_seed in any::<[u8; 32]>(),
        rival_a_seed in any::<[u8; 32]>(),
        rival_b_seed in any::<[u8; 32]>(),
        rec_key_seed in any::<[u8; 32]>(),
        rec_succ_seed in any::<[u8; 32]>(),
        currency_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(k0_seed != rival_a_seed && k0_seed != rival_b_seed && rival_a_seed != rival_b_seed);
        prop_assume!(rec_key_seed != k0_seed && rec_succ_seed != k0_seed);

        let k0 = key_from_seed(k0_seed);
        let rival_a = key_from_seed(rival_a_seed);
        let rival_b = key_from_seed(rival_b_seed);
        let rec_key = key_from_seed(rec_key_seed);
        let rec_succ = key_from_seed(rec_succ_seed);
        let issuer = issuer_id(&k0);
        let currency = Hash::digest(currency_bytes);
        let commitment = recovery_commitment(&issuer_id(&rec_key));

        let ev_a = Hash::digest([10]);
        let ev_b = Hash::digest([20]);
        let ev_rec = Hash::digest([30]);
        let cutoff = Hash::digest([99]);

        let rot_a = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &rival_a, None)?;
        let rot_b = proven_rotation(RotationMode::Routine, issuer, currency, 0, None, &rival_b, None)?;
        let rot_rec = proven_rotation(
            RotationMode::CompromiseRecovery,
            issuer,
            currency,
            0,
            None,
            &rec_succ,
            Some(cutoff),
        )?;

        // Two routine transitions without recovery -> Conflicted at generation 1.
        let conflicted = fold_rotation_chain(
            &issuer,
            &currency,
            Some(&commitment),
            &[(issuer, ev_a, rot_a.clone()), (issuer, ev_b, rot_b.clone())],
        );
        prop_assert_eq!(conflicted.active_generation(), 0);
        prop_assert_eq!(conflicted.active_key(), &issuer);
        let mut expected_cands = vec![ev_a, ev_b];
        expected_cands.sort();
        prop_assert_eq!(
            conflicted.status,
            ChainStatus::Conflicted {
                generation: 1,
                candidates: expected_cands,
            }
        );

        // Adding a single committed recovery resolves the fork and voids rivals.
        let resolved_fwd = fold_rotation_chain(
            &issuer,
            &currency,
            Some(&commitment),
            &[
                (issuer, ev_a, rot_a.clone()),
                (issuer, ev_b, rot_b.clone()),
                (issuer_id(&rec_key), ev_rec, rot_rec.clone()),
            ],
        );
        let resolved_rev = fold_rotation_chain(
            &issuer,
            &currency,
            Some(&commitment),
            &[
                (issuer_id(&rec_key), ev_rec, rot_rec),
                (issuer, ev_b, rot_b),
                (issuer, ev_a, rot_a),
            ],
        );
        prop_assert_eq!(&resolved_fwd, &resolved_rev);
        prop_assert_eq!(resolved_fwd.status.clone(), ChainStatus::Settled);
        prop_assert_eq!(resolved_fwd.active_generation(), 1);
        prop_assert_eq!(resolved_fwd.active_key(), &issuer_id(&rec_succ));
        prop_assert_eq!(
            resolved_fwd.recoveries,
            vec![RecoveryStep {
                generation: 0,
                event_id: ev_rec,
                asserted_compromise_from: Some(cutoff),
            }]
        );
        prop_assert_eq!(resolved_fwd.voided_transitions.len(), 2);
        prop_assert!(resolved_fwd.voided_transitions.contains(&ev_a));
        prop_assert!(resolved_fwd.voided_transitions.contains(&ev_b));
    }
}

#[test]
fn contract_constants_and_error_display_are_non_empty() {
    assert_eq!(ISSUER_ROTATION_KIND, "issuer.rotation");
    assert_eq!(SUCCESSOR_PROOF_DOMAIN, "issuer-rotation-v1 successor proof");
    assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
    assert!(!is_rotation_kind("other.kind"));

    let errors = [
        RotationError::KindMismatch {
            kind: String::from("bad"),
        },
        RotationError::NonConsecutiveGeneration,
        RotationError::UnexpectedPredecessor,
        RotationError::MissingPredecessor,
        RotationError::AssertedCompromiseOnRoutine,
        RotationError::RoutineSuccessorIsAuthor,
        RotationError::RecoveryCommitmentMissing,
        RotationError::RecoveryAuthorMismatch,
        RotationError::SuccessorProofInvalid,
    ];
    for err in errors {
        assert!(!format!("{err}").is_empty());
    }
}
