//! Phase 16 Part 3 cross-module property-based integration tests for
//! `sidecar_migration`, `sidecar_snapshot`, `migration_record`, and
//! `blob_migration` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::blob_migration::{
    BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState,
};
use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, SourceReference, digest_hex,
};
use id_store::sidecar_migration::{LegacySourceView, legacy_source_digest};
use id_store::sidecar_snapshot::{
    RECORD_VERSION, decode_view, encode_view, snapshot_file_name,
};
use proptest::prelude::*;

const ALL_STATES: [MigrationState; 5] = [
    MigrationState::Planned,
    MigrationState::Staged,
    MigrationState::Committed,
    MigrationState::SourceUnpinned,
    MigrationState::Aborted,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_blob_migration_state_tag_roundtrip_and_error_formatting(
        idx in 0usize..5usize,
        unknown in "[A-Za-z0-9_-]{0,32}".prop_filter("not a wire tag", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
        detail in "[ -~]{1,48}",
    ) {
        let state = ALL_STATES[idx];
        let tag = state.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);
        prop_assert_eq!(MigrationState::from_str_tag(&tag.to_ascii_uppercase()), None);
        prop_assert!(MAX_ABORT_REASON_BYTES > 0);

        let storage_err = BlobMigrationStoreError::Storage(detail.clone());
        prop_assert!(storage_err.to_string().contains(&detail));
        let corrupt_err = BlobMigrationStoreError::CorruptRecord { detail: detail.clone() };
        prop_assert!(corrupt_err.to_string().contains(&detail));
    }

    #[test]
    fn prop_sidecar_snapshot_view_codec_and_file_name_determinism(
        key in "[a-z][a-z0-9_]{0,16}",
        val in "[a-zA-Z0-9 _.-]{0,40}",
        seed in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(RECORD_VERSION, 1);

        let mut view = BTreeMap::new();
        view.insert(key.clone(), Value::Text(val.clone()));
        let encoded = encode_view(&view).unwrap();
        let decoded = decode_view(&encoded).unwrap();
        prop_assert_eq!(decoded, view);

        let cid = ContentId::new(HashProfile::RawBlake3_256, seed);
        let name_a = snapshot_file_name(&cid);
        let name_b = snapshot_file_name(&cid);
        prop_assert_eq!(&name_a, &name_b);
        prop_assert!(!name_a.is_empty());
    }

    #[test]
    fn prop_legacy_source_double_read_and_digest_invariants(
        bytes_a in proptest::collection::vec(any::<u8>(), 1..=128),
        bytes_b in proptest::collection::vec(any::<u8>(), 1..=128),
    ) {
        let d_a = legacy_source_digest(&bytes_a);
        let d_a2 = legacy_source_digest(&bytes_a);
        prop_assert_eq!(d_a, d_a2);

        let ok_view = LegacySourceView::from_double_read(bytes_a.clone(), bytes_a.clone());
        prop_assert!(ok_view.is_ok());

        if bytes_a != bytes_b {
            prop_assert!(LegacySourceView::from_double_read(bytes_a, bytes_b).is_err());
        }
    }

    #[test]
    fn prop_migration_record_digest_and_reader_view_gating(
        src_bytes in proptest::collection::vec(any::<u8>(), 1..=96),
        res_bytes in proptest::collection::vec(any::<u8>(), 1..=96),
        tamper_byte in any::<u8>(),
        source_uri in "file:///[a-z0-9/_-]{1,24}",
    ) {
        let orig_hex = digest_hex(&src_bytes);
        let src_ref = SourceReference::new(source_uri.clone(), orig_hex.clone());
        prop_assert_eq!(src_ref.reader_view(true), Some(source_uri.as_str()));
        prop_assert_eq!(src_ref.reader_view(false), None);

        let rec = MigrationRecord::new(src_ref, &res_bytes).unwrap();
        prop_assert!(rec.validate(&src_bytes, &res_bytes).is_ok());
        prop_assert!(rec.traces_result(&res_bytes));

        let mut tampered = res_bytes.clone();
        tampered[0] = tampered[0].wrapping_add(tamper_byte.max(1));
        if tampered != res_bytes {
            prop_assert!(matches!(
                rec.validate(&src_bytes, &tampered),
                Err(MigrationRecordError::DigestMismatch { .. })
            ));
        }
    }
}
