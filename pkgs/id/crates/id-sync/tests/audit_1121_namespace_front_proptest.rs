//! Property-based tests for `id_sync::namespace_front` herd-proof resolver invariants.
//!
//! Covers `name_key` determinism, singleflight lead/wait coalescing, negative-cache
//! `Absent` suppression, refresh-ahead and offline `Staleness` / `is_current`
//! classification, and bounded binding capacity (`Refs #4406`, `Refs #25105`).

use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::Staleness;
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_name_key_deterministic_and_distinct(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(name_key(&a), name_key(&a));
        if a != b {
            prop_assert_ne!(name_key(&a), name_key(&b));
        }
    }

    #[test]
    fn proptest_singleflight_lead_wait_and_fresh_hit(
        hub in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        waiter_count in 1usize..=8usize,
        t0 in 1_000u64..100_000_000u64,
        ttl_ms in 10_000u64..600_000u64,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 16);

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
        prop_assert_eq!(front.in_flight(), 1);

        let completion = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);
        prop_assert_eq!(completion.waiters, expected_waiters);
        prop_assert_eq!(completion.answer.clone(), Answer::Found(value));
        prop_assert!(is_current(&completion.answer));
        prop_assert_eq!(front.in_flight(), 0);
        prop_assert_eq!(front.bindings(), 1);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("expected refresh_due for cached binding"));
        };
        prop_assert!(due >= t0);
        prop_assert!(due <= t0.saturating_add(ttl_ms));
        if due > t0 {
            prop_assert_eq!(front.lookup(&key, t0), Lookup::Fresh(value));
        }
    }

    #[test]
    fn proptest_negative_cache_absent_then_recovers_on_found(
        hub in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        t0_sec in 10u64..100_000u64,
        neg_ttl_sec in 2u64..120u64,
        value in any::<u64>(),
    ) {
        let key = name_key(&name);
        let t0 = t0_sec.saturating_mul(1_000);
        let neg_ttl_ms = neg_ttl_sec.saturating_mul(1_000);
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 16);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let comp = front.complete(&key, Fetched::NotFound { ttl_ms: neg_ttl_ms }, t0);
        prop_assert_eq!(comp.answer.clone(), Answer::NotFound);
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.bindings(), 0);

        prop_assert_eq!(front.lookup(&key, t0), Lookup::Absent);

        let after_expiry = t0.saturating_add(neg_ttl_ms).saturating_add(2_000);
        prop_assert_eq!(
            front.lookup(&key, after_expiry),
            Lookup::Fetch { serve: None }
        );
        let recovered = front.complete(
            &key,
            Fetched::Found {
                value,
                ttl_ms: 60_000,
            },
            after_expiry,
        );
        prop_assert_eq!(recovered.answer, Answer::Found(value));
        prop_assert_eq!(front.bindings(), 1);
    }

    #[test]
    fn proptest_offline_unavailable_staleness_classification(
        hub in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        value in any::<u64>(),
        t0 in 1_000u64..10_000_000u64,
        ttl_ms in 20_000u64..300_000u64,
        extra_stale_ms in 1u64..60_000u64,
    ) {
        let key = name_key(&name);
        let mut front: ResolverFront<u64> = ResolverFront::new(hub, 8);

        // Cold key unavailable -> Answer::Unknown (not current).
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let cold = front.complete(&key, Fetched::Unavailable, t0);
        prop_assert_eq!(cold.answer.clone(), Answer::Unknown);
        prop_assert!(!is_current(&cold.answer));

        // Seed verified binding at t0.
        prop_assert_eq!(front.lookup(&key, t0), Lookup::Fetch { serve: None });
        let _ = front.complete(&key, Fetched::Found { value, ttl_ms }, t0);

        let Some(due) = front.refresh_due(&key) else {
            return Err(TestCaseError::fail("expected refresh_due after Found"));
        };
        let expiry = t0.saturating_add(ttl_ms);

        // In refresh-ahead window before expiry -> serve Some(value), offline is WithinLease & current.
        if due < expiry {
            prop_assert_eq!(
                front.lookup(&key, due),
                Lookup::Fetch { serve: Some(value) }
            );
            let within = front.complete(&key, Fetched::Unavailable, due);
            prop_assert!(is_current(&within.answer));
            match within.answer {
                Answer::Offline(off) => {
                    prop_assert_eq!(off.value, value);
                    prop_assert_eq!(
                        off.staleness,
                        Staleness::WithinLease {
                            age_ms: due.saturating_sub(t0),
                        }
                    );
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Answer::Offline(WithinLease), got {other:?}"
                    )));
                }
            }
        }

        // Past expiry -> serve None, offline is Stale & not current.
        let past = expiry.saturating_add(extra_stale_ms);
        prop_assert_eq!(front.lookup(&key, past), Lookup::Fetch { serve: None });
        let stale = front.complete(&key, Fetched::Unavailable, past);
        prop_assert!(!is_current(&stale.answer));
        match stale.answer {
            Answer::Offline(off) => {
                prop_assert_eq!(off.value, value);
                prop_assert_eq!(
                    off.staleness,
                    Staleness::Stale {
                        age_ms: past.saturating_sub(t0),
                    }
                );
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Answer::Offline(Stale), got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn proptest_capacity_bound_holds_across_insertions(
        hub in any::<[u8; 32]>(),
        cap in 0usize..=8usize,
        count in 1usize..=24usize,
    ) {
        let effective_cap = cap.max(1);
        let mut front: ResolverFront<usize> = ResolverFront::new(hub, cap);
        for i in 0..count {
            let key = name_key(&i.to_le_bytes());
            let now = 1_000u64.saturating_add(u64::try_from(i).unwrap_or(u64::MAX).saturating_mul(10));
            let _ = front.lookup(&key, now);
            let _ = front.complete(
                &key,
                Fetched::Found {
                    value: i,
                    ttl_ms: 60_000,
                },
                now,
            );
            prop_assert!(front.bindings() <= effective_cap);
        }
        prop_assert_eq!(front.bindings(), count.min(effective_cap));
    }
}
