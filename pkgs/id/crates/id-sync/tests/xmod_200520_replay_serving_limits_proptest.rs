//! Additive cross-module property tests for `replay` and `serving_limits`
//! (Run 20261224-200520, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::replay::{ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use iroh::SecretKey;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_limits_effective_clamps_validates_and_json_roundtrips(
        owner_objs in 0u64..=50_000u64,
        owner_bytes in 0u64..=500_000_000u64,
        owner_rpm in 0u32..=300u32,
        ceil_objs in 1u64..=20_000u64,
        ceil_bytes in 1u64..=200_000_000u64,
        ceil_rpm in 1u32..=120u32,
        agg_objs in 0u64..=10_000u64,
        agg_bytes in 0u64..=10_000_000u64,
        agg_win in 0u64..=120_000u64,
        agg_conc in 0u32..=32u32,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);

        let expected_valid = owner_objs > 0 && owner_bytes > 0 && owner_rpm > 0;
        prop_assert_eq!(eff.validate().is_ok(), expected_valid);
        if owner_objs == 0 {
            prop_assert_eq!(owner.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));
        }

        let json = serde_json::to_string(&eff).expect("serialize ShareServingLimits");
        let parsed: ShareServingLimits = serde_json::from_str(&json).expect("deserialize ShareServingLimits");
        prop_assert_eq!(parsed, eff);

        let agg = OwnerAggregateLimits {
            max_objects_per_window: agg_objs,
            max_bytes_per_window: agg_bytes,
            window_ms: agg_win,
            max_concurrent_fetches: agg_conc,
        };
        let agg_valid = agg_objs > 0 && agg_bytes > 0 && agg_win > 0 && agg_conc > 0;
        prop_assert_eq!(agg.validate().is_ok(), agg_valid);

        let agg_json = serde_json::to_string(&agg).expect("serialize OwnerAggregateLimits");
        let agg_parsed: OwnerAggregateLimits =
            serde_json::from_str(&agg_json).expect("deserialize OwnerAggregateLimits");
        prop_assert_eq!(agg_parsed, agg);
    }

    #[test]
    fn prop_plan_fetch_pagination_covers_cut_without_loss_or_overlap(
        object_sizes in prop::collection::vec(0u64..=4_096u64, 0..36),
        max_objects in 1u64..=12u64,
        max_bytes in 1u64..=8_192u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut from = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&object_sizes, from, &limits);
            pages += 1;
            prop_assert!(pages <= object_sizes.len() + 1);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.is_empty(), page.objects == 0);

            if let Some(cap) = page.capped_by {
                prop_assert!(matches!(cap, FetchCap::Objects | FetchCap::Bytes), "expected FetchCap::Objects");
                prop_assert!(page.objects > 0);
            }

            // Round-trip FetchPage over JSON
            let encoded = serde_json::to_string(&page).expect("serialize FetchPage");
            let decoded: id_sync::serving_limits::FetchPage =
                serde_json::from_str(&encoded).expect("deserialize FetchPage");
            prop_assert_eq!(decoded, page);

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }

        let expected_bytes: u64 = object_sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, object_sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn prop_serving_gate_rate_aggregate_and_concurrency_invariants(
        rpm in 1u32..=5u32,
        max_conc in 1u32..=4u32,
        window_ms in 1_000u64..=120_000u64,
        obj_size in 10u64..=500u64,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 2,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 2,
            max_bytes_per_window: obj_size.saturating_mul(2),
            window_ms,
            max_concurrent_fetches: max_conc,
        };

        let mut gate = ServingGate::new(owner_limits);
        let now = 10_000u64;

        // First fetch consumes the entire owner aggregate budget (2 objects)
        let sizes = [obj_size, obj_size];
        let first = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, now)
            .expect("first fetch succeeds");
        prop_assert_eq!(first.objects, 2);

        // Second fetch in same window fails on aggregate budget (when rpm > 1)
        // and must NOT consume a rate slot
        if rpm > 1 {
            let err = gate
                .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, now + 1)
                .expect_err("aggregate exceeded");
            prop_assert_eq!(err, ServingRefusal::OwnerAggregateExceeded);
            prop_assert!(!err.is_rate_limited());
            prop_assert_eq!(err.retry_after_ms(), None);
        }

        // Concurrency layer: admit exactly max_conc, refuse next, release cleanly
        for _ in 0..max_conc {
            prop_assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
        }
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..(max_conc + 2) {
            gate.end_owner_fetch("owner-1");
        }
        prop_assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
        gate.end_owner_fetch("owner-1");

        // Advance past both rate and aggregate windows and prune
        let reset_at = now.saturating_add(RATE_WINDOW_MS.max(window_ms));
        gate.prune(reset_at);
        let after_reset = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, reset_at)
            .expect("fetch succeeds after window reset");
        prop_assert_eq!(after_reset.objects, 2);
    }

    #[test]
    fn prop_replay_replica_slots_writers_and_progress_invariants(
        requested_slots in 0usize..=16usize,
        writer_count in 0usize..=4usize,
        copied in 0usize..=100usize,
        quarantined in 0usize..=120usize,
        has_next in any::<bool>(),
    ) {
        prop_assert_eq!(ALPN, b"/id/replay/1");
        prop_assert_eq!(DEFAULT_MAX_CONCURRENT_SLOTS, 8);

        let dir = tempdir().expect("tempdir");
        let writers: Vec<_> = (0..writer_count)
            .map(|i| SecretKey::from_bytes(&[(i as u8).saturating_add(1); 32]).public())
            .collect();
        let outsider = SecretKey::from_bytes(&[250u8; 32]).public();

        let replica = Replica::open_with_slots(dir.path(), &[], &writers, requested_slots)
            .expect("open replica");
        prop_assert_eq!(replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(replica.writer_count(), writer_count);
        for w in &writers {
            prop_assert!(replica.is_writer(w));
        }
        prop_assert!(!replica.is_writer(&outsider));

        let progress = Progress {
            next: has_next.then(|| "cursor-abc".to_owned()),
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.is_complete(), !has_next);
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));

        let val = serde_json::to_value(&progress).expect("serialize Progress");
        prop_assert_eq!(&val["copied"], &serde_json::json!(copied));
        prop_assert_eq!(&val["quarantined"], &serde_json::json!(quarantined));
    }
}
