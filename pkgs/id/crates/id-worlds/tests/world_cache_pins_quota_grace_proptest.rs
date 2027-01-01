//! Property-based tests for `id_worlds::world_cache_pins` quotas, cold-first demotion, grace periods, and invalidation.

use std::collections::BTreeSet;

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pin_quota_and_term_refusal_invariants(
        quota in 1_u64..10_000,
        bytes in 1_u64..5_000,
        now in 10_u64..100_000,
        past_delta in 1_u64..10,
    ) {
        let mut ledger = PinLedger::default();
        prop_assert_eq!(ledger.usage("alice"), 0);

        // Term in the past is always refused first.
        let past_err = ledger.pin("alice", "k1", bytes, now - past_delta, now);
        prop_assert_eq!(past_err, Err(PinRefusal::TermInPast));
        prop_assert!(!PinRefusal::TermInPast.to_string().is_empty());

        // Missing quota (or zero quota) is refused with NoQuota.
        let no_quota_err = ledger.pin("alice", "k1", bytes, now + 100, now);
        prop_assert_eq!(no_quota_err, Err(PinRefusal::NoQuota));
        prop_assert!(!PinRefusal::NoQuota.to_string().is_empty());

        let _ = ledger.set_quota("alice", 0);
        prop_assert_eq!(
            ledger.pin("alice", "k1", bytes, now + 100, now),
            Err(PinRefusal::NoQuota)
        );

        // Over-quota pin is refused without mutating usage.
        let _ = ledger.set_quota("alice", quota);
        let too_big = quota.saturating_add(1);
        let over_err = ledger.pin("alice", "k_big", too_big, now + 100, now);
        prop_assert_eq!(
            over_err,
            Err(PinRefusal::OverQuota {
                would_hold: too_big,
                quota,
            })
        );
        prop_assert_eq!(ledger.usage("alice"), 0);

        // Valid pin owned by alice cannot be stolen by bob.
        let fit_bytes = bytes.min(quota);
        prop_assert!(ledger.pin("alice", "shared_key", fit_bytes, now + 100, now).is_ok());
        let _ = ledger.set_quota("bob", quota);
        let held_err = ledger.pin("bob", "shared_key", fit_bytes, now + 100, now);
        prop_assert_eq!(held_err, Err(PinRefusal::HeldByAnother("alice".to_string())));
        prop_assert_eq!(ledger.usage("alice"), fit_bytes);
        prop_assert_eq!(ledger.usage("bob"), 0);
    }

    #[test]
    fn renewal_keeps_later_term_preserves_last_hit_and_tracks_usage(
        b1 in 1_u64..1_000,
        b2 in 1_u64..1_000,
        now in 100_u64..10_000,
        t1_off in 10_u64..500,
        t2_off in 1_u64..1_000,
        hit_off in 0_u64..50,
    ) {
        let mut ledger = PinLedger::new(DEFAULT_PIN_GRACE_SECS);
        let _ = ledger.set_quota("alice", 10_000);

        let term1 = now.saturating_add(t1_off);
        prop_assert!(ledger.pin("alice", "k", b1, term1, now).is_ok());
        prop_assert_eq!(ledger.usage("alice"), b1);

        let hit_time = now.saturating_add(hit_off);
        ledger.note_hit("k", hit_time);
        // Earlier hit timestamp must not rewind last_hit.
        ledger.note_hit("k", now.saturating_sub(1));

        // A renewal must still be valid when submitted. A stale request
        // leaves the retained term, hit time, and quota charge untouched.
        let renewal_time = now.saturating_add(5);
        let term2 = now.saturating_add(t2_off);
        let result = ledger.pin("alice", "k", b2, term2, renewal_time);
        if term2 < renewal_time {
            prop_assert_eq!(result, Err(PinRefusal::TermInPast));
            prop_assert_eq!(ledger.usage("alice"), b1);
            prop_assert_eq!(
                ledger.pin_of("k").map(|pin| (pin.pinner.as_str(), pin.bytes, pin.until, pin.last_hit)),
                Some(("alice", b1, term1, hit_time))
            );
            // Equality is a valid term, including after a rejected attempt.
            prop_assert_eq!(ledger.pin("alice", "k", b2, renewal_time, renewal_time), Ok(()));
        } else {
            prop_assert_eq!(result, Ok(()));
        }
        prop_assert_eq!(ledger.usage("alice"), b2);

        if let Some(pin) = ledger.pin_of("k") {
            prop_assert_eq!(pin.pinner.as_str(), "alice");
            prop_assert_eq!(pin.bytes, b2);
            prop_assert_eq!(pin.until, term1.max(term2));
            prop_assert_eq!(pin.last_hit, hit_time);
        } else {
            prop_assert!(false, "renewed pin must still exist");
        }
    }

    #[test]
    fn set_quota_demotes_coldest_first_until_usage_fits(
        sizes in prop::collection::vec(10_u64..500, 2..8),
        new_quota in 0_u64..2_000,
    ) {
        let mut ledger = PinLedger::new(60);
        let _ = ledger.set_quota("alice", 100_000);
        let _ = ledger.set_quota("bob", 100_000);
        prop_assert!(ledger.pin("bob", "bob_key", 250, 1_000, 10).is_ok());

        for (idx, &sz) in sizes.iter().enumerate() {
            let key = format!("k{idx}");
            let ts = u64::try_from(idx).unwrap_or(0).saturating_add(10);
            prop_assert!(ledger.pin("alice", key, sz, 1_000, ts).is_ok());
        }

        let demoted = ledger.set_quota("alice", new_quota);
        prop_assert!(ledger.usage("alice") <= new_quota);
        // Bob's pin must remain untouched.
        prop_assert_eq!(ledger.usage("bob"), 250);
        prop_assert!(ledger.pin_of("bob_key").is_some());

        // Demoted keys must be a prefix of k0, k1, ... because last_hit increases with idx.
        for (i, dkey) in demoted.iter().enumerate() {
            let expected_key = format!("k{i}");
            prop_assert_eq!(dkey.as_str(), expected_key.as_str());
            prop_assert!(ledger.pin_of(dkey).is_none());
        }
    }

    #[test]
    fn grace_exemption_sweep_revoke_and_invalidate_invariants(
        grace in 0_u64..1_000,
        term_a in 100_u64..2_000,
        term_b in 100_u64..2_000,
        sweep_now in 100_u64..4_000,
    ) {
        let mut ledger = PinLedger::new(grace);
        let _ = ledger.set_quota("alice", 10_000);

        prop_assert!(ledger.pin("alice", "ka", 100, term_a, 50).is_ok());
        prop_assert!(ledger.pin("alice", "kb", 200, term_b, 50).is_ok());
        prop_assert!(ledger.pin("alice", "kc", 300, u64::MAX, 50).is_ok());

        let expected_a = sweep_now <= term_a.saturating_add(grace);
        let expected_b = sweep_now <= term_b.saturating_add(grace);
        prop_assert_eq!(ledger.is_exempt("ka", sweep_now), expected_a);
        prop_assert_eq!(ledger.is_exempt("kb", sweep_now), expected_b);
        prop_assert!(ledger.is_exempt("kc", sweep_now));

        let exempt_before = ledger.lru_exempt(sweep_now);
        let swept = ledger.sweep(sweep_now);
        let swept_set: BTreeSet<String> = swept.into_iter().collect();

        for k in &swept_set {
            prop_assert!(!exempt_before.contains(k));
            prop_assert!(ledger.pin_of(k).is_none());
        }
        prop_assert_eq!(ledger.lru_exempt(sweep_now), exempt_before);

        // Revoke removes kc unconditionally despite term == u64::MAX.
        prop_assert!(ledger.revoke("kc"));
        prop_assert!(!ledger.revoke("kc"));

        // Invalidate drops all remaining named keys regardless of term.
        let remaining_count = usize::from(ledger.pin_of("ka").is_some())
            + usize::from(ledger.pin_of("kb").is_some());
        let dropped = ledger.invalidate(["ka", "kb", "nonexistent"]);
        prop_assert_eq!(dropped, remaining_count);
        prop_assert_eq!(ledger.usage("alice"), 0);
    }
}
