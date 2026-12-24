//! Cross-module property-based tests for `admission`, `receive_budget`, and
//! `snapshot_serving` (run 20261223-152854).
//!
//! Verifies conservation of served snapshot objects/bytes into `ReceiveBudget`,
//! fail-closed pause headroom accounting in `ReceiveHeadroomMetrics`, owner
//! concurrency/rate enforcement in `SnapshotServing`, and admission domain
//! constants / `BridgeBatchAdmission` construction invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

fn arb_freshness_refusal() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (1_u64..10_000, 1_u64..10_000).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (1_u64..10_000, 1_u64..10_000).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_snapshot_pages_feed_receive_budget_exact_accounting(
        obj_sizes in prop::collection::vec(1_usize..256, 1..24),
        page_max_objs in 1_u64..8,
        page_max_bytes in 256_u64..2048,
        budget_objs in 1_u64..20,
        budget_bytes in 128_u64..4096,
    ) {
        let snapshot: Vec<Vec<u8>> = obj_sizes
            .iter()
            .enumerate()
            .map(|(i, &sz)| vec![(i as u8).wrapping_add(1); sz])
            .collect();

        let ceilings = ShareServingLimits {
            max_objects_per_fetch: page_max_objs,
            max_bytes_per_fetch: page_max_bytes,
            max_requests_per_minute: 120,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let mut budget = ReceiveBudget::new(budget_objs, budget_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut cursor = 0_u64;
        let mut accepted_objs = 0_u64;
        let mut accepted_bytes = 0_u64;
        let mut expected_obj_pauses = 0_u64;
        let mut expected_byte_pauses = 0_u64;

        while (cursor as usize) < snapshot.len() {
            let ctx = SnapshotReadContext {
                owner: "owner-1",
                share: "share-a",
                reader: "reader-1",
                owner_tuned_limits: None,
                now_ms: 1_000,
            };
            let page = serving
                .serve_page(&ctx, &snapshot, cursor)
                .expect("serving within generous limits must succeed");

            let page_objs = page.objects.len() as u64;
            let page_bytes: u64 = page.objects.iter().map(|b| b.len() as u64).sum();
            prop_assert_eq!(page_objs, page.fetch.objects);
            prop_assert_eq!(page_bytes, page.fetch.bytes);

            let before_objs = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();

            match budget.accept_recorded(page_objs, page_bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objs += page_objs;
                    accepted_bytes += page_bytes;
                    prop_assert_eq!(budget.remaining_objects(), before_objs - page_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes - page_bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses += 1;
                    prop_assert!(page_objs > before_objs);
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses += 1;
                    prop_assert!(page_objs <= before_objs);
                    prop_assert!(page_bytes > before_bytes);
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                }
            }

            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(accepted_objs + budget.remaining_objects(), budget_objs);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), budget_bytes);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), expected_obj_pauses + expected_byte_pauses);
    }

    #[test]
    fn prop_snapshot_owner_concurrency_and_rate_limit_enforced(
        max_concurrent in 1_u32..8,
        max_rpm in 1_u32..8,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 4,
            max_bytes_per_fetch: 4096,
            max_requests_per_minute: max_rpm,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1_000,
            max_bytes_per_window: 1_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);

        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        }
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        serving.end_owner_fetch("owner-x");
        prop_assert!(serving.begin_owner_fetch("owner-x").is_ok());
        for _ in 0..max_concurrent {
            serving.end_owner_fetch("owner-x");
        }

        // Owner-tuned limits exceeding platform ceilings must still clamp to max_rpm.
        let tuned = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: max_rpm.saturating_add(50),
        };
        let snapshot = vec![vec![7_u8; 16]];
        let ctx = SnapshotReadContext {
            owner: "owner-x",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: Some(&tuned),
            now_ms: 5_000,
        };
        for _ in 0..max_rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }
        let limited = serving.serve_page(&ctx, &snapshot, 0);
        // Bind first: prop_assert! formats its tokens, and `{ .. }` is a format placeholder.
        let rate_limited = matches!(limited, Err(ServingRefusal::RateLimited { .. }));
        prop_assert!(rate_limited);
    }

    #[test]
    fn prop_receive_headroom_metrics_freshness_refusals_exact(
        refusals in prop::collection::vec(arb_freshness_refusal(), 0..40),
        pauses in prop::collection::vec(prop::bool::ANY, 0..30),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut exp_never = 0_u64;
        let mut exp_stale = 0_u64;
        let mut exp_future = 0_u64;
        let mut exp_behind = 0_u64;
        let mut exp_diverged = 0_u64;

        for r in &refusals {
            metrics.record_freshness_refusal(r);
            match r {
                FreshnessRefusal::NeverConfirmed => exp_never += 1,
                FreshnessRefusal::Stale { .. } => exp_stale += 1,
                FreshnessRefusal::ConfirmedInFuture { .. } => exp_future += 1,
                FreshnessRefusal::Behind { .. } => exp_behind += 1,
                FreshnessRefusal::Diverged { .. } => exp_diverged += 1,
            }
        }

        let mut exp_obj = 0_u64;
        let mut exp_byte = 0_u64;
        for is_obj in pauses {
            if is_obj {
                metrics.record_receive_pause(&ReceivePause::ObjectLimit);
                exp_obj += 1;
            } else {
                metrics.record_receive_pause(&ReceivePause::ByteLimit);
                exp_byte += 1;
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(snap.policy_view_never_confirmed, exp_never);
        prop_assert_eq!(snap.policy_view_stale, exp_stale);
        prop_assert_eq!(snap.policy_view_confirmed_in_future, exp_future);
        prop_assert_eq!(snap.policy_view_behind_required, exp_behind);
        prop_assert_eq!(snap.policy_view_diverged, exp_diverged);
        prop_assert_eq!(snap.total_freshness_refusals(), refusals.len() as u64);
        prop_assert_eq!(snap.object_limit, exp_obj);
        prop_assert_eq!(snap.byte_limit, exp_byte);
        prop_assert_eq!(snap.total_pauses(), exp_obj + exp_byte);
    }

    #[test]
    fn prop_admission_domain_constants_and_bridge_memory_constructor(
        binding_id in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let _admission = BridgeBatchAdmission::memory(binding_id, revocations);

        let exhausted = ReceiveBudget::new(0, 0);
        prop_assert!(exhausted.is_exhausted());
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    }
}
