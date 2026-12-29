//! Property-based tests for `id_store::setup_journal` (audit run 224636).

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;

const BASE_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn make_genesis(
    seed: u8,
    variant: CustodyVariant,
    day_offset: u64,
) -> Result<GenesisArtefacts, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13]);
    let ts = BASE_DAY.saturating_add(day_offset.saturating_mul(86_400));
    GenesisArtefacts::sign(&key, variant, &codes, AdvisoryDay::containing(ts))
        .map_err(|e| TestCaseError::fail(format!("GenesisArtefacts::sign failed: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_publish_roundtrip_idempotence_and_record_path(
        seed in 1u8..=250u8,
        day_offset in 0u64..=30u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let mut publisher = DirGenesisPublisher::new(dir.path().join("journal"));
        let artefacts = make_genesis(seed, CustodyVariant::B, day_offset)?;
        let id = artefacts.setup.statement.identity;

        let path = publisher.record_path(&id);
        let expected_name = format!("{}.{GENESIS_RECORD_EXTENSION}", hex::encode(id));
        prop_assert_eq!(
            path.file_name().and_then(|s| s.to_str()),
            Some(expected_name.as_str())
        );

        let Ok(before) = publisher.published(&id) else {
            return Err(TestCaseError::fail("published before publish errored"));
        };
        prop_assert!(before.is_none());

        if let Err(e) = publisher.publish(&artefacts) {
            return Err(TestCaseError::fail(format!("first publish failed: {e}")));
        }
        // Idempotent re-publish of identical record succeeds.
        if let Err(e) = publisher.publish(&artefacts) {
            return Err(TestCaseError::fail(format!("idempotent republish failed: {e}")));
        }

        let Ok(after) = publisher.published(&id) else {
            return Err(TestCaseError::fail("published after publish errored"));
        };
        prop_assert_eq!(after, Some(artefacts.clone()));

        let Ok(entries) = std::fs::read_dir(publisher.dir()) else {
            return Err(TestCaseError::fail("read_dir failed"));
        };
        prop_assert_eq!(entries.count(), 1);
    }

    #[test]
    fn prop_conflicting_genesis_for_same_identity_is_refused(
        seed in 1u8..=250u8,
        day_delta in 1u64..=10u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let first = make_genesis(seed, CustodyVariant::B, 0)?;
        let second = make_genesis(seed, CustodyVariant::B, day_delta)?;
        let id = first.setup.statement.identity;
        prop_assert_eq!(second.setup.statement.identity, id);

        if let Err(e) = publisher.publish(&first) {
            return Err(TestCaseError::fail(format!("first publish failed: {e}")));
        }
        // Different genesis for same identity must be refused.
        prop_assert!(publisher.publish(&second).is_err());

        // Original genesis remains intact.
        let Ok(stored) = publisher.published(&id) else {
            return Err(TestCaseError::fail("published after conflict errored"));
        };
        prop_assert_eq!(stored, Some(first));
    }

    #[test]
    fn prop_corrupted_or_mismatched_identity_record_is_error_not_none(
        seed_a in 1u8..=120u8,
        seed_b in 121u8..=240u8,
        corrupt_byte in 1u8..=255u8,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let artefacts_a = make_genesis(seed_a, CustodyVariant::B, 0)?;
        let artefacts_b = make_genesis(seed_b, CustodyVariant::B, 0)?;
        let id_a = artefacts_a.setup.statement.identity;

        if let Err(e) = publisher.publish(&artefacts_a) {
            return Err(TestCaseError::fail(format!("publish_a failed: {e}")));
        }

        // Flip a byte in the stored record -> published() must return Err, never Ok(None).
        let path_a = publisher.record_path(&id_a);
        let Ok(mut raw) = std::fs::read(&path_a) else {
            return Err(TestCaseError::fail("read path_a failed"));
        };
        if let Some(last) = raw.last_mut() {
            *last ^= corrupt_byte;
        }
        if std::fs::write(&path_a, &raw).is_err() {
            return Err(TestCaseError::fail("write corrupted path_a failed"));
        }
        prop_assert!(publisher.published(&id_a).is_err());

        // Valid genesis for identity B written at identity A's path -> Err (identity mismatch).
        let Ok(bytes_b) = artefacts_b.to_record_bytes() else {
            return Err(TestCaseError::fail("to_record_bytes failed"));
        };
        if std::fs::write(&path_a, &bytes_b).is_err() {
            return Err(TestCaseError::fail("write mismatched path_a failed"));
        }
        prop_assert!(publisher.published(&id_a).is_err());
    }
}
