//! Cross-module property-based tests for `abuse_terms` and `metering_schedule`
//! (#4403, #25105).
//!
//! Covers:
//! - `RateTerms` and `AbuseTerms` validation boundaries (`1..=MAX_BURST`, `1..=MAX_WINDOW_SECS`)
//!   and `bucket_limits` / `chat_policy` consistency
//! - `WorkDimension::name` / `from_name` round-trip bijectivity
//! - `MeteringSchedule` TOML parsing, monotone pricing, unknown provider/dimension refusal,
//!   and `ScheduleHistory` strictly increasing version enforcement & repricing
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::metering_schedule::{
    MeteringError, MeteringSchedule, ScheduleHistory, WorkDimension, WorkSample,
};
use proptest::prelude::*;

const ALL_DIMS: [WorkDimension; 5] = [
    WorkDimension::RowsVisited,
    WorkDimension::BytesHashed,
    WorkDimension::FramesDecoded,
    WorkDimension::BytesRead,
    WorkDimension::BytesWritten,
];

#[test]
fn work_dimension_name_roundtrip_is_bijective() {
    for dim in ALL_DIMS {
        assert_eq!(WorkDimension::from_name(dim.name()), Some(dim));
    }
    assert_eq!(WorkDimension::from_name("not_a_dimension"), None);
}

proptest! {
    #[test]
    fn prop_abuse_terms_validation_boundaries(
        burst in 0u32..=(MAX_BURST + 50),
        window in 0u32..=(MAX_WINDOW_SECS + 50),
    ) {
        let rate = RateTerms::new(burst, window);
        let terms = AbuseTerms { chat: rate };
        let expect_ok = (1..=MAX_BURST).contains(&burst) && (1..=MAX_WINDOW_SECS).contains(&window);
        prop_assert_eq!(rate.validate().is_ok(), expect_ok);
        prop_assert_eq!(terms.validate().is_ok(), expect_ok);

        if expect_ok {
            let limits = rate.bucket_limits();
            prop_assert_eq!(limits.burst, burst);
            let _policy = terms.chat_policy();
        }
    }

    #[test]
    fn prop_metering_schedule_pricing_monotone_and_toml_roundtrip(
        version in 1u32..=100u32,
        rate_rows in 0u64..=10_000u64,
        rate_bytes in 0u64..=10_000u64,
        rows_a in 0u64..=1_000u64,
        rows_extra in 0u64..=1_000u64,
        bytes_a in 0u64..=1_000u64,
    ) {
        let sched = MeteringSchedule::new(version)
            .with_rate("query.run", WorkDimension::RowsVisited, rate_rows)
            .with_rate("query.run", WorkDimension::BytesRead, rate_bytes);

        let toml_text = format!(
            "version = {version}\n[providers.\"query.run\"]\nrows_visited = {rate_rows}\nbytes_read = {rate_bytes}\n"
        );
        let parsed = MeteringSchedule::from_toml(&toml_text).unwrap();
        prop_assert_eq!(parsed.version(), version);
        prop_assert_eq!(
            parsed.rate("query.run", WorkDimension::RowsVisited),
            Some(rate_rows)
        );
        prop_assert_eq!(
            parsed.rate("query.run", WorkDimension::BytesRead),
            Some(rate_bytes)
        );

        let sample_a = WorkSample::new(
            "query.run",
            [
                (WorkDimension::RowsVisited, rows_a),
                (WorkDimension::BytesRead, bytes_a),
            ],
        );
        let sample_b = WorkSample::new(
            "query.run",
            [
                (WorkDimension::RowsVisited, rows_a + rows_extra),
                (WorkDimension::BytesRead, bytes_a),
            ],
        );
        let priced_a = sched.price(&sample_a).unwrap();
        let priced_a_toml = parsed.price(&sample_a).unwrap();
        let priced_b = sched.price(&sample_b).unwrap();

        prop_assert_eq!(priced_a, priced_a_toml);
        prop_assert_eq!(priced_a.version, version);
        prop_assert!(priced_b.units >= priced_a.units);

        // Unknown provider and unknown dimension fail closed.
        let bad_provider = WorkSample::new("unknown.cap", [(WorkDimension::RowsVisited, 1)]);
        prop_assert!(matches!(
            sched.price(&bad_provider),
            Err(MeteringError::UnknownProvider(_))
        ));
        let bad_dim = WorkSample::new("query.run", [(WorkDimension::FramesDecoded, 1)]);
        prop_assert!(matches!(
            sched.price(&bad_dim),
            Err(MeteringError::UnknownDimension { .. })
        ));
    }

    #[test]
    fn prop_schedule_history_strictly_increasing_and_reprice(
        v1 in 1u32..=50u32,
        v_delta in 1u32..=50u32,
        r1 in 1u64..=5_000u64,
        r2 in 1u64..=5_000u64,
        work in 1u64..=500u64,
    ) {
        let v2 = v1 + v_delta;
        let s1 = MeteringSchedule::new(v1).with_rate("store.get", WorkDimension::BytesRead, r1);
        let s2 = MeteringSchedule::new(v2).with_rate("store.get", WorkDimension::BytesRead, r2);

        let mut history = ScheduleHistory::new();
        history.publish(s1.clone()).unwrap();
        // Publishing a non-increasing version is refused.
        prop_assert!(history.publish(MeteringSchedule::new(v1)).is_err());

        history.publish(s2.clone()).unwrap();
        prop_assert_eq!(history.current().unwrap().version(), v2);
        prop_assert_eq!(history.at(v1).unwrap().version(), v1);
        prop_assert_eq!(history.at(v2).unwrap().version(), v2);

        let sample = WorkSample::new("store.get", [(WorkDimension::BytesRead, work)]);
        let latest = history.price(&sample).unwrap();
        let historical = history.reprice(v1, &sample).unwrap();
        prop_assert_eq!(latest, s2.price(&sample).unwrap());
        prop_assert_eq!(historical, s1.price(&sample).unwrap());
    }
}
