//! Property-based tests for `id_worlds::world_cache_pins` quota accounting,
//! renewal term monotonicity, coldest-first quota-cut demotion, grace-window
//! sweeps, and admin/cache invalidation (`src/world_cache_pins.rs`, Refs #20785).

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(String::from)
}

proptest! {
    #[test]
    fn pin_quota_enforcement_and_renewal_keeps_later_term(
        pinner in arb_id(),
        key in arb_id(),
        quota in 1u64..100_000,
        bytes in 1u64..50_000,
        now in 0u64..1_000_000,
        term_a in 0u64..10_000,
        term_b in 0u64..10_000,
    ) {
        prop_assert!(DEFAULT_PIN_GRACE_SECS > 0);
        let mut ledger = PinLedger::default();
        prop_assert!(ledger.set_quota(pinner.clone(), quota).is_empty());

        let until_a = now.saturating_add(term_a);
        let res = ledger.pin(&pinner, key.clone(), bytes, until_a, now);
        if bytes > quota {
            prop_assert_eq!(
                res,
                Err(PinRefusal::OverQuota {
                    would_hold: bytes,
                    quota,
                })
            );
            prop_assert_eq!(ledger.usage(&pinner), 0);
            prop_assert!(ledger.pin_of(&key).is_none());
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(ledger.usage(&pinner), bytes);

            // Renewing with an earlier or later term keeps the max(until_a, until_b)
            // without double-charging usage.
            let until_b = now.saturating_add(term_b);
            prop_assert_eq!(ledger.pin(&pinner, key.clone(), bytes, until_b, now), Ok(()));
            prop_assert_eq!(ledger.usage(&pinner), bytes);
            let pin = match ledger.pin_of(&key) {
                Some(p) => p,
                None => return Err(TestCaseError::fail("expected pin to remain present")),
            };
            prop_assert_eq!(pin.until, until_a.max(until_b));
        }
    }

    #[test]
    fn pin_refuses_past_term_no_quota_and_other_owner(
        pinner_a in arb_id(),
        pinner_b in arb_id(),
        key in arb_id(),
        now in 1u64..1_000_000,
        delta in 1u64..1000,
    ) {
        prop_assume!(pinner_a != pinner_b);
        let mut ledger = PinLedger::new(60);

        // No quota set -> NoQuota.
        prop_assert_eq!(
            ledger.pin(&pinner_a, key.clone(), 10, now, now),
            Err(PinRefusal::NoQuota)
        );
        // Zero quota -> NoQuota.
        ledger.set_quota(pinner_a.clone(), 0);
        prop_assert_eq!(
            ledger.pin(&pinner_a, key.clone(), 10, now, now),
            Err(PinRefusal::NoQuota)
        );

        ledger.set_quota(pinner_a.clone(), 100);
        ledger.set_quota(pinner_b.clone(), 100);

        // Term in past -> TermInPast.
        let past = now.saturating_sub(delta);
        if past < now {
            prop_assert_eq!(
                ledger.pin(&pinner_a, key.clone(), 10, past, now),
                Err(PinRefusal::TermInPast)
            );
        }

        // Held by another pinner -> HeldByAnother.
        prop_assert_eq!(ledger.pin(&pinner_a, key.clone(), 10, now, now), Ok(()));
        prop_assert_eq!(
            ledger.pin(&pinner_b, key, 10, now, now),
            Err(PinRefusal::HeldByAnother(pinner_a))
        );
    }

    #[test]
    fn quota_cut_demotes_coldest_pins_first_until_usage_fits(
        pinner in arb_id(),
        sizes in prop::collection::vec(10u64..500, 3..8),
        base_hit in 100u64..10_000,
        cut_ratio_pct in 0u64..100,
    ) {
        let total: u64 = sizes.iter().copied().fold(0, u64::saturating_add);
        let mut ledger = PinLedger::new(60);
        ledger.set_quota(pinner.clone(), total);

        for (idx, sz) in sizes.iter().copied().enumerate() {
            let key = format!("k{idx:02}");
            let hit_time = base_hit.saturating_add(u64::try_from(idx).unwrap_or(0).saturating_mul(10));
            prop_assert_eq!(
                ledger.pin(&pinner, key.clone(), sz, base_hit.saturating_add(1_000), base_hit),
                Ok(())
            );
            ledger.note_hit(&key, hit_time);
        }
        prop_assert_eq!(ledger.usage(&pinner), total);

        let new_quota = total.saturating_mul(cut_ratio_pct) / 100;
        let demoted = ledger.set_quota(pinner.clone(), new_quota);
        prop_assert!(ledger.usage(&pinner) <= new_quota);

        // Coldest pins (k00, k01, ...) must be demoted in strictly increasing last_hit order.
        for (pos, key) in demoted.iter().enumerate() {
            prop_assert_eq!(key, &format!("k{pos:02}"));
            prop_assert!(ledger.pin_of(key).is_none());
        }
    }

    #[test]
    fn grace_boundary_sweep_revoke_and_invalidate_invariants(
        pinner in arb_id(),
        grace_secs in 0u64..10_000,
        now in 0u64..1_000_000,
        term_len in 0u64..10_000,
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        ledger.set_quota(pinner.clone(), 1_000);

        let until = now.saturating_add(term_len);
        prop_assert_eq!(ledger.pin(&pinner, "alpha", 100, until, now), Ok(()));
        prop_assert_eq!(ledger.pin(&pinner, "beta", 100, until, now), Ok(()));
        prop_assert_eq!(ledger.pin(&pinner, "gamma", 100, until, now), Ok(()));

        // Exact end of grace period is still exempt.
        let grace_end = until.saturating_add(grace_secs);
        prop_assert!(ledger.is_exempt("alpha", grace_end));
        prop_assert!(ledger.lru_exempt(grace_end).contains("alpha"));

        // Admin revoke drops immediately regardless of term.
        prop_assert!(ledger.revoke("beta"));
        prop_assert!(!ledger.revoke("beta"));
        prop_assert!(!ledger.is_exempt("beta", now));

        // Cache hard-invalidation drops specified keys and counts only present ones.
        let dropped = ledger.invalidate(["gamma", "nonexistent"]);
        prop_assert_eq!(dropped, 1);
        prop_assert!(ledger.pin_of("gamma").is_none());

        // One second past grace_end, sweep demotes alpha.
        let past_grace = grace_end.saturating_add(1);
        if past_grace > grace_end {
            prop_assert!(!ledger.is_exempt("alpha", past_grace));
            let swept = ledger.sweep(past_grace);
            prop_assert_eq!(swept, vec!["alpha".to_owned()]);
            prop_assert_eq!(ledger.usage(&pinner), 0);
        }
    }
}

proptest! {
    #[test]
    fn note_hit_is_monotonic_against_older_timestamps(
        pinner in "[a-z]{2,8}",
        key in "[a-z0-9_-]{1,16}",
        bytes in 1_u64..128,
        t0 in 10_u64..10_000,
        older_delta in 1_u64..10,
        newer_delta in 1_u64..100,
    ) {
        let mut ledger = PinLedger::new(60);
        ledger.set_quota(&pinner, bytes.saturating_mul(2));
        prop_assert_eq!(
            ledger.pin(&pinner, key.clone(), bytes, t0.saturating_add(500), t0),
            Ok(()),
        );
        let newer = t0.saturating_add(newer_delta);
        ledger.note_hit(&key, newer);
        ledger.note_hit(&key, t0.saturating_sub(older_delta));
        if let Some(pin) = ledger.pin_of(&key) {
            prop_assert_eq!(pin.last_hit, newer);
        } else {
            prop_assert!(false, "expected pin to remain present after note_hit");
        }
    }

    #[test]
    fn lowering_quota_to_zero_demotes_all_pins(
        pinner in "[a-z]{2,8}",
        keys in prop::collection::btree_set("[a-z0-9]{2,8}", 1..8),
        bytes in 1_u64..64,
        now in 0_u64..1000,
    ) {
        let mut ledger = PinLedger::new(60);
        let count = u64::try_from(keys.len()).unwrap_or(u64::MAX);
        ledger.set_quota(&pinner, count.saturating_mul(bytes));
        for key in &keys {
            prop_assert_eq!(
                ledger.pin(&pinner, key.clone(), bytes, now.saturating_add(30), now),
                Ok(()),
            );
        }
        let demoted = ledger.set_quota(&pinner, 0);
        prop_assert_eq!(demoted.len(), keys.len());
        prop_assert_eq!(ledger.usage(&pinner), 0);
    }
}
