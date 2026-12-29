//! Property-based tests for `id_sync::snapshot_serving`:
//! exact ordered page-and-resume reconstruction, platform ceiling clamping,
//! past-end / `u64::MAX` resume safety, owner concurrency saturation and
//! recovery, and rate-window expiry with `prune`.

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn generous_owner(max_concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: u64::MAX,
        max_bytes_per_window: u64::MAX,
        window_ms: 60_000,
        max_concurrent_fetches: max_concurrent,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn full_snapshot_paging_reconstructs_exact_ordered_objects(
        sizes in prop::collection::vec(1_usize..=48_usize, 0..=24),
        max_objects in 1_u64..=8_u64,
        extra_bytes in 0_u64..=128_u64,
    ) {
        let snap: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(idx, &len)| vec![u8::try_from(idx % 251).unwrap_or(0); len])
            .collect();
        let max_obj_len = sizes.iter().copied().max().unwrap_or(1);
        let max_bytes = u64::try_from(max_obj_len)
            .unwrap_or(u64::MAX)
            .saturating_add(extra_bytes);

        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 1_000,
        };
        let mut serving = SnapshotServing::new(generous_owner(4), limits);
        prop_assert_eq!(serving.platform_ceilings(), &limits);

        let context = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: Some(&limits),
            now_ms: 1_000,
        };

        let mut collected: Vec<Vec<u8>> = Vec::new();
        let mut from = 0_u64;
        for _ in 0..=snap.len().saturating_add(2) {
            let page = match serving.serve_page(&context, &snap, from) {
                Ok(p) => p,
                Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
            };
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(u64::try_from(page.len()).unwrap_or(u64::MAX), page.fetch.objects);
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            collected.extend(page.objects.iter().cloned());

            if let Some(next) = page.resume_from() {
                prop_assert!(page.is_capped());
                prop_assert!(!page.is_complete());
                prop_assert!(next > from);
                prop_assert_eq!(next, from.saturating_add(page.fetch.objects));
                from = next;
            } else {
                prop_assert!(page.is_complete());
                prop_assert!(!page.is_capped());
                break;
            }
        }

        prop_assert_eq!(collected, snap);
    }

    #[test]
    fn owner_tuned_limits_are_clamped_by_platform_ceilings(
        p_obj in 1_u64..=1_000_u64,
        p_bytes in 1_u64..=1_000_000_u64,
        p_rate in 1_u32..=1_000_u32,
        o_obj in 1_u64..=2_000_u64,
        o_bytes in 1_u64..=2_000_000_u64,
        o_rate in 1_u32..=2_000_u32,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: p_obj,
            max_bytes_per_fetch: p_bytes,
            max_requests_per_minute: p_rate,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: o_obj,
            max_bytes_per_fetch: o_bytes,
            max_requests_per_minute: o_rate,
        };
        let serving = SnapshotServing::new(generous_owner(2), ceilings);

        let ctx_none = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: None,
            now_ms: 0,
        };
        // No owner tuning: the base is the v1 defaults, clamped to the
        // platform ceilings (ShareServingLimits::effective doc) — objects
        // 10_000, bytes 100_000_000, rate 60 (serving_limits.rs defaults).
        prop_assert_eq!(
            serving.effective_limits(&ctx_none),
            ShareServingLimits {
                max_objects_per_fetch: p_obj.min(10_000),
                max_bytes_per_fetch: p_bytes.min(100_000_000),
                max_requests_per_minute: p_rate.min(60),
            }
        );

        let ctx_tuned = SnapshotReadContext {
            owner: "o",
            share: "s",
            reader: "r",
            owner_tuned_limits: Some(&tuned),
            now_ms: 0,
        };
        let eff = serving.effective_limits(&ctx_tuned);
        prop_assert_eq!(eff.max_objects_per_fetch, p_obj.min(o_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, p_bytes.min(o_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, p_rate.min(o_rate));
    }

    #[test]
    fn resume_past_end_and_u64_max_returns_empty_complete_page(
        len in 0_usize..=12_usize,
        extra in 0_u64..=1_000_u64,
        use_max in any::<bool>(),
    ) {
        let snap: Vec<Vec<u8>> = (0..len).map(|_| vec![1_u8; 8]).collect();
        let limits = ShareServingLimits {
            max_objects_per_fetch: 4,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: 60,
        };
        let mut serving = SnapshotServing::new(generous_owner(2), limits);
        let context = SnapshotReadContext {
            owner: "owner-end",
            share: "share-end",
            reader: "reader-end",
            owner_tuned_limits: None,
            now_ms: 500,
        };

        let from = if use_max {
            u64::MAX
        } else {
            u64::try_from(len).unwrap_or(u64::MAX).saturating_add(extra)
        };
        let page = match serving.serve_page(&context, &snap, from) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("serve_page failed: {err:?}"))),
        };
        prop_assert!(page.is_empty());
        prop_assert!(page.is_complete());
        prop_assert!(!page.is_capped());
        prop_assert_eq!(page.resume_from(), None);
        prop_assert_eq!(page.fetch.start, from);
    }

    #[test]
    fn concurrency_ceiling_refuses_when_saturated_and_recovers_on_end(
        max_concurrent in 1_u32..=6_u32,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 4,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: 60,
        };
        let mut serving = SnapshotServing::new(generous_owner(max_concurrent), limits);
        let snap = vec![vec![5_u8; 8]];
        let context = SnapshotReadContext {
            owner: "owner-conc",
            share: "share-conc",
            reader: "reader-conc",
            owner_tuned_limits: None,
            now_ms: 0,
        };

        for _ in 0..max_concurrent {
            prop_assert_eq!(serving.begin_owner_fetch("owner-conc"), Ok(()));
        }
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-conc"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        prop_assert_eq!(
            serving.serve_page(&context, &snap, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        serving.end_owner_fetch("owner-conc");
        prop_assert!(serving.serve_page(&context, &snap, 0).is_ok());

        for _ in 0..max_concurrent.saturating_add(2) {
            serving.end_owner_fetch("owner-conc");
        }
        prop_assert!(serving.serve_page(&context, &snap, 0).is_ok());
    }

    #[test]
    fn rate_limit_recovers_after_window_and_prune(
        rate in 1_u32..=5_u32,
        t0 in 0_u64..=1_000_000_u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 4,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: rate,
        };
        let mut serving = SnapshotServing::new(generous_owner(2), limits);
        let snap = vec![vec![3_u8; 4]];

        let ctx_now = SnapshotReadContext {
            owner: "owner-rate",
            share: "share-rate",
            reader: "reader-rate",
            owner_tuned_limits: None,
            now_ms: t0,
        };
        for _ in 0..rate {
            prop_assert!(serving.serve_page(&ctx_now, &snap, 0).is_ok());
        }
        prop_assert!(matches!(
            serving.serve_page(&ctx_now, &snap, 0),
            Err(ServingRefusal::RateLimited { .. })
        ), "expected the asserted condition to hold");

        let later = t0.saturating_add(60_001);
        serving.prune(later);
        let ctx_later = SnapshotReadContext {
            now_ms: later,
            ..ctx_now
        };
        prop_assert!(serving.serve_page(&ctx_later, &snap, 0).is_ok());
    }
}
