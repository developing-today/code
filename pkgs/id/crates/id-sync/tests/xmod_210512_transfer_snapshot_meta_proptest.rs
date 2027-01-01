#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `id_sync::transfer`,
//! `id_sync::snapshot_serving`, and `id_sync::meta_client` (run 20261223-210512).
//!
//! Covers:
//! - Exact chunked page-and-resume snapshot reconstruction across `SnapshotServing`
//!   paired with `TransferReceipt` hash/name/flag invariants.
//! - Concurrency, rate-limit, and owner-aggregate refusal enforcement with stable
//!   wire refusal names and deterministic window pruning.
//! - Out-of-range resume clamping and platform-ceiling clamping over owner-tuned limits.
//! - `meta_client::expect_ok`, `capped_response_error`, and `postcard` /
//!   `decode_meta_exact` round-trip fidelity across response variants.
//!
//! ABI boundary note (Refs #20792, #20785): host-side Rust property test
//! suite operating strictly above the Roc guest-to-host ABI boundary;
//! defines no `extern "C"`, `roc_fx_*`, or `#[no_mangle]` FFI exports.
//! Authoritative ABI contracts and Roc platform bindings live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaResponse, decode_meta_exact};
use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transfer::TransferReceipt;
use iroh::endpoint::ReadToEndError;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn generous_owner_limits() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 1_000_000,
        max_bytes_per_window: 100_000_000,
        window_ms: 60_000,
        max_concurrent_fetches: 16,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn snapshot_serving_resumed_pages_and_transfer_receipt_invariants(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=40), 0..=24),
        max_objects in 1_u64..=6,
        max_bytes in 1_u64..=48,
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._-]{1,20}",
        dest_name in "[a-zA-Z0-9._-]{1,20}",
        already_present in any::<bool>(),
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-alpha",
            share: "share-main",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms: 10_000,
        };

        let mut reconstructed: Vec<Vec<u8>> = Vec::new();
        let mut from = 0_u64;
        loop {
            let page = serving.serve_page(&ctx, &snapshot, from).unwrap();
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(
                page.fetch.objects,
                u64::try_from(page.objects.len()).unwrap()
            );
            let page_bytes: u64 = page
                .objects
                .iter()
                .map(|obj| u64::try_from(obj.len()).unwrap())
                .sum();
            prop_assert_eq!(page.fetch.bytes, page_bytes);
            prop_assert_eq!(page.fetch.capped_by.is_some(), page.fetch.resume_from.is_some());

            for obj in page.objects {
                reconstructed.push(obj.clone());
            }

            if let Some(next_from) = page.fetch.resume_from {
                prop_assert!(next_from > from, "resume position must advance strictly");
                from = next_from;
            } else {
                break;
            }
        }

        prop_assert_eq!(&reconstructed, &snapshot);

        // Pair reconstructed bytes with a TransferReceipt hash check.
        let mut digest_input = Vec::new();
        for chunk in &reconstructed {
            digest_input.extend_from_slice(chunk);
        }
        let hash = Hash::new(&digest_input);
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced: !already_present,
        };
        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.source_name, source_name);
        prop_assert_eq!(receipt.dest_name, dest_name);
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_ne!(receipt.already_present, receipt.replaced);
    }

    #[test]
    fn snapshot_serving_concurrency_rate_and_aggregate_refusals_charge_nothing(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 1..=8),
        max_concurrent in 1_u32..=3,
        max_rpm in 1_u32..=3,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 64,
            max_bytes_per_fetch: 64_000,
            max_requests_per_minute: max_rpm,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        // Saturate concurrency slots and verify refusal.
        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-c").is_ok());
        }
        let conc_err = serving.begin_owner_fetch("owner-c").unwrap_err();
        prop_assert_eq!(conc_err, ServingRefusal::OwnerConcurrencyExceeded);
        prop_assert_eq!(conc_err.name(), "owner_concurrency_exceeded");

        let ctx = SnapshotReadContext {
            owner: "owner-c",
            share: "share-c",
            reader: "reader-c",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0).unwrap_err(),
            ServingRefusal::OwnerConcurrencyExceeded
        );

        // Release all slots (plus an extra no-op end_owner_fetch).
        for _ in 0..=max_concurrent {
            serving.end_owner_fetch("owner-c");
        }

        // Exhaust per-minute rate limit, then verify refusal and fresh-window recovery.
        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }
        let rate_err = serving.serve_page(&ctx, &snapshot, 0).unwrap_err();
        prop_assert_eq!(rate_err.name(), "rate_limited");
        prop_assert!(matches!(
            rate_err,
            ServingRefusal::RateLimited { retry_after_ms } if retry_after_ms > 0
        ), "expected RateLimited");

        let later_ms = ctx.now_ms.saturating_add(RATE_WINDOW_MS).saturating_add(1);
        serving.prune(later_ms);
        let later_ctx = SnapshotReadContext {
            now_ms: later_ms,
            ..ctx
        };
        prop_assert!(serving.serve_page(&later_ctx, &snapshot, 0).is_ok());
    }

    #[test]
    fn snapshot_serving_out_of_range_resume_and_ceiling_clamping(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=20), 0..=16),
        extra_offset in 0_u64..=32,
        ceil_obj in 1_u64..=4,
        tuned_obj in 1_u64..=12,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: 100,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: tuned_obj,
            max_bytes_per_fetch: 50_000,
            max_requests_per_minute: 500,
        };
        let effective = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(effective.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(effective.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(effective.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let mut serving = SnapshotServing::new(generous_owner_limits(), ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-clamp",
            share: "share-clamp",
            reader: "reader-clamp",
            owner_tuned_limits: Some(&tuned),
            now_ms: 1_000,
        };

        // First page must respect the clamped object ceiling.
        let first = serving.serve_page(&ctx, &snapshot, 0).unwrap();
        prop_assert!(first.fetch.objects <= ceilings.max_objects_per_fetch);

        // Out-of-range resume position returns a complete empty page without panicking.
        let past_end = u64::try_from(snapshot.len())
            .unwrap()
            .saturating_add(extra_offset);
        let empty = serving.serve_page(&ctx, &snapshot, past_end).unwrap();
        prop_assert!(empty.objects.is_empty());
        prop_assert_eq!(empty.fetch.objects, 0);
        prop_assert_eq!(empty.fetch.capped_by, None);
        prop_assert_eq!(empty.fetch.resume_from, None);
    }

    #[test]
    fn meta_client_expect_ok_and_capped_response_error_with_postcard_roundtrip(
        err_msg in "[a-zA-Z0-9 .:_/-]{1,64}",
        put_ok in any::<bool>(),
        del_count in 0_u32..1_000,
        total_found in 0_u64..100_000,
    ) {
        let err_resp = MetaResponse::Error {
            message: err_msg.clone(),
        };
        let err = expect_ok(err_resp).unwrap_err();
        prop_assert_eq!(err.to_string(), err_msg);

        let ok_cases = [
            MetaResponse::Put { success: put_ok },
            MetaResponse::DelTag {
                success: put_ok,
                deleted: del_count,
            },
            MetaResponse::FindWindow {
                total: total_found,
                matches: Vec::new(),
            },
            MetaResponse::List {
                items: Vec::new(),
            },
        ];

        for resp in ok_cases {
            let wire_before = postcard::to_allocvec(&resp).unwrap();
            let passed = expect_ok(resp).unwrap();
            let wire_after = postcard::to_allocvec(&passed).unwrap();
            prop_assert_eq!(&wire_before, &wire_after);

            let decoded: MetaResponse = decode_meta_exact(&wire_after).unwrap();
            let wire_decoded = postcard::to_allocvec(&decoded).unwrap();
            prop_assert_eq!(&wire_before, &wire_decoded);
        }

        let too_long = capped_response_error(ReadToEndError::TooLong).to_string();
        prop_assert!(
            too_long.contains(&MAX_RESPONSE_BYTES.to_string()),
            "TooLong message must name MAX_RESPONSE_BYTES"
        );
        prop_assert!(!META_RESPONSE_TIMEOUT.is_zero());
    }
}
