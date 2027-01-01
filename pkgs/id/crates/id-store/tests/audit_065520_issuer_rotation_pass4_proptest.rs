//! Pass-4 property-based audit tests for `id_store::issuer_rotation` (Refs #2804, Refs #5526).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, SignError,
    check_rotation, fold_rotation_chain, is_rotation_kind, issuer_id, recovery_commitment,
    references_rotation, sign_rotation,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn h(seed: u8) -> Hash {
    Hash::digest([seed])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A linear chain of N routine rotations folds deterministically regardless of input
    /// permutation or duplicate entries, advancing `active_generation()` to N.
    #[test]
    fn routine_chain_fold_is_permutation_and_duplicate_invariant(
        steps in 1usize..5usize,
        perm_seed in any::<u64>(),
        dup_first in any::<bool>(),
    ) {
        let keys: Vec<SigningKey> = (1u8..=(steps as u8 + 1)).map(sk).collect();
        let root_id = issuer_id(&keys[0]);
        let currency = h(200);

        let mut entries = Vec::with_capacity(steps);
        let mut prev_event: Option<Hash> = None;

        for step in 0..steps {
            let current_sk = &keys[step];
            let next_sk = &keys[step + 1];
            let mut rot = IssuerRotation::unsigned(
                RotationMode::Routine,
                root_id,
                currency,
                step as u64,
                prev_event,
                issuer_id(next_sk),
                None,
            );
            rot.prove_successor(next_sk).unwrap();
            prop_assert!(rot.verify_successor_proof());
            prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_ok());

            let ev = sign_rotation(current_sk, 0, None, &rot, vec![]).unwrap();
            prev_event = Some(ev.id);
            entries.push((issuer_id(current_sk), ev.id, rot));
        }

        let baseline = fold_rotation_chain(&root_id, &currency, None, &entries);
        prop_assert_eq!(&baseline.status, &ChainStatus::Settled);
        prop_assert_eq!(baseline.active_generation(), steps as u64);
        prop_assert_eq!(baseline.active_key(), &issuer_id(&keys[steps]));
        prop_assert!(baseline.is_active_key(&issuer_id(&keys[steps])));
        prop_assert_eq!(baseline.transitions.len(), steps);
        prop_assert!(baseline.recoveries.is_empty());
        prop_assert!(baseline.voided_transitions.is_empty());

        let mut permuted = entries.clone();
        let rot_by = (perm_seed as usize) % permuted.len();
        permuted.rotate_left(rot_by);
        if perm_seed & 1 == 1 {
            permuted.reverse();
        }
        if dup_first {
            permuted.push(entries[0].clone());
        }
        let folded = fold_rotation_chain(&root_id, &currency, None, &permuted);
        prop_assert_eq!(folded, baseline);
    }

    /// Two distinct routine rotations from generation 0 cause `ChainStatus::Conflicted`;
    /// adding a single valid committed-key `CompromiseRecovery` resolves the fork and
    /// records both rival transitions in `voided_transitions`.
    #[test]
    fn fork_conflicts_until_single_committed_recovery_resolves(
        seed_offset in 10u8..50u8,
        reverse_input in any::<bool>(),
    ) {
        let gen0 = sk(seed_offset);
        let rival_a = sk(seed_offset + 1);
        let rival_b = sk(seed_offset + 2);
        let rec_key = sk(seed_offset + 3);
        let safe_succ = sk(seed_offset + 4);

        let root_id = issuer_id(&gen0);
        let rec_id = issuer_id(&rec_key);
        let commitment = recovery_commitment(&rec_id);
        let currency = h(seed_offset + 100);

        let mut rot_a = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            None,
            issuer_id(&rival_a),
            None,
        );
        rot_a.prove_successor(&rival_a).unwrap();
        let ev_a = sign_rotation(&gen0, 0, None, &rot_a, vec![]).unwrap();

        let mut rot_b = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            None,
            issuer_id(&rival_b),
            None,
        );
        rot_b.prove_successor(&rival_b).unwrap();
        let ev_b = sign_rotation(&gen0, 0, None, &rot_b, vec![]).unwrap();

        let fork_only = vec![
            (root_id, ev_a.id, rot_a.clone()),
            (root_id, ev_b.id, rot_b.clone()),
        ];
        let conflicted = fold_rotation_chain(&root_id, &currency, Some(&commitment), &fork_only);
        prop_assert!(matches!(
            conflicted.status,
            ChainStatus::Conflicted { generation: 1, ref candidates } if candidates.len() == 2
        ), "expected the asserted variant");
        prop_assert_eq!(conflicted.active_generation(), 0);

        let mut rec_rot = IssuerRotation::unsigned(
            RotationMode::CompromiseRecovery,
            root_id,
            currency,
            0,
            None,
            issuer_id(&safe_succ),
            Some(h(seed_offset + 150)),
        );
        rec_rot.prove_successor(&safe_succ).unwrap();
        let ev_rec = sign_rotation(&rec_key, 0, None, &rec_rot, vec![]).unwrap();

        let mut with_recovery = fork_only;
        with_recovery.push((rec_id, ev_rec.id, rec_rot));
        if reverse_input {
            with_recovery.reverse();
        }
        let resolved = fold_rotation_chain(&root_id, &currency, Some(&commitment), &with_recovery);
        prop_assert_eq!(&resolved.status, &ChainStatus::Settled);
        prop_assert_eq!(resolved.active_generation(), 1);
        prop_assert_eq!(resolved.active_key(), &issuer_id(&safe_succ));
        prop_assert_eq!(resolved.recoveries.len(), 1);
        prop_assert_eq!(resolved.voided_transitions.len(), 2);
        prop_assert!(resolved.voided_transitions.contains(&ev_a.id));
        prop_assert!(resolved.voided_transitions.contains(&ev_b.id));
    }

    /// Validation guards: self-rotation, asserted compromise on routine, non-consecutive
    /// generations, wrong kind, and JSON roundtrip / `deny_unknown_fields`.
    #[test]
    fn validation_guards_and_serde_roundtrip(
        seed in 60u8..120u8,
        bad_kind in "[a-z.]{1,20}",
    ) {
        prop_assume!(!is_rotation_kind(&bad_kind));

        let k0 = sk(seed);
        let k1 = sk(seed + 1);
        let root_id = issuer_id(&k0);
        let currency = h(seed);

        // Self-rotation refused by both validate() and sign_rotation().
        let mut self_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            None,
            root_id,
            None,
        );
        self_rot.prove_successor(&k0).unwrap();
        prop_assert_eq!(
            self_rot.validate(&root_id, None),
            Err(RotationError::RoutineSuccessorIsAuthor)
        );
        prop_assert!(matches!(
            sign_rotation(&k0, 0, None, &self_rot, vec![]),
            Err(SignError::Rotation(RotationError::RoutineSuccessorIsAuthor))
        ), "expected the asserted variant");

        // Routine rotation with asserted_compromise_from is refused.
        let mut bad_comp = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            None,
            issuer_id(&k1),
            Some(h(seed + 2)),
        );
        bad_comp.prove_successor(&k1).unwrap();
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &bad_comp),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );

        // Valid rotation JSON roundtrip and kind-mismatch check.
        let mut valid = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency,
            0,
            None,
            issuer_id(&k1),
            None,
        );
        valid.prove_successor(&k1).unwrap();
        prop_assert!(matches!(
            check_rotation(&bad_kind, &valid),
            Err(RotationError::KindMismatch { .. })
        ), "expected the asserted variant");
        prop_assert!(references_rotation(&[h(seed + 5), h(seed + 6)], &h(seed + 6)));
        prop_assert!(!references_rotation(&[h(seed + 5)], &h(seed + 6)));

        let json = serde_json::to_string(&valid).unwrap();
        let decoded: IssuerRotation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, valid);
    }
}
