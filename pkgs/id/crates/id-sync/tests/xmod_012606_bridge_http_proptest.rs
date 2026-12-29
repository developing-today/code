//! Property-based tests for `id_sync::bridge_http`.
//!
//! Covers `HttpResponse::header` case-insensitive lookup, `B02SnapshotPublisher`
//! TTL boundary validation and initial refresh-due invariants, `log_poll_max`
//! clamping/monotonicity/overflow safety, and `PullPosition` conversions and
//! JSON serde round-tripping.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::{BridgeLimits, Head};
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse,
    MAX_LOG_POLL, PullPosition, log_poll_max,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn http_response_header_lookup_is_ascii_case_insensitive(
        status in 100u16..=599,
        name in "[A-Za-z][A-Za-z0-9-]{0,20}",
        val in "[A-Za-z0-9_./:=+-]{0,32}",
        other_name in "[A-Za-z][A-Za-z0-9-]{0,20}",
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assume!(!name.eq_ignore_ascii_case(&other_name));
        let resp = HttpResponse {
            status,
            headers: vec![(name.clone(), val.clone())],
            body,
        };
        prop_assert_eq!(resp.header(&name), Some(val.as_str()));
        prop_assert_eq!(resp.header(&name.to_ascii_lowercase()), Some(val.as_str()));
        prop_assert_eq!(resp.header(&name.to_ascii_uppercase()), Some(val.as_str()));
        prop_assert_eq!(resp.header(&other_name), None);
    }

    #[test]
    fn b02_snapshot_publisher_validates_ttl_bounds_and_initial_refresh_state(
        valid_ttl in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        excess in 1u64..=1_000_000,
        now_ms in any::<u64>(),
    ) {
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS.saturating_add(excess)).is_err());

        let pub_custom = B02SnapshotPublisher::new(valid_ttl).expect("valid TTL accepted");
        prop_assert_eq!(pub_custom.refresh_due_at_ms(), None);
        prop_assert!(pub_custom.refresh_due(now_ms));

        let pub_default = B02SnapshotPublisher::with_default_ttl();
        let pub_explicit = B02SnapshotPublisher::new(B02_SNAPSHOT_DEFAULT_TTL_MS)
            .expect("default TTL accepted");
        prop_assert_eq!(pub_default, pub_explicit);
    }

    #[test]
    fn log_poll_max_is_bounded_monotone_and_overflow_safe(
        max_event_bytes in 0usize..=10_000_000,
        resp_a in 0usize..=100_000_000,
        resp_b in 0usize..=100_000_000,
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let lo = resp_a.min(resp_b);
        let hi = resp_a.max(resp_b);

        let poll_lo = log_poll_max(&limits, lo);
        let poll_hi = log_poll_max(&limits, hi);

        prop_assert!((1..=MAX_LOG_POLL).contains(&poll_lo));
        prop_assert!((1..=MAX_LOG_POLL).contains(&poll_hi));
        prop_assert!(poll_lo <= poll_hi);

        let extreme = log_poll_max(
            &BridgeLimits {
                max_event_bytes: usize::MAX,
                ..limits
            },
            usize::MAX,
        );
        prop_assert!((1..=MAX_LOG_POLL).contains(&extreme));
    }

    #[test]
    fn pull_position_from_head_and_serde_round_trips(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head_hash in prop::option::of("[0-9a-f]{64}"),
    ) {
        let head = Head {
            author: author.clone(),
            next_seq,
            head: head_hash,
        };
        let pos = PullPosition::from(&head);
        prop_assert_eq!(&pos.author, &author);
        prop_assert_eq!(pos.next_seq, next_seq);

        let json = serde_json::to_string(&pos).expect("PullPosition serializes");
        let parsed: PullPosition = serde_json::from_str(&json).expect("PullPosition deserializes");
        prop_assert_eq!(parsed, pos);
    }
}
