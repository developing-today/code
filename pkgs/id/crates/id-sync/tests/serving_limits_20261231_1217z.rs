//! Integration tests for `id_sync::serving_limits` (Refs #5802, Refs #14841).

use std::error::Error;

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate,
    ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn share_and_owner_limits_clamping_and_zero_validation() {
    let defaults = ShareServingLimits::v1_defaults();
    assert_eq!(
        defaults.max_objects_per_fetch,
        DEFAULT_MAX_OBJECTS_PER_FETCH
    );
    assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
    assert_eq!(
        defaults.max_requests_per_minute,
        DEFAULT_MAX_REQUESTS_PER_MINUTE
    );
    assert_eq!(defaults.validate(), Ok(()));

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 5_000_000,
        max_requests_per_minute: 30,
    };
    let effective_default = ShareServingLimits::effective(None, &ceilings);
    assert_eq!(effective_default, ceilings);

    let owner_tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000,
        max_bytes_per_fetch: 1_000_000,
        max_requests_per_minute: 90,
    };
    let clamped = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
    assert_eq!(clamped.max_objects_per_fetch, 500);
    assert_eq!(clamped.max_bytes_per_fetch, 1_000_000);
    assert_eq!(clamped.max_requests_per_minute, 30);

    assert_eq!(
        ShareServingLimits {
            max_objects_per_fetch: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_bytes_per_fetch: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_requests_per_minute: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );

    let valid_owner = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    assert_eq!(valid_owner.validate(), Ok(()));
    assert_eq!(
        OwnerAggregateLimits {
            max_objects_per_window: 0,
            ..valid_owner
        }
        .validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            max_bytes_per_window: 0,
            ..valid_owner
        }
        .validate(),
        Err(LimitsError::Zero("max_bytes_per_window"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            window_ms: 0,
            ..valid_owner
        }
        .validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            max_concurrent_fetches: 0,
            ..valid_owner
        }
        .validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_and_serves_oversized_object_atomically() {
    let sizes = [40u64, 60, 250, 30, 70];
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };

    let page1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(page1.start, 0);
    assert_eq!(page1.objects, 2);
    assert_eq!(page1.bytes, 100);
    assert_eq!(page1.end(), 2);
    assert!(page1.is_capped());
    assert!(!page1.is_complete());
    assert!(!page1.is_empty());
    assert_eq!(page1.capped_by, Some(FetchCap::Objects));
    assert_eq!(page1.resume_from, Some(2));

    let page2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(page2.start, 2);
    assert_eq!(page2.objects, 1);
    assert_eq!(page2.bytes, 250);
    assert_eq!(page2.end(), 3);
    assert_eq!(page2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(page2.resume_from, Some(3));

    let page3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(page3.start, 3);
    assert_eq!(page3.objects, 2);
    assert_eq!(page3.bytes, 100);
    assert_eq!(page3.end(), 5);
    assert!(page3.is_complete());
    assert!(!page3.is_capped());
    assert_eq!(page3.capped_by, None);
    assert_eq!(page3.resume_from, None);

    let past_end = plan_fetch(&sizes, 5, &limits);
    assert!(past_end.is_empty());
    assert!(past_end.is_complete());
    assert_eq!(past_end.end(), 5);
}

#[test]
fn serving_gate_protects_rate_slots_on_aggregate_refusal_and_prunes_windows()
-> Result<(), Box<dyn Error>> {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 3,
        max_bytes_per_window: 300,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 5,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 2,
    };

    let mut gate = ServingGate::new(owner_limits);
    let page_a = gate
        .serve_fetch(
            "owner-1",
            "share-a",
            "reader-1",
            &[100, 100],
            0,
            &share_limits,
            1_000,
        )
        .map_err(|refusal| format!("serve_fetch refused: {refusal:?}"))?;
    assert_eq!(page_a.objects, 2);
    assert_eq!(page_a.bytes, 200);
    assert_eq!(gate.owner_remaining_budget("owner-1", 1_000), (1, 100));
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &share_limits, 1_000),
        1
    );

    let agg_refusal = gate.serve_fetch(
        "owner-1",
        "share-b",
        "reader-1",
        &[150],
        0,
        &share_limits,
        1_100,
    );
    assert_eq!(agg_refusal, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(
        gate.remaining_requests("share-b", "reader-1", &share_limits, 1_100),
        2
    );

    let page_a2 = gate
        .serve_fetch(
            "owner-1",
            "share-a",
            "reader-1",
            &[50],
            0,
            &share_limits,
            1_200,
        )
        .map_err(|refusal| format!("serve_fetch refused: {refusal:?}"))?;
    assert_eq!(page_a2.objects, 1);
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &share_limits, 1_200),
        0
    );

    let rate_refusal = gate.serve_fetch(
        "owner-1",
        "share-a",
        "reader-1",
        &[10],
        0,
        &share_limits,
        1_500,
    );
    match rate_refusal {
        Err(refusal @ ServingRefusal::RateLimited { retry_after_ms }) => {
            assert!(refusal.is_rate_limited());
            assert_eq!(refusal.name(), "rate_limited");
            assert_eq!(refusal.retry_after_ms(), Some(RATE_WINDOW_MS - 500));
            assert_eq!(retry_after_ms, RATE_WINDOW_MS - 500);
        }
        other => return Err(format!("expected RateLimited, got {other:?}").into()),
    }

    gate.begin_owner_fetch("owner-1")
        .map_err(|refusal| format!("begin_owner_fetch refused: {refusal:?}"))?;
    gate.begin_owner_fetch("owner-1")
        .map_err(|refusal| format!("begin_owner_fetch refused: {refusal:?}"))?;
    assert_eq!(gate.owner_in_flight_count("owner-1"), 2);
    assert_eq!(
        gate.begin_owner_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );

    gate.prune(100_000);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 1);

    gate.end_owner_fetch("owner-1");
    gate.end_owner_fetch("owner-1");
    gate.end_owner_fetch("owner-1");
    assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

    gate.prune(100_000);
    assert_eq!(gate.tracked_owner_windows(), 0);

    Ok(())
}

#[test]
fn serving_limits_wire_vocabulary_roundtrip_and_strict_fields() -> Result<(), Box<dyn Error>> {
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.retry_after_ms(),
        None
    );

    let page = FetchPage {
        start: 0,
        objects: 2,
        bytes: 128,
        capped_by: Some(FetchCap::Bytes),
        resume_from: Some(2),
    };
    let page_json = serde_json::to_string(&page)?;
    let decoded_page: FetchPage = serde_json::from_str(&page_json)?;
    assert_eq!(decoded_page, page);

    let refusal = ServingRefusal::RateLimited {
        retry_after_ms: 4_200,
    };
    let refusal_json = serde_json::to_string(&refusal)?;
    let decoded_refusal: ServingRefusal = serde_json::from_str(&refusal_json)?;
    assert_eq!(decoded_refusal, refusal);

    let bad_share = r#"{"max_objects_per_fetch":10,"max_bytes_per_fetch":100,"max_requests_per_minute":5,"extra":1}"#;
    assert!(serde_json::from_str::<ShareServingLimits>(bad_share).is_err());

    let bad_owner = r#"{"max_objects_per_window":10,"max_bytes_per_window":100,"window_ms":1000,"max_concurrent_fetches":2,"extra":true}"#;
    assert!(serde_json::from_str::<OwnerAggregateLimits>(bad_owner).is_err());

    Ok(())
}
