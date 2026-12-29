//! Property-based audit tests for `#8794` unique-key JSON gating on `id-sync`
//! peer wire types (run 20261226-121901).
//!
//! `id_sync::checked_json::from_slice_unique` is a `pub(crate)` thin wrapper
//! over `id_core::json_unique::from_slice_without_duplicate_keys`. This suite
//! exercises that exact contract against public `id_sync::serving_limits` wire
//! types (`ShareServingLimits`, `OwnerAggregateLimits`, `FetchPage`, and
//! `ServingRefusal`) for boundary round-trips, duplicate-key rejection at both
//! top-level and nested object depth, `deny_unknown_fields` enforcement, and
//! panic-free rejection of truncated or invalid UTF-8 inputs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::serving_limits::{
    FetchCap, FetchPage, OwnerAggregateLimits, ServingRefusal, ShareServingLimits,
};
use proptest::prelude::*;

fn boundary_u64_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()]
}

fn boundary_u32_strategy() -> impl Strategy<Value = u32> {
    prop_oneof![Just(0_u32), Just(1_u32), Just(u32::MAX), any::<u32>()]
}

fn fetch_cap_strategy() -> impl Strategy<Value = FetchCap> {
    prop_oneof![Just(FetchCap::Objects), Just(FetchCap::Bytes)]
}

fn serving_refusal_strategy() -> impl Strategy<Value = ServingRefusal> {
    prop_oneof![
        boundary_u64_strategy()
            .prop_map(|retry_after_ms| ServingRefusal::RateLimited { retry_after_ms }),
        Just(ServingRefusal::OwnerAggregateExceeded),
        Just(ServingRefusal::OwnerConcurrencyExceeded),
    ]
}

proptest! {
    /// `ShareServingLimits` and `OwnerAggregateLimits` round-trip losslessly
    /// across full `u64`/`u32` boundary values, while any duplicated key is
    /// refused and named in the error.
    #[test]
    fn serving_limits_and_owner_aggregate_unique_json_round_trip_and_dup_rejection(
        max_objects_per_fetch in boundary_u64_strategy(),
        max_bytes_per_fetch in boundary_u64_strategy(),
        max_requests_per_minute in boundary_u32_strategy(),
        max_objects_per_window in boundary_u64_strategy(),
        max_bytes_per_window in boundary_u64_strategy(),
        window_ms in boundary_u64_strategy(),
        max_concurrent_fetches in boundary_u32_strategy(),
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch,
            max_bytes_per_fetch,
            max_requests_per_minute,
        };
        let share_bytes = serde_json::to_vec(&share_limits).unwrap();
        let share_decoded: ShareServingLimits =
            from_slice_without_duplicate_keys(&share_bytes).unwrap();
        prop_assert_eq!(share_decoded, share_limits);

        let dup_share = format!(
            "{{\"max_objects_per_fetch\":{max_objects_per_fetch},\
              \"max_objects_per_fetch\":{max_objects_per_fetch},\
              \"max_bytes_per_fetch\":{max_bytes_per_fetch},\
              \"max_requests_per_minute\":{max_requests_per_minute}}}"
        );
        let share_err =
            from_slice_without_duplicate_keys::<ShareServingLimits>(dup_share.as_bytes())
                .unwrap_err();
        prop_assert!(format!("{share_err:#}").contains("max_objects_per_fetch"), "share error names the field");

        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window,
            max_bytes_per_window,
            window_ms,
            max_concurrent_fetches,
        };
        let owner_bytes = serde_json::to_vec(&owner_limits).unwrap();
        let owner_decoded: OwnerAggregateLimits =
            from_slice_without_duplicate_keys(&owner_bytes).unwrap();
        prop_assert_eq!(owner_decoded, owner_limits);

        let dup_owner = format!(
            "{{\"max_objects_per_window\":{max_objects_per_window},\
              \"max_bytes_per_window\":{max_bytes_per_window},\
              \"window_ms\":{window_ms},\
              \"window_ms\":{window_ms},\
              \"max_concurrent_fetches\":{max_concurrent_fetches}}}"
        );
        let owner_err =
            from_slice_without_duplicate_keys::<OwnerAggregateLimits>(dup_owner.as_bytes())
                .unwrap_err();
        prop_assert!(format!("{owner_err:#}").contains("window_ms"), "owner error names the field");
    }

    /// `FetchPage` and `ServingRefusal` round-trip through unique-key JSON
    /// decode, and nested duplicate keys (such as repeated `retry_after_ms`
    /// inside `rate_limited`) are refused by name.
    #[test]
    fn fetch_page_and_serving_refusal_round_trip_and_nested_dup_rejection(
        start in boundary_u64_strategy(),
        objects in boundary_u64_strategy(),
        bytes in boundary_u64_strategy(),
        capped_by in prop::option::of(fetch_cap_strategy()),
        resume_from in prop::option::of(boundary_u64_strategy()),
        refusal in serving_refusal_strategy(),
        retry_a in boundary_u64_strategy(),
        retry_b in boundary_u64_strategy(),
    ) {
        let page = FetchPage {
            start,
            objects,
            bytes,
            capped_by,
            resume_from,
        };
        let page_bytes = serde_json::to_vec(&page).unwrap();
        let page_decoded: FetchPage = from_slice_without_duplicate_keys(&page_bytes).unwrap();
        prop_assert_eq!(page_decoded, page);

        let refusal_bytes = serde_json::to_vec(&refusal).unwrap();
        let refusal_decoded: ServingRefusal =
            from_slice_without_duplicate_keys(&refusal_bytes).unwrap();
        prop_assert_eq!(refusal_decoded, refusal);

        let nested_dup = format!(
            "{{\"rate_limited\":{{\"retry_after_ms\":{retry_a},\"retry_after_ms\":{retry_b}}}}}"
        );
        let err = from_slice_without_duplicate_keys::<ServingRefusal>(nested_dup.as_bytes())
            .unwrap_err();
        prop_assert!(format!("{err:#}").contains("retry_after_ms"), "refusal error names the field");
    }

    /// Unknown fields, truncated JSON prefixes, and invalid UTF-8 bytes are
    /// always rejected cleanly without panicking.
    #[test]
    fn unknown_fields_truncation_and_invalid_utf8_rejected(
        extra_key in "[a-z][a-z0-9_]{1,12}",
        extra_val in any::<u64>(),
        bad_byte in 0x80_u8..=0xFF_u8,
        cut_ratio in 0_usize..=99_usize,
    ) {
        let known = [
            "max_objects_per_fetch",
            "max_bytes_per_fetch",
            "max_requests_per_minute",
        ];
        if !known.contains(&extra_key.as_str()) {
            let with_unknown = format!(
                "{{\"max_objects_per_fetch\":1,\
                  \"max_bytes_per_fetch\":1,\
                  \"max_requests_per_minute\":1,\
                  \"{extra_key}\":{extra_val}}}"
            );
            prop_assert!(
                from_slice_without_duplicate_keys::<ShareServingLimits>(with_unknown.as_bytes())
                    .is_err()
            );
        }

        let valid = serde_json::to_vec(&ShareServingLimits::v1_defaults()).unwrap();
        let cut = (valid.len() * cut_ratio) / 100;
        prop_assert!(cut < valid.len());
        prop_assert!(from_slice_without_duplicate_keys::<ShareServingLimits>(&valid[..cut]).is_err());

        let mut bad_utf8 = br#"{"max_objects_per_fetch":1,"#.to_vec();
        bad_utf8.push(bad_byte);
        bad_utf8.extend_from_slice(br#"}"#);
        prop_assert!(from_slice_without_duplicate_keys::<ShareServingLimits>(&bad_utf8).is_err());
    }
}
