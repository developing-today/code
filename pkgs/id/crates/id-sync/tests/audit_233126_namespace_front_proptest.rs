//! Property-based integration tests for [`id_sync::namespace_front`] (#22006).
//!
//! Run 91 audit (`seed 78e4a285a3e520db`, `base_sha b9ce4729d8783cc1bb806329f7558b2f11be7751`).
//! Verifies `name_key` determinism, singleflight herd coalescing and waiter ordering,
//! bounded binding eviction (including `max_bindings == 0` clamping), jittered refresh-ahead
//! and offline staleness transitions, `Found`/`NotFound` mutual exclusion, and `is_current`
//! semantics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::namespace_front::{
    Answer, Fetched, Lookup, ResolverFront, is_current, name_key,
};
use id_sync::namespace_refresh::{OfflineAnswer, Staleness, refresh_at};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_name_key_is_deterministic_and_separates_distinct_names(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn prop_singleflight_herd_coalescing_and_waiter_order(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        n_waiters in 0_usize..48,
        outcome_kind in 0_u8..3,
        val in any::<u32>(),
        ttl_ms in 1_000_u64..120_000,
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 16);
        let key = name_key(&raw_name);

        prop_assert_eq!(front.lookup(&key, 100), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(n_waiters);
        for step in 0..n_waiters {
            let t = 100_u64.saturating_add(u64::try_from(step).unwrap_or(0));
            match front.lookup(&key, t) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    if let Some(&prev) = expected_waiters.last() {
                        prop_assert!(waiter > prev);
                    }
                    expected_waiters.push(waiter);
                }
                other => prop_assert!(false, "expected Lookup::Wait, got {other:?}"),
            }
        }
        prop_assert_eq!(front.in_flight(), 1);

        let fetched = match outcome_kind {
            0 => Fetched::Found { value: val, ttl_ms },
            1 => Fetched::NotFound { ttl_ms },
            _ => Fetched::Unavailable,
        };
        let done = front.complete(&key, fetched, 200);
        prop_assert_eq!(done.waiters, expected_waiters);
        prop_assert_eq!(front.in_flight(), 0);

        match outcome_kind {
            0 => prop_assert_eq!(done.answer, Answer::Found(val)),
            1 => prop_assert_eq!(done.answer, Answer::NotFound),
            _ => prop_assert_eq!(done.answer, Answer::Unknown),
        }
    }

    #[test]
    fn prop_binding_capacity_bound_and_oldest_eviction(
        requester in any::<[u8; 32]>(),
        max_bindings in 0_usize..=8,
        count in 1_usize..24,
    ) {
        let cap = max_bindings.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(requester, max_bindings);
        let keys: Vec<[u8; 32]> = (0..count)
            .map(|i| name_key(&i.to_be_bytes()))
            .collect();

        for (idx, key) in keys.iter().enumerate() {
            let t = u64::try_from(idx).unwrap_or(0).saturating_mul(10);
            let _ = front.lookup(key, t);
            let _ = front.complete(
                key,
                Fetched::Found {
                    value: idx,
                    ttl_ms: 60_000,
                },
                t,
            );
            prop_assert!(front.bindings() <= cap);
        }

        let retained = count.min(cap);
        let evicted = count.saturating_sub(cap);
        prop_assert_eq!(front.bindings(), retained);

        for key in &keys[..evicted] {
            prop_assert!(front.refresh_due(key).is_none());
        }
        for key in &keys[evicted..] {
            prop_assert!(front.refresh_due(key).is_some());
        }
    }

    #[test]
    fn prop_refresh_ahead_and_offline_staleness_boundaries(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        verified_at in 0_u64..1_000_000,
        ttl_ms in 10_u64..500_000,
        value in any::<u32>(),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 4);
        let key = name_key(&raw_name);
        let expiry = verified_at.saturating_add(ttl_ms);

        let _ = front.lookup(&key, verified_at);
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, verified_at);

        let due = front.refresh_due(&key).unwrap();
        let expected_due = refresh_at(verified_at, ttl_ms, &requester, &key);
        prop_assert_eq!(due, expected_due);
        prop_assert!(due >= verified_at);
        prop_assert!(due < expiry);

        // Strictly before refresh_due: served as Fresh without starting a flight.
        if due > verified_at {
            prop_assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh(value));
            prop_assert_eq!(front.in_flight(), 0);
        }

        // At refresh_due (within lease): leader fetches while serving current binding,
        // and waiter joins the same flight while also receiving `serve: Some(value)`.
        prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(value) });
        match front.lookup(&key, due) {
            Lookup::Wait { serve, .. } => prop_assert_eq!(serve, Some(value)),
            other => prop_assert!(false, "expected Lookup::Wait with serve, got {other:?}"),
        }

        // Upstream unavailable before expiry => Offline(WithinLease) and is_current == true.
        let done_in_lease = front.complete(&key, Fetched::Unavailable, due);
        prop_assert_eq!(
            &done_in_lease.answer,
            &Answer::Offline(OfflineAnswer {
                value: value.clone(),
                staleness: Staleness::WithinLease {
                    age_ms: due.saturating_sub(verified_at),
                },
            })
        );
        prop_assert!(is_current(&done_in_lease.answer));

        // At or after expiry: lookup yields Fetch { serve: None } and Unavailable yields Stale.
        prop_assert_eq!(front.lookup(&key, expiry), Lookup::Fetch { serve: None });
        let done_stale = front.complete(&key, Fetched::Unavailable, expiry);
        prop_assert_eq!(
            &done_stale.answer,
            &Answer::Offline(OfflineAnswer {
                value,
                staleness: Staleness::Stale {
                    age_ms: expiry.saturating_sub(verified_at),
                },
            })
        );
        prop_assert!(!is_current(&done_stale.answer));
    }

    #[test]
    fn prop_found_and_not_found_transitions_are_mutually_exclusive(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..32),
        steps in prop::collection::vec((any::<bool>(), any::<u32>(), 2_000_u64..30_000), 1..20),
    ) {
        let mut front: ResolverFront<u32> = ResolverFront::new(requester, 4);
        let key = name_key(&raw_name);
        let mut now = 0_u64;

        for (is_found, val, ttl_ms) in steps {
            // Advance on whole-second boundaries to stay clear of sub-second quantization.
            now = now.saturating_add(1_000);
            if is_found {
                let done = front.complete(&key, Fetched::Found { value: val, ttl_ms }, now);
                prop_assert_eq!(done.answer, Answer::Found(val));
                prop_assert_eq!(front.bindings(), 1);
                prop_assert!(front.refresh_due(&key).is_some());
                prop_assert_eq!(front.lookup(&key, now), Lookup::Fresh(val));
            } else {
                let done = front.complete(&key, Fetched::NotFound { ttl_ms }, now);
                prop_assert_eq!(done.answer, Answer::NotFound);
                prop_assert_eq!(front.bindings(), 0);
                prop_assert!(front.refresh_due(&key).is_none());
                prop_assert_eq!(front.lookup(&key, now), Lookup::Absent);
            }
        }
    }

    #[test]
    fn prop_is_current_matches_answer_semantics(
        val in any::<u32>(),
        age_ms in any::<u64>(),
    ) {
        prop_assert!(is_current(&Answer::Found(val)));
        prop_assert!(is_current::<u32>(&Answer::NotFound));
        prop_assert!(is_current(&Answer::Offline(OfflineAnswer {
            value: val,
            staleness: Staleness::WithinLease { age_ms },
        })), "within-lease offline answer is current");
        prop_assert!(!is_current(&Answer::Offline(OfflineAnswer {
            value: val,
            staleness: Staleness::Stale { age_ms },
        })), "stale offline answer is not current");
        prop_assert!(!is_current::<u32>(&Answer::Unknown));
    }
}
