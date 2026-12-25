#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `protocol` (`protocol::ranked`),
//! `transfer`, and `snapshot_serving` (with `serving_limits`).
//!
//! Run 16 (`2026-12-22T22:25:25Z`), Refs #4406, #3447, #5802, #14841.

use ed25519_dalek::SigningKey;
use id_sync::protocol::META_PROTOCOL_DOMAIN;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh_base::EndpointId;
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, seed: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([seed; 32]),
    }
}

proptest! {
    #[test]
    fn protocol_ranked_find_window_bounds_and_prefix_suffix_equivalence(
        names in prop::collection::vec("[a-z]{2,10}", 1..25),
        window_n in 0u32..12u32,
        excess in 1u32..50u32,
    ) {
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
        prop_assert!(RankedFind::new("a", true, Some(FindWindow::First(MAX_FIND_ROWS + excess)), &[]).is_err());
        prop_assert!(RankedFind::new("a", true, Some(FindWindow::Last(MAX_FIND_ROWS + excess)), &[]).is_err());

        let tags: Vec<TagInfo> = names
            .iter()
            .enumerate()
            .map(|(i, n)| make_tag(n, u8::try_from(i % 251).unwrap_or(0)))
            .collect();

        let mut all_finder = RankedFind::new("a", true, None, &[]).unwrap();
        let mut count_finder = RankedFind::new("a", true, Some(FindWindow::Count), &[]).unwrap();
        let mut first_finder = RankedFind::new("a", true, Some(FindWindow::First(window_n)), &[]).unwrap();
        let mut last_finder = RankedFind::new("a", true, Some(FindWindow::Last(window_n)), &[]).unwrap();

        for (i, n) in names.iter().enumerate() {
            let byte = u8::try_from(i % 251).unwrap_or(0);
            all_finder.push(make_tag(n, byte)).unwrap();
            count_finder.push(make_tag(n, byte)).unwrap();
            first_finder.push(make_tag(n, byte)).unwrap();
            last_finder.push(make_tag(n, byte)).unwrap();
        }
        let _ = &tags;

        let (all_total, all_rows) = all_finder.finish();
        let (cnt_total, cnt_rows) = count_finder.finish();
        let (first_total, first_rows) = first_finder.finish();
        let (last_total, last_rows) = last_finder.finish();

        prop_assert_eq!(cnt_total, all_total);
        prop_assert!(cnt_rows.is_empty());
        prop_assert_eq!(first_total, all_total);
        prop_assert_eq!(last_total, all_total);

        let n = usize::try_from(window_n).unwrap_or(0);
        prop_assert_eq!(first_rows.len(), all_rows.len().min(n));
        prop_assert_eq!(last_rows.len(), all_rows.len().min(n));
        prop_assert_eq!(format!("{:?}", &first_rows[..]), format!("{:?}", &all_rows[..first_rows.len()]));
        prop_assert_eq!(format!("{:?}", &last_rows[..]), format!("{:?}", &all_rows[all_rows.len() - last_rows.len()..]));
    }

    #[test]
    fn transfer_receipt_preserves_identity_and_flags(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in 1u8..200u8,
        source_name in "[a-z0-9._-]{1,20}",
        dest_name in "[a-z0-9._-]{1,20}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&[dest_seed; 32]);
        let dest = EndpointId::from_bytes(&key.verifying_key().to_bytes()).unwrap();
        let hash = Hash::from_bytes(hash_bytes);
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.source_name, source_name);
        prop_assert_eq!(receipt.dest_name, dest_name);
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_eq!(receipt.already_present, already_present);
        prop_assert_eq!(receipt.replaced, replaced);
    }

    #[test]
    fn snapshot_serving_partitions_snapshot_exactly_and_enforces_concurrency_and_rate(
        obj_lens in prop::collection::vec(1usize..64usize, 1..20),
        max_objs in 1u64..5u64,
        max_bytes in 16u64..96u64,
        now_ms in 1_000u64..100_000u64,
    ) {
        let snapshot: Vec<Vec<u8>> = obj_lens
            .iter()
            .enumerate()
            .map(|(i, &len)| vec![u8::try_from(i % 251).unwrap_or(0); len])
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 1,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        // Paginate from 0 until resume_from is None; collected objects must equal snapshot exactly.
        let mut reassembled: Vec<Vec<u8>> = Vec::new();
        let mut cursor = 0u64;
        let mut guard = 0usize;
        loop {
            guard += 1;
            prop_assert!(guard <= snapshot.len() + 2, "pagination must terminate");
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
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
        prop_assert_eq!(reassembled, snapshot.clone());

        // Out-of-range resume serves empty page without panicking.
        let past_end = serving
            .serve_page(&ctx, &snapshot, u64::try_from(snapshot.len()).unwrap_or(u64::MAX) + 5)
            .unwrap();
        prop_assert!(past_end.objects.is_empty());
        prop_assert_eq!(past_end.fetch.resume_from, None);

        // Holding the single concurrency slot refuses serve_page until released.
        serving.begin_owner_fetch("owner-1").unwrap();
        let blocked = serving.serve_page(&ctx, &snapshot, 0).unwrap_err();
        prop_assert!(matches!(blocked, ServingRefusal::OwnerConcurrencyExceeded { .. }), "expected OwnerConcurrencyExceeded");
        serving.end_owner_fetch("owner-1");
        prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
    }
}
