#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for `id_store::vfs_manifest` (run 094907).
//!
//! Covers `EpochKey` text encoding/parsing and lexicographic fold-order
//! preservation, `path_segment` RFC 3986 encoding and injectivity, `Layout`
//! scope prefixes and object keys, and `ManifestCursor::epoch` precedence.

use id_store::vfs_manifest::{
    EpochKey, Layout, MANIFEST_FORMAT, MANIFEST_SUITE, ManifestCursor, ManifestError, RECORDS_DIR,
    RecordKind, SNAPSHOTS_DIR, path_segment,
};
use proptest::prelude::*;

fn arb_epoch_key() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(basis, seq)| EpochKey::tombstone(basis, seq)),
    ]
}

proptest! {
    #[test]
    fn prop_epoch_key_text_roundtrip_and_fold_order(
        a in arb_epoch_key(),
        b in arb_epoch_key(),
    ) {
        let ta = a.to_text();
        let tb = b.to_text();

        prop_assert_eq!(ta.len(), 43);
        prop_assert_eq!(tb.len(), 43);
        prop_assert_eq!(EpochKey::parse(&ta), Ok(a));
        prop_assert_eq!(EpochKey::parse(&tb), Ok(b));
        prop_assert_eq!(a.cmp(&b), ta.cmp(&tb));
    }

    #[test]
    fn prop_epoch_key_parse_rejects_nonzero_snapshot_sequence_and_bad_rank(
        generation in any::<u64>(),
        nonzero_seq in 1u64..=u64::MAX,
        bad_rank in 2u8..=9u8,
    ) {
        let bad_snap = format!("{generation:020}.0.{nonzero_seq:020}");
        let snap_err = EpochKey::parse(&bad_snap);
        let matched = matches!(
            snap_err,
            Err(ManifestError::Field { field: "epoch", .. })
        );
        prop_assert!(matched);

        let bad_rank_text = format!("{generation:020}.{bad_rank}.{nonzero_seq:020}");
        let rank_err = EpochKey::parse(&bad_rank_text);
        let matched = matches!(
            rank_err,
            Err(ManifestError::Field { field: "epoch", .. })
        );
        prop_assert!(matched);
    }

    #[test]
    fn prop_path_segment_rfc3986_format_and_injectivity(
        a in ".*",
        b in ".*",
    ) {
        let enc_a = path_segment(&a);
        let enc_b = path_segment(&b);

        prop_assert!(!enc_a.contains('/'));
        let bytes = enc_a.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let ch = bytes[i];
            if ch == b'%' {
                prop_assert!(i + 2 < bytes.len());
                let hi = bytes[i + 1];
                let lo = bytes[i + 2];
                prop_assert!(hi.is_ascii_digit() || (b'A'..=b'F').contains(&hi));
                prop_assert!(lo.is_ascii_digit() || (b'A'..=b'F').contains(&lo));
                i += 3;
            } else {
                prop_assert!(
                    ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'.' | b'_' | b'~')
                );
                i += 1;
            }
        }

        if a != b {
            prop_assert_ne!(enc_a, enc_b);
        }
    }

    #[test]
    fn prop_layout_prefixes_and_object_keys_consistent(
        namespace in ".{0,32}",
        tenant_scope in ".{0,32}",
        epoch in arb_epoch_key(),
    ) {
        let layout = Layout::new(&namespace, &tenant_scope);
        let expected_scope = format!(
            "{}/{}",
            path_segment(&namespace),
            path_segment(&tenant_scope)
        );
        let manifests_prefix = layout.manifests_prefix();
        let manifest_key = layout.manifest_key(epoch);
        let snapshot_obj_key = layout.snapshot_object_key(epoch);
        let epoch_text = epoch.to_text();

        prop_assert_eq!(&manifests_prefix, &format!("{SNAPSHOTS_DIR}/{expected_scope}/"));
        prop_assert!(manifest_key.starts_with(&manifests_prefix));
        let matched = manifest_key.ends_with(&format!("/{epoch_text}/manifest.json"));
        prop_assert!(matched);

        prop_assert!(snapshot_obj_key.starts_with(&manifests_prefix));
        let matched = snapshot_obj_key.ends_with(&format!(
            "/{epoch_text}/vfs_locations-{epoch_text}.parquet"
        ));
        prop_assert!(matched);

        prop_assert_eq!(
            layout.snapshots_prefix(),
            format!("{RECORDS_DIR}/{expected_scope}/snapshots/")
        );
        prop_assert_eq!(
            layout.tombstones_prefix(),
            format!("{RECORDS_DIR}/{expected_scope}/tombstones/")
        );
    }

    #[test]
    fn prop_manifest_cursor_epoch_matches_max_of_head_and_tombstone(
        head_generation in any::<u64>(),
        tombstone in prop::option::of((any::<u64>(), any::<u64>())),
    ) {
        let cursor = ManifestCursor {
            head_generation,
            head_snapshot_id: "snap-id".to_owned(),
            last_tombstone_basis: tombstone.map(|(b, _)| b),
            last_tombstone_sequence: tombstone.map(|(_, s)| s),
        };
        let expected = match tombstone {
            Some((basis, seq)) => {
                EpochKey::snapshot(head_generation).max(EpochKey::tombstone(basis, seq))
            }
            None => EpochKey::snapshot(head_generation),
        };
        prop_assert_eq!(cursor.epoch(), expected);
    }
}

#[test]
fn manifest_constants_and_record_kind_tokens_are_stable() {
    assert_eq!(MANIFEST_FORMAT, "atlas.vfs-manifest/v1");
    assert_eq!(MANIFEST_SUITE, "ed25519");
    assert_eq!(RecordKind::Snapshot.token(), "snapshot");
    assert_eq!(RecordKind::Tombstone.token(), "tombstone");
}
