//! Pass-5 property-based audit tests for `id_store::issuer_rotation`.
//!
//! Covers multi-generation routine rotation signing, successor-proof
//! verification, order-independent `fold_rotation_chain` settlement,
//! fork detection (`ChainStatus::Conflicted`) with recovery resolution and
//! `voided_transitions` accounting, and boundary validation (`u64::MAX`,
//! wrong kind, and `references_rotation`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerRotation, RotationMode, check_rotation,
    fold_rotation_chain, is_rotation_kind, issuer_id, recovery_commitment, references_rotation,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn routine_rotation_chain_folds_deterministically_regardless_of_input_order(
        seeds in prop::collection::btree_set(1u8..200u8, 2..6),
        currency_seed in any::<u8>(),
    ) {
        let keys: Vec<SigningKey> = seeds.into_iter().map(signing_key).collect();
        let root_id = issuer_id(&keys[0]);
        let currency_id = Hash::from_bytes([currency_seed; 32]);

        let mut rotations = Vec::new();
        let mut prev_event: Option<Hash> = None;

        for (step, pair) in keys.windows(2).enumerate() {
            let from_gen = u64::try_from(step).unwrap_or(0);
            let author_key = &pair[0];
            let succ_key = &pair[1];
            let mut rot = IssuerRotation::unsigned(
                RotationMode::Routine,
                root_id,
                currency_id,
                from_gen,
                prev_event,
                issuer_id(succ_key),
                None,
            );
            prop_assert!(rot.prove_successor(succ_key).is_ok());
            prop_assert!(rot.verify_successor_proof());
            prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_ok());

            let event_id = Hash::digest([
                currency_seed,
                u8::try_from(step + 1).unwrap_or(0),
                0xA5,
            ]);
            rotations.push((issuer_id(author_key), event_id, rot));
            prev_event = Some(event_id);
        }

        let chain_fwd = fold_rotation_chain(&root_id, &currency_id, None, &rotations);
        let mut reversed = rotations.clone();
        reversed.reverse();
        let chain_rev = fold_rotation_chain(&root_id, &currency_id, None, &reversed);

        prop_assert_eq!(&chain_fwd, &chain_rev);
        prop_assert_eq!(&chain_fwd.status, &ChainStatus::Settled);
        let expected_gens = u64::try_from(keys.len().saturating_sub(1)).unwrap_or(0);
        prop_assert_eq!(chain_fwd.active_generation(), expected_gens);
        prop_assert_eq!(chain_fwd.active_key(), &issuer_id(&keys[keys.len() - 1]));
        prop_assert!(chain_fwd.is_active_key(&issuer_id(&keys[keys.len() - 1])));

        for (idx, k) in keys.iter().enumerate() {
            let g = u64::try_from(idx).unwrap_or(0);
            prop_assert_eq!(chain_fwd.key_for_generation(g), Some(&issuer_id(k)));
        }
    }

    #[test]
    fn competing_routine_rotations_conflict_and_recovery_resolves_fork(
        root_seed in 1u8..50u8,
        succ_a_seed in 51u8..100u8,
        succ_b_seed in 101u8..150u8,
        rec_key_seed in 151u8..200u8,
        rec_succ_seed in 201u8..250u8,
    ) {
        let root_key = signing_key(root_seed);
        let succ_a = signing_key(succ_a_seed);
        let succ_b = signing_key(succ_b_seed);
        let rec_key = signing_key(rec_key_seed);
        let rec_succ = signing_key(rec_succ_seed);

        let root_id = issuer_id(&root_key);
        let rec_id = issuer_id(&rec_key);
        let commitment = recovery_commitment(&rec_id);
        let currency_id = Hash::from_bytes([root_seed ^ rec_key_seed; 32]);

        let mut rot_a = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&succ_a),
            None,
        );
        prop_assert!(rot_a.prove_successor(&succ_a).is_ok());

        let mut rot_b = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&succ_b),
            None,
        );
        prop_assert!(rot_b.prove_successor(&succ_b).is_ok());

        let ev_a = Hash::from_bytes([1u8; 32]);
        let ev_b = Hash::from_bytes([2u8; 32]);
        let forked = vec![(root_id, ev_a, rot_a), (root_id, ev_b, rot_b)];

        let conflicted = fold_rotation_chain(&root_id, &currency_id, Some(&commitment), &forked);
        prop_assert_eq!(conflicted.active_generation(), 0);
        let is_conflicted = matches!(
            conflicted.status,
            ChainStatus::Conflicted { generation: 1, ref candidates } if candidates.len() == 2
        );
        prop_assert!(is_conflicted);

        // Add a single valid CompromiseRecovery from the committed recovery key.
        let mut recovery = IssuerRotation::unsigned(
            RotationMode::CompromiseRecovery,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&rec_succ),
            Some(Hash::from_bytes([9u8; 32])),
        );
        prop_assert!(recovery.prove_successor(&rec_succ).is_ok());
        let ev_rec = Hash::from_bytes([3u8; 32]);

        let mut resolved_inputs = forked;
        resolved_inputs.push((rec_id, ev_rec, recovery));
        let resolved =
            fold_rotation_chain(&root_id, &currency_id, Some(&commitment), &resolved_inputs);
        prop_assert_eq!(&resolved.status, &ChainStatus::Settled);
        prop_assert_eq!(resolved.active_generation(), 1);
        prop_assert_eq!(resolved.active_key(), &issuer_id(&rec_succ));
        prop_assert_eq!(resolved.recoveries.len(), 1);
        prop_assert_eq!(resolved.voided_transitions.len(), 2);
    }

    #[test]
    fn boundary_generation_overflow_and_references_rotation_hold(
        root_seed in 1u8..120u8,
        succ_seed in 121u8..250u8,
        after_tags in prop::collection::vec(1u8..20u8, 0..8),
        needle_tag in 1u8..20u8,
    ) {
        let root_key = signing_key(root_seed);
        let succ_key = signing_key(succ_seed);
        let mut overflow_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&root_key),
            Hash::from_bytes([7u8; 32]),
            u64::MAX,
            Some(Hash::from_bytes([8u8; 32])),
            issuer_id(&succ_key),
            None,
        );
        prop_assert!(overflow_rot.prove_successor(&succ_key).is_ok());
        // to_generation saturates to u64::MAX == from_generation, so check_rotation must refuse.
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &overflow_rot).is_err());

        // Wrong kind must always fail check_rotation.
        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        prop_assert!(!is_rotation_kind("document.put"));
        prop_assert!(check_rotation("document.put", &overflow_rot).is_err());

        let after: Vec<Hash> = after_tags
            .iter()
            .copied()
            .map(|t| Hash::from_bytes([t; 32]))
            .collect();
        let needle = Hash::from_bytes([needle_tag; 32]);
        prop_assert_eq!(
            references_rotation(&after, &needle),
            after_tags.contains(&needle_tag)
        );
    }
}
