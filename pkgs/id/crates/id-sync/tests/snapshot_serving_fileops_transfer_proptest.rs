#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based integration tests covering `snapshot_serving`, `fileops`,
//! and `transfer` in `id-sync`.

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn snapshot_serving_pagination_covers_every_object_exactly_once(
        objects in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 0..24),
        max_objects_per_fetch in 1_u64..8,
        max_bytes_per_fetch in 64_u64..512,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let platform_ceilings = ShareServingLimits {
            max_objects_per_fetch,
            max_bytes_per_fetch,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(owner_limits, platform_ceilings);

        let mut reassembled: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0_u64;
        let mut step = 0_u64;
        loop {
            step += 1;
            prop_assert!(step <= 64, "pagination must terminate");
            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-1",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms: 1_000 + step,
            };
            let page = serving.serve_page(&ctx, &objects, cursor).unwrap();
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());
            prop_assert_eq!(page.objects.len(), usize::try_from(page.fetch.objects).unwrap());
            for obj in page.objects {
                reassembled.push(obj.clone());
            }
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(reassembled, objects);
    }

    #[test]
    fn snapshot_serving_enforces_owner_concurrency_cap(
        max_concurrent in 1_u32..5,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let mut serving = SnapshotServing::new(owner_limits, ShareServingLimits::v1_defaults());
        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        }
        prop_assert!(matches!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded { .. })
        ), "expected OwnerConcurrencyExceeded");
        serving.end_owner_fetch("owner-x");
        prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
    }

    #[test]
    fn fileops_archive_tag_timestamp_and_validate_name_invariants(
        base in "[a-zA-Z0-9_-]{1,20}",
        subdir in "[a-zA-Z0-9_-]{1,16}",
        ts in any::<u64>(),
        bad_suffix in "[a-zA-Z_-]{1,10}",
    ) {
        let archive_name = format!("{base}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archive_name), Some(ts));
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{base}.archive.")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("{base}.archive.{bad_suffix}")), None);

        // Reserved archive names must be rejected by validate_name.
        // (guard patterns in matches! are experimental on this toolchain;
        // assert via an explicit match instead)
        prop_assert!(
            match FileOps::validate_name(&archive_name) {
                Err(FileOpError::ReservedArchiveName(n)) => n == archive_name,
                _ => false,
            },
            "expected ReservedArchiveName"
        );

        // Clean names and nested relative paths are accepted.
        prop_assert!(FileOps::validate_name(&base).is_ok());
        prop_assert!(FileOps::validate_name(&format!("{subdir}/{base}.txt")).is_ok(), "condition must hold");

        // Empty/whitespace, leading slash/backslash, traversal, and drive prefixes are rejected.
        prop_assert!(matches!(FileOps::validate_name(""), Err(FileOpError::EmptyName)), "expected EmptyName");
        prop_assert!(matches!(FileOps::validate_name("   "), Err(FileOpError::EmptyName)), "expected EmptyName");
        prop_assert!(matches!(FileOps::validate_name(&format!(" {base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
        prop_assert!(matches!(FileOps::validate_name(&format!("/{base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
        prop_assert!(matches!(FileOps::validate_name(&format!("\\{base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
        prop_assert!(matches!(FileOps::validate_name(&format!("C:{base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
        prop_assert!(matches!(FileOps::validate_name(&format!("{subdir}/../{base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
        prop_assert!(matches!(FileOps::validate_name(&format!("{subdir}/./{base}")), Err(FileOpError::InvalidName(_))), "expected InvalidName");
    }

    #[test]
    fn fileops_blob_missing_and_transfer_receipt_invariants(
        prefix in "[a-zA-Z0-9 ]{0,20}",
        suffix in "[a-zA-Z0-9 ]{0,20}",
        seed in any::<[u8; 32]>(),
        src_name in "[a-z0-9_-]{1,16}",
        dst_name in "[a-z0-9_-]{1,16}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let msg = format!("{prefix}blob is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&msg));
        prop_assert!(!is_blob_missing_message("unrelated network timeout"));

        let dest = SecretKey::from_bytes(&seed).public();
        let receipt = TransferReceipt {
            hash: Hash::new(src_name.as_bytes()),
            source_name: src_name,
            dest_name: dst_name,
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(receipt.clone(), receipt.clone());
        prop_assert!(!format!("{receipt:?}").is_empty(), "condition must hold");
    }
}
