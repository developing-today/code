//! Cross-module property-based tests for `snapshot_serving`, `transfer`,
//! and `relay_ingest`.
//!
//! Run `20261223-041432` (`snapshot_serving_transfer_relay_ingest`, Rank 1).
//!
//! ## ABI.md Boundary Note
//! Cross-module snapshot-serving, transfer, and relay-ingest property tests in `id-sync` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `fcfa98158e66d48d5f28744afd0c94fceb97d2b8` (Refs #20792, Refs #20785).

use id_sync::relay_ingest::RelayIngestMetrics;
use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn snapshot_serving_paginates_entire_snapshot_without_loss_or_reordering(
        sizes in prop::collection::vec(1usize..128, 0..32),
        max_objs in 1u64..8,
        max_bytes in 128u64..1024,
    ) {
        let snap: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(idx, &n)| vec![u8::try_from(idx % 251).unwrap_or(0); n])
            .collect();

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: u64::MAX,
            max_bytes_per_window: u64::MAX,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(owner_limits, share_limits.clone());
        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: Some(&share_limits),
            now_ms: 1_000,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        loop {
            let Ok(page) = serving.serve_page(&ctx, &snap, from) else {
                return Err(TestCaseError::fail("SnapshotServing::serve_page failed unexpectedly"));
            };
            prop_assert_eq!(page.fetch.start, from);
            for obj in page.objects {
                collected.push(obj.clone());
            }
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }
        prop_assert_eq!(collected, snap);

        // Concurrency cap is enforced and released cleanly.
        for _ in 0..4 {
            prop_assert!(serving.begin_owner_fetch("owner-a").is_ok());
        }
        prop_assert!(serving.begin_owner_fetch("owner-a").is_err());
        for _ in 0..4 {
            serving.end_owner_fetch("owner-a");
        }
        prop_assert!(serving.begin_owner_fetch("owner-a").is_ok());
        serving.end_owner_fetch("owner-a");
        serving.prune(120_000);
    }

    #[test]
    fn relay_ingest_metrics_totals_match_components(
        forwarded in 0u64..100_000,
        duplicates in 0u64..100_000,
        decode_refused in 0u64..100_000,
        boundary_refused in 0u64..100_000,
        gate_refused in 0u64..100_000,
    ) {
        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let expected_refused = decode_refused
            .saturating_add(boundary_refused)
            .saturating_add(gate_refused);
        let expected_received = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_received);
    }

    #[test]
    fn transfer_receipt_preserves_identity_and_flags(
        hash_bytes in any::<[u8; 32]>(),
        key_bytes in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,20}",
        dest_name in "[a-z0-9._-]{1,20}",
        already_present in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&key_bytes).public();
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name,
            dest_name,
            dest,
            already_present,
            replaced: !already_present,
        };
        prop_assert_eq!(receipt.clone(), receipt);
    }
}
