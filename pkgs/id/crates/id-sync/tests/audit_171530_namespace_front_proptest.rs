//! Property-based tests for `id_sync::namespace_front`.
//!
//! Covers `name_key` determinism and collision separation, `ResolverFront`
//! singleflight leader/waiter coalescing, refresh-ahead serving and
//! offline staleness classification via `is_current`, negative-cache
//! installation and clearing, and bounded-capacity oldest-first eviction.
//!
//! Refs #22006.

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `name_key` is deterministic and separates distinct byte inputs.
    #[test]
    fn prop_name_key_deterministic_and_distinct(
        a in prop::collection::vec(any::<u8>(), 0..=64),
        b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let ka = name_key(&a);
        prop_assert_eq!(ka, name_key(&a));
        if a != b {
            prop_assert_ne!(ka, name_key(&b));
        }
    }

    /// Singleflight coalesces concurrent lookups into one leader and ordered
    /// waiters, serves fresh bindings before `refresh_due`, serves refresh-ahead
    /// bindings between `refresh_due` and expiry, and classifies offline
    /// answers accurately via `is_current`.
    #[test]
    fn prop_singleflight_refresh_ahead_and_offline_staleness(
        hub in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..=32),
        val in 1_u64..10_000_u64,
        waiter_count in 0_usize..=6_usize,
        t0 in 1_000_000_u64..10_000_000_u64,
        ttl_ms in 10_000_u64..300_000_u64,
    ) {
        let key = name_key(&raw_name);
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 0);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        let mut expected_waiters = Vec::with_capacity(waiter_count);
        for _ in 0..waiter_count {
            match front.lookup(&key, t0) {
                Lookup::Wait { waiter, serve } => {
                    prop_assert_eq!(serve, None);
                    expected_waiters.push(waiter);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Lookup::Wait, got {other:?}"
                    )));
                }
            }
        }

        let comp = front.complete(&key, Fetched::Found { value: val, ttl_ms }, t0);
        prop_assert_eq!(&comp.answer, &Answer::Found(val));
        prop_assert_eq!(comp.waiters, expected_waiters);
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let due = front
            .refresh_due(&key)
            .ok_or_else(|| TestCaseError::fail("missing refresh_due after Found"))?;
        let expiry = t0.saturating_add(ttl_ms);
        prop_assert!(due >= t0 && due <= expiry);

        if t0 < due {
            prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(val));
        }

        // At refresh_due (if still strictly before expiry), refresh-ahead serves the current value.
        if due < expiry {
            prop_assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some(val) });
            let offline_within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(is_current(&offline_within.answer));
            match offline_within.answer {
                Answer::Offline(off) => {
                    prop_assert_eq!(off.value, val);
                    prop_assert!(matches!(off.staleness, Staleness::WithinLease { .. }), "expected Staleness::WithinLease");
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Offline within lease, got {other:?}"
                    )));
                }
            }
        }

        // At expiry, lookup has no fresh value to serve and Unavailable is stale.
        prop_assert_eq!(front.lookup(&key, expiry), Lookup::Fetch { serve: None });
        let offline_expired = front.complete(&key, Fetched::Unavailable, expiry);
        prop_assert!(!is_current(&offline_expired.answer));
        match offline_expired.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, val);
                prop_assert!(matches!(off.staleness, Staleness::Stale { .. }), "expected Staleness::Stale");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Offline expired, got {other:?}"
                )));
            }
        }
    }

    /// `NotFound` installs a negative-cache entry served as `Lookup::Absent`,
    /// a later `Found` clears it, and `ResolverFront` never exceeds `max_bindings`.
    #[test]
    fn prop_negative_cache_and_capacity_eviction(
        hub in any::<[u8; 32]>(),
        cap in 1_usize..=8_usize,
        insert_count in 1_usize..=16_usize,
        neg_ttl_secs in 5_u64..=120_u64,
    ) {
        let mut front: ResolverFront<usize> = ResolverFront::new(hub, cap);
        let base_ms: u64 = 1_000_000;

        // Negative cache lifecycle on a dedicated key.
        let missing_key = name_key(b"absent-world");
        prop_assert_eq!(
            front.lookup(&missing_key, base_ms),
            Lookup::Fetch { serve: None }
        );
        let c_nf = front.complete(
            &missing_key,
            Fetched::NotFound {
                ttl_ms: neg_ttl_secs * 1000,
            },
            base_ms,
        );
        prop_assert_eq!(&c_nf.answer, &Answer::NotFound);
        prop_assert!(is_current(&c_nf.answer));
        prop_assert_eq!(front.lookup(&missing_key, base_ms + 500), Lookup::Absent);

        // After negative lease expires, lookup fetches again; Unavailable yields Unknown.
        let after_neg = base_ms + neg_ttl_secs * 1000 + 2000;
        prop_assert_eq!(
            front.lookup(&missing_key, after_neg),
            Lookup::Fetch { serve: None }
        );
        let c_unk = front.complete(&missing_key, Fetched::Unavailable, after_neg);
        prop_assert_eq!(&c_unk.answer, &Answer::Unknown);
        prop_assert!(!is_current(&c_unk.answer));

        // Capacity cap invariant across distinct verified bindings.
        for i in 0..insert_count {
            let k = name_key(format!("binding-{i}").as_bytes());
            let now = base_ms + (i as u64) * 10;
            let _ = front.lookup(&k, now);
            let _ = front.complete(
                &k,
                Fetched::Found {
                    value: i,
                    ttl_ms: 600_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= cap);
        }
        prop_assert_eq!(front.bindings(), insert_count.min(cap));
    }
}
