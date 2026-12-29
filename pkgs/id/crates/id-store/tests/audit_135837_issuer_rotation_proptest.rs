#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    fold_rotation_chain, issuer_id, recovery_commitment, references_rotation,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn key_for(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn event_id(seed: u8) -> Hash {
    Hash::digest([seed])
}

fn proven_rotation(
    mode: RotationMode,
    root_issuer: [u8; 32],
    currency: Hash,
    from_gen: u64,
    prev: Option<Hash>,
    successor: &SigningKey,
    asserted_compromise_from: Option<Hash>,
) -> IssuerRotation {
    let mut rot = IssuerRotation::unsigned(
        mode,
        root_issuer,
        currency,
        from_gen,
        prev,
        issuer_id(successor),
        asserted_compromise_from,
    );
    rot.prove_successor(successor).unwrap();
    rot
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_routine_chain_fold_is_permutation_and_duplicate_invariant(
        steps in 1usize..=4,
        base_seed in 1u8..=40,
        currency_seed in any::<u8>(),
    ) {
        let currency = Hash::digest([currency_seed]);
        let keys: Vec<SigningKey> = (0..=steps)
            .map(|i| key_for(base_seed.wrapping_add(u8::try_from(i).unwrap())))
            .collect();
        let root_id = issuer_id(&keys[0]);

        let mut forward = Vec::with_capacity(steps);
        let mut prev = None;
        for step in 0..steps {
            let ev = event_id(u8::try_from(step + 1).unwrap());
            let rot = proven_rotation(
                RotationMode::Routine,
                root_id,
                currency,
                u64::try_from(step).unwrap(),
                prev,
                &keys[step + 1],
                None,
            );
            forward.push((issuer_id(&keys[step]), ev, rot));
            prev = Some(ev);
        }

        let mut reversed_with_dups = forward.clone();
        reversed_with_dups.reverse();
        reversed_with_dups.extend(forward.clone());

        let c_fwd = fold_rotation_chain(&root_id, &currency, None, &forward);
        let c_rev = fold_rotation_chain(&root_id, &currency, None, &reversed_with_dups);

        prop_assert_eq!(&c_fwd, &c_rev);
        prop_assert_eq!(&c_fwd.status, &ChainStatus::Settled);
        prop_assert_eq!(c_fwd.active_generation(), u64::try_from(steps).unwrap());
        prop_assert_eq!(c_fwd.keys.len(), steps + 1);
        prop_assert_eq!(c_fwd.active_key(), &issuer_id(&keys[steps]));
        prop_assert!(c_fwd.is_active_key(&issuer_id(&keys[steps])));
        prop_assert!(!c_fwd.is_active_key(&root_id));
        prop_assert!(references_rotation(&c_fwd.transitions, &c_fwd.transitions[0]));
    }

    #[test]
    fn prop_competing_routine_rotations_conflict_and_single_recovery_resolves(
        base_seed in 50u8..=100,
        compromise_marker in any::<u8>(),
    ) {
        let currency = Hash::digest([99]);
        let gen0 = key_for(base_seed);
        let rival_a = key_for(base_seed.wrapping_add(1));
        let rival_b = key_for(base_seed.wrapping_add(2));
        let recovery = key_for(base_seed.wrapping_add(3));
        let clean_succ = key_for(base_seed.wrapping_add(4));

        let root_id = issuer_id(&gen0);
        let rec_id = issuer_id(&recovery);
        let commitment = recovery_commitment(&rec_id);

        let ev_a = event_id(10);
        let ev_b = event_id(20);
        let ev_rec = event_id(30);

        let rot_a = proven_rotation(RotationMode::Routine, root_id, currency, 0, None, &rival_a, None);
        let rot_b = proven_rotation(RotationMode::Routine, root_id, currency, 0, None, &rival_b, None);

        let conflicted = fold_rotation_chain(
            &root_id,
            &currency,
            Some(&commitment),
            &[(root_id, ev_a, rot_a.clone()), (root_id, ev_b, rot_b.clone())],
        );
        prop_assert_eq!(conflicted.active_generation(), 0);
        prop_assert!(matches!(
            conflicted.status,
            ChainStatus::Conflicted { generation: 1, ref candidates } if candidates.len() == 2
        ), "expected ChainStatus::Conflicted");

        let dispute_start = Some(event_id(compromise_marker));
        let rot_rec = proven_rotation(
            RotationMode::CompromiseRecovery,
            root_id,
            currency,
            0,
            None,
            &clean_succ,
            dispute_start,
        );

        let resolved = fold_rotation_chain(
            &root_id,
            &currency,
            Some(&commitment),
            &[
                (root_id, ev_a, rot_a),
                (rec_id, ev_rec, rot_rec),
                (root_id, ev_b, rot_b),
            ],
        );
        prop_assert_eq!(&resolved.status, &ChainStatus::Settled);
        prop_assert_eq!(resolved.active_generation(), 1);
        prop_assert_eq!(resolved.active_key(), &issuer_id(&clean_succ));
        prop_assert_eq!(resolved.recoveries.len(), 1);
        prop_assert_eq!(resolved.recoveries[0].event_id, ev_rec);
        prop_assert_eq!(resolved.recoveries[0].asserted_compromise_from, dispute_start);
        prop_assert_eq!(resolved.voided_transitions.len(), 2);
        prop_assert!(resolved.voided_transitions.contains(&ev_a));
        prop_assert!(resolved.voided_transitions.contains(&ev_b));
    }

    #[test]
    fn prop_validate_rejects_self_rotation_wrong_recovery_and_bad_shape(
        seed in 110u8..=160,
        gen_num in 1u64..100,
    ) {
        let currency = Hash::digest([7]);
        let author_key = key_for(seed);
        let succ_key = key_for(seed.wrapping_add(1));
        let wrong_rec = key_for(seed.wrapping_add(2));
        let real_rec = key_for(seed.wrapping_add(3));
        let root_id = issuer_id(&author_key);

        let self_rot = proven_rotation(RotationMode::Routine, root_id, currency, 0, None, &author_key, None);
        prop_assert_eq!(
            self_rot.validate(&root_id, None).unwrap_err(),
            RotationError::RoutineSuccessorIsAuthor
        );

        let bad_gen0 = proven_rotation(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            Some(event_id(1)),
            &succ_key,
            None,
        );
        prop_assert_eq!(
            bad_gen0.validate(&root_id, None).unwrap_err(),
            RotationError::UnexpectedPredecessor
        );

        let missing_prev = proven_rotation(
            RotationMode::Routine,
            root_id,
            currency,
            gen_num,
            None,
            &succ_key,
            None,
        );
        prop_assert_eq!(
            missing_prev.validate(&root_id, None).unwrap_err(),
            RotationError::MissingPredecessor
        );

        let rec_rot = proven_rotation(
            RotationMode::CompromiseRecovery,
            root_id,
            currency,
            0,
            None,
            &succ_key,
            None,
        );
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&wrong_rec), None).unwrap_err(),
            RotationError::RecoveryCommitmentMissing
        );
        let real_commit = recovery_commitment(&issuer_id(&real_rec));
        prop_assert_eq!(
            rec_rot.validate(&issuer_id(&wrong_rec), Some(&real_commit)).unwrap_err(),
            RotationError::RecoveryAuthorMismatch
        );

        let good_routine = proven_rotation(RotationMode::Routine, root_id, currency, 0, None, &succ_key, None);
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &good_routine).is_ok());
        prop_assert_eq!(
            check_rotation("other.kind", &good_routine).unwrap_err(),
            RotationError::KindMismatch {
                kind: "other.kind".to_owned(),
            }
        );
    }

    #[test]
    fn prop_serde_roundtrip_preserves_verification_and_rejects_unknown_fields(
        seed in 170u8..=220,
        extra_key in "extra_[a-z]{1,10}",
    ) {
        let currency = Hash::digest([55]);
        let gen0 = key_for(seed);
        let succ = key_for(seed.wrapping_add(1));
        let rot = proven_rotation(
            RotationMode::Routine,
            issuer_id(&gen0),
            currency,
            0,
            None,
            &succ,
            None,
        );

        let json = serde_json::to_string(&rot).unwrap();
        let back: IssuerRotation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &rot);
        prop_assert!(back.verify_successor_proof());

        let mut val = serde_json::to_value(&rot).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert(extra_key, serde_json::json!(true));
        prop_assert!(serde_json::from_value::<IssuerRotation>(val).is_err());

        let mut bad_len = serde_json::to_value(&rot).unwrap();
        bad_len
            .as_object_mut()
            .unwrap()
            .insert("successor_proof".to_owned(), serde_json::json!([1, 2, 3]));
        prop_assert!(serde_json::from_value::<IssuerRotation>(bad_len).is_err());
    }
}
