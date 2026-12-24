//! Cross-module property-based tests for `serving_limits`,
//! `receive_budget`, and `replay` (`ReplayGraph` / `check_id`)
//! (`Refs #4406`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::replay::{ReplayGraph, check_id};
use id_sync::serving_limits::{
    OwnerAggregateLimits, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn serving_limits_effective_and_plan_fetch_lossless_pagination(
        sizes in prop::collection::vec(1u64..=500u64, 1..40),
        max_objects in 1u64..=10u64,
        max_bytes in 500u64..=2_500u64,
        owner_obj_req in 1u64..=50u64,
        owner_byte_req in 1u64..=10_000u64,
    ) {
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 30,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_obj_req,
            max_bytes_per_fetch: owner_byte_req,
            max_requests_per_minute: 120,
        };
        let eff = ShareServingLimits::effective(Some(&tuned), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);

        // Lossless pagination via plan_fetch covers every object exactly once with exact byte sum.
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;
        while (cursor as usize) < sizes.len() {
            let page = plan_fetch(&sizes, cursor, &ceiling);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects >= 1);
            prop_assert!(page.objects <= ceiling.max_objects_per_fetch);
            total_objects += page.objects;
            total_bytes += page.bytes;
            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => {
                    cursor = sizes.len() as u64;
                }
            }
            steps += 1;
            prop_assert!(steps <= sizes.len() + 1);
        }
        let expected_bytes: u64 = sizes.iter().sum();
        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn serving_gate_concurrency_and_receive_budget_conservation(
        max_concurrent in 1u32..=4u32,
        page_objects in 1u64..=5u64,
        page_bytes in 10u64..=200u64,
        budget_objects in 1u64..=20u64,
        budget_bytes in 50u64..=1_000u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let mut gate = ServingGate::new(owner_limits);

        // Concurrency cap allows exactly max_concurrent active fetches and refuses the next.
        for _ in 0..max_concurrent {
            prop_assert!(gate.begin_owner_fetch("owner-a").is_ok());
        }
        prop_assert!(matches!(
            gate.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        ), "expected Err(OwnerConcurrencyExceeded)");
        gate.end_owner_fetch("owner-a");
        prop_assert!(gate.begin_owner_fetch("owner-a").is_ok());

        // ReceiveBudget conserves objects/bytes and records exact pause metrics on refusal.
        let mut budget = ReceiveBudget::new(budget_objects, budget_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let before_obj = budget.remaining_objects();
        let before_bytes = budget.remaining_bytes();
        let res = budget.accept_recorded(page_objects, page_bytes, &mut metrics);
        if page_objects <= before_obj && page_bytes <= before_bytes {
            prop_assert!(res.is_ok());
            prop_assert_eq!(budget.remaining_objects(), before_obj - page_objects);
            prop_assert_eq!(budget.remaining_bytes(), before_bytes - page_bytes);
            prop_assert_eq!(metrics.total_pauses(), 0);
        } else {
            prop_assert!(res.is_err());
            // Refused admission leaves remaining budget untouched.
            prop_assert_eq!(budget.remaining_objects(), before_obj);
            prop_assert_eq!(budget.remaining_bytes(), before_bytes);
            prop_assert_eq!(metrics.total_pauses(), 1);
            let pause = res.unwrap_err();
            prop_assert_eq!(metrics.receive_pause_count(pause), 1);
            match pause {
                ReceivePause::ObjectLimit => prop_assert_eq!(metrics.object_limit, 1),
                ReceivePause::ByteLimit => prop_assert_eq!(metrics.byte_limit, 1),
            }
        }
    }

    #[test]
    fn replay_graph_put_get_and_check_id_invariants(
        raw_id in "[a-zA-Z0-9_-]{0,70}",
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..=6),
    ) {
        // check_id accepts only 64-char lowercase hex strings.
        let is_valid_hex64 =
            raw_id.len() == 64 && raw_id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        prop_assert_eq!(check_id(&raw_id).is_ok(), is_valid_hex64);

        // ReplayGraph stores arbitrary valid JSON/byte deposits and retrieves them losslessly
        // while staying within ReceiveBudget accounting.
        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        let mut budget = ReceiveBudget::new(payloads.len() as u64, 100_000);
        let mut stored_ids = Vec::new();
        for p in &payloads {
            if let Ok(rec) = graph.put(p, None) {
                prop_assert!(check_id(&rec.id).is_ok());
                budget.accept(1, p.len() as u64).unwrap();
                let (_, got) = graph.get(&rec.id, true).unwrap();
                prop_assert_eq!(got.as_slice(), p.as_slice());
                stored_ids.push(rec.id);
            }
        }
        let page = graph.page(None, true).unwrap();
        prop_assert!(page.items.len() >= stored_ids.len());
    }
}
