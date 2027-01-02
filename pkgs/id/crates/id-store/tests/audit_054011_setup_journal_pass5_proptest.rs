//! Pass-5 property-based audit tests for `id_store::setup_journal`.
//!
//! Covers `DirGenesisPublisher` publish/read-back roundtrips, exact record-path
//! and extension invariants, idempotent re-publication of identical genesis
//! artefacts, conflict refusal without clobbering existing records, and
//! multi-identity directory isolation.

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;

fn build_genesis(seed: [u8; 32], day_secs: u64) -> Option<GenesisArtefacts> {
    let key = SigningKey::from_bytes(&seed);
    let identity = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed[0] ^ slot.index(); 13]);
    GenesisArtefacts::sign(
        &key,
        CustodyVariant::B,
        &codes,
        AdvisoryDay::containing(day_secs),
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn publish_roundtrip_idempotence_and_record_path_invariants(
        seed in any::<[u8; 32]>(),
        day_offset in 0u64..100u64,
        repeats in 2usize..5usize,
    ) {
        let day_secs = 1_796_601_600u64.saturating_add(day_offset.saturating_mul(86_400));
        let Some(artefacts) = build_genesis(seed, day_secs) else {
            return Ok(());
        };
        let identity = artefacts.setup.statement.identity;

        let Ok(tmp) = tempfile::tempdir() else {
            return Ok(());
        };
        let journal_dir = tmp.path().join("genesis_journal");
        let mut publisher = DirGenesisPublisher::new(&journal_dir);
        prop_assert_eq!(publisher.dir(), journal_dir.as_path());

        let before = publisher.published(&identity);
        prop_assert!(matches!(before, Ok(None)));

        for _ in 0..repeats {
            let res = publisher.publish(&artefacts);
            prop_assert!(res.is_ok(), "publish should succeed idempotently: {res:?}");
        }

        let after = publisher
            .published(&identity)
            .map_err(|err| TestCaseError::fail(format!("published failed: {err}")))?;
        prop_assert_eq!(after.as_ref(), Some(&artefacts));

        let path = publisher.record_path(&identity);
        prop_assert_eq!(
            path.extension().and_then(|ext| ext.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );

        let disk_bytes = std::fs::read(&path)
            .map_err(|err| TestCaseError::fail(format!("read record failed: {err}")))?;
        let expected_bytes = artefacts
            .to_record_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_record_bytes failed: {err}")))?;
        prop_assert_eq!(disk_bytes, expected_bytes);

        let entry_count = std::fs::read_dir(publisher.dir())
            .map(Iterator::count)
            .map_err(|err| TestCaseError::fail(format!("read_dir failed: {err}")))?;
        prop_assert_eq!(entry_count, 1);
    }

    #[test]
    fn conflicting_genesis_for_same_identity_is_refused_without_clobber(
        seed in any::<[u8; 32]>(),
        day_offset in 0u64..100u64,
    ) {
        let day1 = 1_796_601_600u64.saturating_add(day_offset.saturating_mul(86_400));
        let day2 = day1.saturating_add(86_400);
        let (Some(first), Some(second)) = (build_genesis(seed, day1), build_genesis(seed, day2))
        else {
            return Ok(());
        };
        prop_assert_ne!(&first, &second);
        let identity = first.setup.statement.identity;

        let Ok(tmp) = tempfile::tempdir() else {
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path());
        prop_assert!(publisher.publish(&first).is_ok());
        prop_assert!(publisher.publish(&second).is_err());

        // Original genesis record must remain intact.
        let stored = publisher
            .published(&identity)
            .map_err(|err| TestCaseError::fail(format!("published failed: {err}")))?;
        prop_assert_eq!(stored, Some(first));
    }

    #[test]
    fn distinct_identities_publish_independently_in_shared_directory(
        seeds in prop::collection::btree_set(1u8..=250u8, 2..5),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            return Ok(());
        };
        let mut publisher = DirGenesisPublisher::new(tmp.path());
        let mut published = Vec::new();
        for s in seeds {
            if let Some(artefacts) = build_genesis([s; 32], 1_796_601_600) {
                prop_assert!(publisher.publish(&artefacts).is_ok());
                published.push(artefacts);
            }
        }

        for artefacts in &published {
            let identity = artefacts.setup.statement.identity;
            let stored = publisher
                .published(&identity)
                .map_err(|err| TestCaseError::fail(format!("published failed: {err}")))?;
            prop_assert_eq!(stored.as_ref(), Some(artefacts));
        }

        let entry_count = std::fs::read_dir(publisher.dir())
            .map(Iterator::count)
            .map_err(|err| TestCaseError::fail(format!("read_dir failed: {err}")))?;
        prop_assert_eq!(entry_count, published.len());
    }
}
