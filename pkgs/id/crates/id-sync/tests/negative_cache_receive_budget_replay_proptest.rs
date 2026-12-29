//! Property-based tests for `negative_cache`, `receive_budget`, and `replay`
//! in `id-sync`.
//!
//! Covers:
//! - `NegativeResolutionCache` insert/contains TTL boundary semantics (`now < expires`
//!   vs. `now >= expires`) and `MAX_NEGATIVE_CACHE_BYTES` cap.
//! - `ReceiveBudget` accounting conservation (`remaining_objects` / `remaining_bytes`),
//!   exact pause classification (`ReceivePause::ObjectLimit` vs `ByteLimit`),
//!   atomic refusal (failed `accept` mutates neither counter), and
//!   `ReceiveHeadroomMetrics` accumulation.
//! - `replay::ALPN` constant check.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::replay::ALPN as REPLAY_ALPN;
use proptest::prelude::*;

#[test]
fn negative_cache_and_replay_constants_match_contract() {
    assert_eq!(MAX_NEGATIVE_CACHE_BYTES, 16 * 1024 * 1024);
    assert_eq!(REPLAY_ALPN, b"/id/replay/1");
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn negative_cache_respects_ttl_boundaries(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        now in 1_000_u64..100_000_u64,
        ttl in 1_u64..3_600_u64,
    ) {
        prop_assume!(key != other_key);
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));
        prop_assert!(!cache.contains(&other_key, now));
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

        // At or past expiry, contains returns false.
        prop_assert!(!cache.contains(&key, now + ttl));
    }

    #[test]
    fn receive_budget_conserves_allowance_and_refuses_atomically(
        max_objects in 1_u64..64_u64,
        max_bytes in 64_u64..4_096_u64,
        units in proptest::collection::vec((1_u64..16_u64, 1_u64..1_024_u64), 1..20),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut used_objs = 0_u64;
        let mut used_bytes = 0_u64;

        for (objs, bytes) in units {
            let rem_objs_before = budget.remaining_objects();
            let rem_bytes_before = budget.remaining_bytes();
            let res = budget.accept_recorded(objs, bytes, &mut metrics);

            if objs > rem_objs_before {
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget.remaining_objects(), rem_objs_before);
                prop_assert_eq!(budget.remaining_bytes(), rem_bytes_before);
            } else if bytes > rem_bytes_before {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget.remaining_objects(), rem_objs_before);
                prop_assert_eq!(budget.remaining_bytes(), rem_bytes_before);
            } else {
                prop_assert!(res.is_ok());
                used_objs += objs;
                used_bytes += bytes;
                prop_assert_eq!(budget.remaining_objects(), max_objects - used_objs);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - used_bytes);
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(
            snap.total_pauses(),
            snap.receive_pause_count(ReceivePause::ObjectLimit)
                + snap.receive_pause_count(ReceivePause::ByteLimit)
        );
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }
}
