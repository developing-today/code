//! Cross-module property-based integration tests spanning `setup_custody`,
//! `setup_journal`, and `issuer_rotation` in `id-store`.
//!
//! Covers end-to-end invariants across device-local key custody, durable
//! genesis publication, and issuer key rotation / compromise recovery:
//! 1. `FileKeyCustody` create / load / no-overwrite / `0o600` mode /
//!    idempotent destroy invariants (Unix).
//! 2. `FileKeyCustody::load` rejection of non-32-byte files and automatic
//!    permission tightening on permissive modes (Unix).
//! 3. `DirGenesisPublisher` publish/read roundtrip, idempotent republish,
//!    distinct-genesis conflict refusal, and fail-closed corruption detection.
//! 4. End-to-end bridge: `FileKeyCustody` + `DirGenesisPublisher` genesis
//!    identity -> multi-generation `IssuerRotation` chain with permutation-
//!    and duplicate-invariant `fold_rotation_chain`.
//! 5. Competing routine rotations produce `ChainStatus::Conflicted`, and a
//!    precommitted `RotationMode::CompromiseRecovery` transition settles the
//!    chain while recording rival transitions in `voided_transitions`.
//! 6. `check_rotation` kind-mismatch rejection and `sign_rotation`
//!    self-successor refusal (`RotationError::RoutineSuccessorIsAuthor`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::issuer_rotation::{
    ChainStatus, ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, SignError,
    author_id, check_rotation, fold_rotation_chain, issuer_id, recovery_commitment, sign_rotation,
};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};

#[cfg(unix)]
use id_core::setup_ceremony::KeyCustody;
#[cfg(unix)]
use id_store::setup_custody::FileKeyCustody;

const BASE_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn hash_from_seed(seed: u64) -> Hash {
    Hash::digest(seed.to_le_bytes())
}

fn key_from_u64(seed: u64) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&seed.to_le_bytes());
    bytes[8..16].copy_from_slice(&(!seed).to_le_bytes());
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(key: &SigningKey, day_offset_days: u64, entropy_salt: u8) -> GenesisArtefacts {
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        [entropy_salt ^ slot.index(); 13]
    });
    let ts = BASE_DAY + day_offset_days * 86_400;
    GenesisArtefacts::sign(key, CustodyVariant::B, &codes, AdvisoryDay::containing(ts)).unwrap()
}

fn apply_permutation<T: Clone>(items: &[T], keys: &[u64]) -> Vec<T> {
    let mut indexed: Vec<(u64, usize, T)> = items
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, item)| (keys.get(i).copied().unwrap_or(i as u64), i, item))
        .collect();
    indexed.sort_by_key(|(k, i, _)| (*k, *i));
    indexed.into_iter().map(|(_, _, item)| item).collect()
}

/// Current production rotation API takes `p2panda_core::SigningKey`; the custody/genesis
/// APIs in these tests take the ed25519-dalek key. Same secret bytes, converted here.
fn panda(key: &SigningKey) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&key.to_bytes())
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `FileKeyCustody` creates owner-only (`0o600`) key files, never
    /// overwrites an existing key, roundtrips the exact `SigningKey` and
    /// `issuer_id`, and supports idempotent `destroy`.
    #[test]
    fn custody_create_load_no_overwrite_and_idempotent_destroy(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        use std::os::unix::fs::PermissionsExt as _;

        prop_assume!(seed_a != seed_b);
        let dir = tempfile::tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("native.key"));

        prop_assert!(custody.load().unwrap().is_none(), "assertion failed");

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        custody.create(&key_a).unwrap();

        let mode = std::fs::metadata(custody.path()).unwrap().permissions().mode() & 0o777;
        prop_assert_eq!(mode, 0o600);

        let loaded = custody.load().unwrap().expect("key must exist");
        prop_assert_eq!(loaded.to_bytes(), key_a.to_bytes());
        prop_assert_eq!(issuer_id(&panda(&loaded)), issuer_id(&panda(&key_a)));

        // Second create must fail and preserve key_a.
        prop_assert!(custody.create(&key_b).is_err(), "assertion failed");
        let still_a = custody.load().unwrap().expect("key_a preserved");
        prop_assert_eq!(still_a.to_bytes(), key_a.to_bytes());

        // Destroy is idempotent.
        custody.destroy().unwrap();
        custody.destroy().unwrap();
        prop_assert!(custody.load().unwrap().is_none(), "assertion failed");
    }

    /// `FileKeyCustody::load` rejects any file whose length is not 32 bytes
    /// and tightens permissive Unix modes on valid 32-byte key files to `0o600`.
    #[test]
    fn custody_load_rejects_wrong_length_and_tightens_permissive_mode(
        bad_bytes in prop::collection::vec(any::<u8>(), 0..=64).prop_filter("len != 32", |v| v.len() != 32),
        valid_seed in any::<[u8; 32]>(),
        mode_idx in 0usize..3,
    ) {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let bad_path = dir.path().join("bad.key");
        std::fs::write(&bad_path, &bad_bytes).unwrap();
        let bad_custody = FileKeyCustody::new(&bad_path);
        prop_assert!(bad_custody.load().is_err(), "assertion failed");

        let perm_modes = [0o644u32, 0o660u32, 0o666u32];
        let valid_path = dir.path().join("permissive.key");
        std::fs::write(&valid_path, valid_seed).unwrap();
        std::fs::set_permissions(&valid_path, std::fs::Permissions::from_mode(perm_modes[mode_idx])).unwrap();

        let good_custody = FileKeyCustody::new(&valid_path);
        let loaded = good_custody.load().unwrap().expect("key loaded");
        prop_assert_eq!(loaded.to_bytes(), valid_seed);
        let tightened = std::fs::metadata(&valid_path).unwrap().permissions().mode() & 0o777;
        prop_assert_eq!(tightened, 0o600);
    }

    /// End-to-end bridge across `FileKeyCustody`, `DirGenesisPublisher`, and
    /// `issuer_rotation::fold_rotation_chain`: a key created in custody and
    /// published as a genesis record anchors a multi-generation routine
    /// rotation chain that folds identically under any delivery permutation.
    #[test]
    fn custody_genesis_to_issuer_rotation_chain_permutation_invariance(
        base_seed in 1u64..10_000,
        steps in 1usize..=4,
        perm_keys in prop::collection::vec(any::<u64>(), 4..=8),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut custody = FileKeyCustody::new(dir.path().join("issuer.key"));
        let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));

        let gen0_key = key_from_u64(base_seed);
        custody.create(&gen0_key).unwrap();
        let artefacts = make_genesis(&gen0_key, 0, (base_seed & 0xff) as u8);
        publisher.publish(&artefacts).unwrap();

        let loaded_key = custody.load().unwrap().expect("gen0 key in custody");
        let root_id = issuer_id(&panda(&loaded_key));
        prop_assert_eq!(root_id, artefacts.setup.statement.identity);
        let published = publisher.published(&root_id).unwrap().expect("published genesis");
        prop_assert_eq!(published, artefacts);

        let currency_id = hash_from_seed(base_seed + 90_000);
        let mut gen_keys = vec![loaded_key];
        let mut rotations = Vec::new();
        let mut prev_event: Option<Hash> = None;

        for g in 0..steps {
            let next_key = key_from_u64(base_seed + 100 + g as u64);
            let mut rot = IssuerRotation::unsigned(
                RotationMode::Routine,
                root_id,
                currency_id,
                g as u64,
                prev_event,
                issuer_id(&panda(&next_key)),
                None,
            );
            rot.prove_successor(&panda(&next_key)).unwrap();
            prop_assert!(rot.verify_successor_proof(), "assertion failed");
            prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_ok(), "assertion failed");

            let ev_id = hash_from_seed(base_seed + 1_000 + g as u64);
            let author = issuer_id(&panda(&gen_keys[g]));
            rotations.push((author, ev_id, rot));
            prev_event = Some(ev_id);
            gen_keys.push(next_key);
        }

        let chain_a = fold_rotation_chain(&root_id, &currency_id, None, &rotations);
        let mut shuffled = apply_permutation(&rotations, &perm_keys);
        shuffled.push(rotations[0].clone());
        let chain_b = fold_rotation_chain(&root_id, &currency_id, None, &shuffled);

        prop_assert_eq!(&chain_a, &chain_b);
        prop_assert_eq!(chain_a.status, ChainStatus::Settled);
        prop_assert_eq!(chain_a.active_generation(), steps as u64);
        prop_assert_eq!(*chain_a.active_key(), issuer_id(gen_keys.last().unwrap()));
        for (g, k) in gen_keys.iter().enumerate() {
            prop_assert_eq!(chain_a.key_for_generation(g as u64), Some(&issuer_id(k)));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `DirGenesisPublisher` persists verified genesis records idempotently,
    /// refuses a conflicting genesis for the same identity, and fails closed
    /// on any single-byte corruption of the stored record.
    #[test]
    fn dir_genesis_publisher_idempotent_conflict_and_damage_fail_closed(
        seed in 1u64..10_000,
        day_offset in 0u64..30,
        flip_idx in 0usize..4_096,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("records"));
        let key = key_from_u64(seed);
        let id = issuer_id(&panda(&key));

        let g1 = make_genesis(&key, day_offset, (seed & 0xff) as u8);
        let g2 = make_genesis(&key, day_offset + 1, (seed & 0xff) as u8);

        prop_assert!(publisher.published(&id).unwrap().is_none(), "assertion failed");
        publisher.publish(&g1).unwrap();
        // Idempotent republish.
        publisher.publish(&g1).unwrap();
        prop_assert_eq!(publisher.published(&id).unwrap(), Some(g1));

        let path = publisher.record_path(&id);
        prop_assert_eq!(
            path.extension().and_then(|e| e.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        // Zero leftover temporary files.
        prop_assert_eq!(std::fs::read_dir(publisher.dir()).unwrap().count(), 1);

        // Conflicting genesis for the same identity is refused.
        prop_assert!(publisher.publish(&g2).is_err(), "assertion failed");

        // Single-byte corruption must fail closed (Err, never Ok(None)).
        let mut raw = std::fs::read(&path).unwrap();
        let idx = flip_idx % raw.len();
        raw[idx] ^= 0x01;
        std::fs::write(&path, raw).unwrap();
        prop_assert!(publisher.published(&id).is_err(), "assertion failed");
    }

    /// Competing routine rotations from the same predecessor yield
    /// `ChainStatus::Conflicted`, and a precommitted `CompromiseRecovery`
    /// transition resolves the fork and voids both competing branches.
    #[test]
    fn issuer_rotation_fork_conflict_and_compromise_recovery_resolution(
        base_seed in 1u64..10_000,
        perm_keys in prop::collection::vec(any::<u64>(), 4..=8),
    ) {
        let gen0_key = key_from_u64(base_seed);
        let rec_key = key_from_u64(base_seed + 1);
        let fork_a_key = key_from_u64(base_seed + 2);
        let fork_b_key = key_from_u64(base_seed + 3);
        let rec_succ_key = key_from_u64(base_seed + 4);

        let root_id = issuer_id(&panda(&gen0_key));
        let rec_id = issuer_id(&panda(&rec_key));
        let rec_commit = recovery_commitment(&rec_id);
        let currency_id = hash_from_seed(base_seed + 50_000);

        let mut rot_a = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&panda(&fork_a_key)),
            None,
        );
        rot_a.prove_successor(&panda(&fork_a_key)).unwrap();
        let ev_a = hash_from_seed(base_seed + 201);

        let mut rot_b = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&panda(&fork_b_key)),
            None,
        );
        rot_b.prove_successor(&panda(&fork_b_key)).unwrap();
        let ev_b = hash_from_seed(base_seed + 202);

        let forked = vec![(root_id, ev_a, rot_a.clone()), (root_id, ev_b, rot_b.clone())];
        let conflicted = fold_rotation_chain(&root_id, &currency_id, Some(&rec_commit), &forked);
        prop_assert_eq!(conflicted.active_generation(), 0);
        match conflicted.status {
            ChainStatus::Conflicted {
                generation,
                candidates,
            } => {
                prop_assert_eq!(generation, 1);
                prop_assert_eq!(candidates.len(), 2);
                prop_assert!(candidates.contains(&ev_a), "assertion failed");
                prop_assert!(candidates.contains(&ev_b), "assertion failed");
            }
            ChainStatus::Settled => prop_assert!(false, "expected Conflicted status"),
        }

        let mut rot_rec = IssuerRotation::unsigned(
            RotationMode::CompromiseRecovery,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&panda(&rec_succ_key)),
            Some(ev_a),
        );
        rot_rec.prove_successor(&panda(&rec_succ_key)).unwrap();
        let ev_rec = hash_from_seed(base_seed + 203);

        let mut all = forked;
        all.push((rec_id, ev_rec, rot_rec));
        let shuffled = apply_permutation(&all, &perm_keys);

        let resolved = fold_rotation_chain(&root_id, &currency_id, Some(&rec_commit), &shuffled);
        prop_assert_eq!(resolved.status, ChainStatus::Settled);
        prop_assert_eq!(resolved.active_generation(), 1);
        prop_assert_eq!(*resolved.active_key(), issuer_id(&panda(&rec_succ_key)));
        prop_assert_eq!(resolved.recoveries.len(), 1);
        prop_assert_eq!(resolved.recoveries[0].event_id, ev_rec);
        prop_assert!(resolved.voided_transitions.contains(&ev_a), "assertion failed");
        prop_assert!(resolved.voided_transitions.contains(&ev_b), "assertion failed");
    }

    /// `check_rotation` rejects mismatched kinds, and `sign_rotation` refuses
    /// a routine rotation whose successor equals the authoring key while
    /// signing valid transitions cleanly.
    #[test]
    fn issuer_rotation_check_and_sign_rejects_self_successor_and_bad_kind(
        base_seed in 1u64..10_000,
        bad_kind in "[a-z]{3,10}\\.[a-z]{3,10}\\.v9",
    ) {
        let gen0_key = key_from_u64(base_seed);
        let succ_key = key_from_u64(base_seed + 1);
        let root_id = issuer_id(&panda(&gen0_key));
        let currency_id = hash_from_seed(base_seed + 70_000);

        let mut self_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            root_id,
            None,
        );
        self_rot.prove_successor(&panda(&gen0_key)).unwrap();
        prop_assert!(matches!(
            sign_rotation(&panda(&gen0_key), 0, None, &self_rot, Vec::new()),
            Err(SignError::Rotation(RotationError::RoutineSuccessorIsAuthor))
        ), "assertion failed");

        let mut good_rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            root_id,
            currency_id,
            0,
            None,
            issuer_id(&panda(&succ_key)),
            None,
        );
        good_rot.prove_successor(&panda(&succ_key)).unwrap();
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &good_rot).is_ok(), "assertion failed");
        prop_assert!(check_rotation(&bad_kind, &good_rot).is_err(), "assertion failed");

        let event = sign_rotation(&panda(&gen0_key), 0, None, &good_rot, Vec::new()).unwrap();
        prop_assert_eq!(author_id(&event), root_id);
    }
}
