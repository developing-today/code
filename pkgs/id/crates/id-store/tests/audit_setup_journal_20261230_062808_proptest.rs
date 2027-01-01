//! Property-based audit tests for `id_store::setup_journal`.
//!
//! Covers:
//! - `DirGenesisPublisher::record_path` hex naming, extension, and injectivity
//! - Durable `publish` / `published` round-trip, atomic temp-file cleanup, and
//!   idempotent re-publication
//! - Conflict refusal when a second distinct genesis is published for an
//!   existing identity
//! - Pre-write verification refusing invalid signatures without creating the
//!   directory or record file
//! - Damaged (truncated), tampered-signature, and cross-identity records
//!   returning `Err` rather than `Ok(None)`
//! - Multi-identity coexistence inside one directory
//!
//! Refs #20411, #5884, #4405.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;

const BASE_DAY_SECS: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn build_genesis(
    key_seed: u8,
    code_salt: u8,
    variant: CustodyVariant,
    day_offset: u64,
) -> Option<GenesisArtefacts> {
    let key = SigningKey::from_bytes(&[key_seed; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [code_salt ^ slot.index(); 13]);
    let ts = BASE_DAY_SECS.saturating_add(day_offset.saturating_mul(86_400));
    GenesisArtefacts::sign(&key, variant, &codes, AdvisoryDay::containing(ts)).ok()
}

fn identity_of(artefacts: &GenesisArtefacts) -> [u8; 32] {
    artefacts.setup.statement.identity
}

fn arb_variant() -> impl Strategy<Value = CustodyVariant> {
    prop_oneof![Just(CustodyVariant::B), Just(CustodyVariant::C)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_record_path_format_and_injectivity(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        let root = PathBuf::from("journal-root");
        let publisher = DirGenesisPublisher::new(&root);
        prop_assert_eq!(publisher.dir(), root.as_path());

        let path_a = publisher.record_path(&id_a);
        let path_b = publisher.record_path(&id_b);
        prop_assert_ne!(&path_a, &path_b);
        prop_assert_eq!(path_a.parent(), Some(root.as_path()));
        prop_assert_eq!(
            path_a.extension().and_then(|s| s.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        let expected_stem_a = hex::encode(id_a);
        prop_assert_eq!(
            path_a.file_stem().and_then(|s| s.to_str()),
            Some(expected_stem_a.as_str())
        );
    }

    #[test]
    fn prop_publish_roundtrip_and_idempotence(
        key_seed in any::<u8>(),
        code_salt in any::<u8>(),
        variant in arb_variant(),
        day_offset in 0u64..365u64,
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must succeed");
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path().join("genesis"));
        let Some(artefacts) = build_genesis(key_seed, code_salt, variant, day_offset) else {
            prop_assert!(false, "genesis must sign");
            return Ok(());
        };
        let id = identity_of(&artefacts);

        prop_assert_eq!(publisher.published(&id), Ok(None));
        prop_assert_eq!(publisher.publish(&artefacts), Ok(()));
        prop_assert_eq!(publisher.published(&id), Ok(Some(artefacts.clone())));

        // Exact canonical bytes on disk and zero leftover temp files.
        let path = publisher.record_path(&id);
        let disk_bytes = std::fs::read(&path);
        let encoded = artefacts.to_record_bytes();
        prop_assert!(disk_bytes.is_ok());
        prop_assert!(encoded.is_ok());
        if let (Ok(on_disk), Ok(expected)) = (disk_bytes, encoded) {
            prop_assert_eq!(on_disk, expected);
        }
        let dir_count = std::fs::read_dir(publisher.dir()).map(Iterator::count);
        prop_assert_eq!(dir_count.ok(), Some(1));

        // Re-publishing identical artefacts is idempotent.
        prop_assert_eq!(publisher.publish(&artefacts), Ok(()));
        let dir_count_after = std::fs::read_dir(publisher.dir()).map(Iterator::count);
        prop_assert_eq!(dir_count_after.ok(), Some(1));
    }

    #[test]
    fn prop_conflicting_genesis_refused_and_original_preserved(
        key_seed in any::<u8>(),
        salt_a in any::<u8>(),
        salt_b in any::<u8>(),
    ) {
        prop_assume!(salt_a != salt_b);
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must succeed");
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path());
        let Some(first) = build_genesis(key_seed, salt_a, CustodyVariant::B, 0) else {
            prop_assert!(false, "first genesis must sign");
            return Ok(());
        };
        let Some(second) = build_genesis(key_seed, salt_b, CustodyVariant::C, 0) else {
            prop_assert!(false, "second genesis must sign");
            return Ok(());
        };
        let id = identity_of(&first);

        prop_assert_eq!(publisher.publish(&first), Ok(()));
        let err = publisher.publish(&second);
        prop_assert!(err.is_err());
        if let Err(publish_err) = err {
            prop_assert!(publish_err.0.contains("already has a different genesis"));
        }
        prop_assert_eq!(publisher.published(&id), Ok(Some(first)));
    }

    #[test]
    fn prop_invalid_signature_never_creates_dir_or_file(
        key_seed in any::<u8>(),
        byte_idx in 0usize..64usize,
        flip_recovery_sig in any::<bool>(),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must succeed");
            return Ok(());
        };
        let target_dir = tmp.path().join("never-created");
        let mut publisher = DirGenesisPublisher::new(&target_dir);
        let Some(mut artefacts) = build_genesis(key_seed, key_seed.wrapping_add(1), CustodyVariant::B, 0) else {
            prop_assert!(false, "genesis must sign");
            return Ok(());
        };

        if flip_recovery_sig {
            if let Some(slot) = artefacts.recovery_set.signature.get_mut(byte_idx) {
                *slot ^= 0x01;
            }
        } else if let Some(slot) = artefacts.setup.signature.get_mut(byte_idx) {
            *slot ^= 0x01;
        }

        let res = publisher.publish(&artefacts);
        prop_assert!(res.is_err());
        if let Err(err) = res {
            prop_assert!(err.0.contains("invalid genesis"));
        }
        prop_assert!(!target_dir.exists());
    }

    #[test]
    fn prop_damaged_tampered_or_swapped_record_is_error_not_none(
        seed_a in any::<u8>(),
        seed_b in any::<u8>(),
        trunc_frac in 0usize..10usize,
    ) {
        prop_assume!(seed_a != seed_b);
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must succeed");
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path());
        let Some(art_a) = build_genesis(seed_a, seed_a, CustodyVariant::B, 0) else {
            prop_assert!(false, "art_a must sign");
            return Ok(());
        };
        let Some(art_b) = build_genesis(seed_b, seed_b, CustodyVariant::B, 0) else {
            prop_assert!(false, "art_b must sign");
            return Ok(());
        };
        let id_a = identity_of(&art_a);
        prop_assert_eq!(publisher.publish(&art_a), Ok(()));
        let path = publisher.record_path(&id_a);

        // 1. Truncated record -> "damaged" error, never Ok(None).
        let Ok(raw_bytes) = std::fs::read(&path) else {
            prop_assert!(false, "record must exist on disk");
            return Ok(());
        };
        let cut = if raw_bytes.is_empty() {
            0
        } else {
            (raw_bytes.len().saturating_sub(1) * trunc_frac) / 10
        };
        prop_assert!(std::fs::write(&path, &raw_bytes[..cut]).is_ok());
        let trunc_res = publisher.published(&id_a);
        prop_assert!(trunc_res.is_err());
        if let Err(err) = trunc_res {
            prop_assert!(err.0.contains("damaged"));
        }

        // 2. Well-formed record with tampered signature -> "fails verification".
        let mut tampered = art_a.clone();
        tampered.recovery_set.signature[0] ^= 0x80;
        let Ok(tampered_bytes) = tampered.to_record_bytes() else {
            prop_assert!(false, "tampered record must encode");
            return Ok(());
        };
        prop_assert!(std::fs::write(&path, tampered_bytes).is_ok());
        let tamper_res = publisher.published(&id_a);
        prop_assert!(tamper_res.is_err());
        if let Err(err) = tamper_res {
            prop_assert!(err.0.contains("fails verification"));
        }

        // 3. Valid record for another identity under id_a's path -> "another identity".
        let Ok(other_bytes) = art_b.to_record_bytes() else {
            prop_assert!(false, "art_b must encode");
            return Ok(());
        };
        prop_assert!(std::fs::write(&path, other_bytes).is_ok());
        let swap_res = publisher.published(&id_a);
        prop_assert!(swap_res.is_err());
        if let Err(err) = swap_res {
            prop_assert!(err.0.contains("another identity"));
        }
    }

    #[test]
    fn prop_multiple_distinct_identities_coexist_independently(
        seeds in prop::collection::btree_set(any::<u8>(), 2..=5),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must succeed");
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path());
        let mut published_items = Vec::with_capacity(seeds.len());
        let mut seen_ids = BTreeSet::new();

        for seed in seeds {
            let Some(art) = build_genesis(seed, seed, CustodyVariant::B, u64::from(seed)) else {
                prop_assert!(false, "genesis must sign");
                return Ok(());
            };
            let id = identity_of(&art);
            prop_assert!(seen_ids.insert(id));
            prop_assert_eq!(publisher.publish(&art), Ok(()));
            published_items.push((id, art));
        }

        let dir_count = std::fs::read_dir(publisher.dir()).map(Iterator::count);
        prop_assert_eq!(dir_count.ok(), Some(published_items.len()));
        for (id, expected) in published_items {
            prop_assert_eq!(publisher.published(&id), Ok(Some(expected)));
        }
    }
}
