//! Property-based tests for `id_worlds::world_cache_pins`.

use std::collections::BTreeSet;

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pin_refusal_precedence_and_display_messages(
        quota in 1_u64..10_000,
        bytes in 1_u64..5_000,
        now in 1_000_u64..1_000_000,
        past_delta in 1_u64..1_000,
        future_delta in 0_u64..10_000,
    ) {
        let mut ledger = PinLedger::default();
        let until_past = now.saturating_sub(past_delta);
        let until_valid = now.saturating_add(future_delta);

        // TermInPast takes precedence even when pinner has no quota.
        let err_past = ledger.pin("alice", "k1", bytes, until_past, now);
        prop_assert_eq!(err_past.clone(), Err(PinRefusal::TermInPast));
        if let Err(reason) = err_past {
            prop_assert_eq!(reason.to_string(), "pin_term_in_past");
        }

        // Unset quota returns NoQuota.
        let err_no_quota = ledger.pin("alice", "k1", bytes, until_valid, now);
        prop_assert_eq!(err_no_quota.clone(), Err(PinRefusal::NoQuota));
        if let Err(reason) = err_no_quota {
            prop_assert_eq!(reason.to_string(), "pin_quota_none");
        }

        // Explicitly zero quota also returns NoQuota.
        ledger.set_quota("alice", 0);
        prop_assert_eq!(
            ledger.pin("alice", "k1", bytes, until_valid, now),
            Err(PinRefusal::NoQuota)
        );

        // HeldByAnother takes precedence over OverQuota.
        let fit_bytes = bytes.min(quota);
        ledger.set_quota("alice", quota);
        prop_assert_eq!(ledger.pin("alice", "k1", fit_bytes, until_valid, now), Ok(()));

        ledger.set_quota("bob", 1);
        let err_held = ledger.pin("bob", "k1", 5_000, until_valid, now);
        prop_assert_eq!(err_held.clone(), Err(PinRefusal::HeldByAnother("alice".to_owned())));
        if let Err(reason) = err_held {
            prop_assert_eq!(reason.to_string(), "pin_held: pinned by alice");
        }

        // OverQuota reports exact would_hold and leaves usage unchanged.
        let over_bytes = quota.saturating_add(1);
        let err_over = ledger.pin("alice", "k2", over_bytes, until_valid, now);
        let expected_would_hold = fit_bytes.saturating_add(over_bytes);
        prop_assert_eq!(
            err_over.clone(),
            Err(PinRefusal::OverQuota {
                would_hold: expected_would_hold,
                quota,
            })
        );
        if let Err(reason) = err_over {
            prop_assert!(reason.to_string().starts_with("pin_quota_exceeded:"));
        }
        prop_assert_eq!(ledger.usage("alice"), fit_bytes);
    }

    #[test]
    fn renewal_keeps_later_term_preserves_last_hit_and_updates_usage(
        quota in 1_000_u64..100_000,
        bytes1 in 0_u64..1_000,
        bytes2 in 0_u64..1_000,
        now1 in 100_u64..10_000,
        term1_delta in 0_u64..5_000,
        hit_ts in 0_u64..20_000,
        now2 in 100_u64..10_000,
        term2_delta in 0_u64..5_000,
    ) {
        let mut ledger = PinLedger::new(DEFAULT_PIN_GRACE_SECS);
        ledger.set_quota("alice", quota);

        let until1 = now1.saturating_add(term1_delta);
        let until2 = now2.saturating_add(term2_delta);

        prop_assert_eq!(ledger.pin("alice", "k", bytes1, until1, now1), Ok(()));
        ledger.note_hit("k", hit_ts);
        let expected_last_hit = now1.max(hit_ts);

        prop_assert_eq!(ledger.pin("alice", "k", bytes2, until2, now2), Ok(()));
        let Some(pin) = ledger.pin_of("k") else {
            return Err(TestCaseError::fail("renewed pin must exist"));
        };
        prop_assert_eq!(pin.pinner.as_str(), "alice");
        prop_assert_eq!(pin.bytes, bytes2);
        prop_assert_eq!(pin.until, until1.max(until2));
        prop_assert_eq!(pin.last_hit, expected_last_hit);
        prop_assert_eq!(ledger.usage("alice"), bytes2);
    }

    #[test]
    fn set_quota_demotes_coldest_first_and_isolates_other_pinners(
        entries in prop::collection::vec((1_u64..500, 0_u64..1_000), 1..12),
        bob_bytes in 1_u64..500,
        new_quota in 0_u64..2_000,
    ) {
        let mut ledger = PinLedger::new(DEFAULT_PIN_GRACE_SECS);
        let total_alice: u64 = entries.iter().map(|(b, _)| *b).fold(0, u64::saturating_add);
        ledger.set_quota("alice", total_alice.max(1));
        ledger.set_quota("bob", bob_bytes);

        prop_assert_eq!(ledger.pin("bob", "bob-key", bob_bytes, 10_000, 100), Ok(()));

        let mut expected_order: Vec<(u64, String, u64)> = Vec::new();
        for (idx, (bytes, hit_ts)) in entries.into_iter().enumerate() {
            let key = format!("a-{idx:02}");
            prop_assert_eq!(ledger.pin("alice", key.clone(), bytes, 10_000, 0), Ok(()));
            ledger.note_hit(&key, hit_ts);
            expected_order.push((hit_ts, key, bytes));
        }
        expected_order.sort();

        let demoted = ledger.set_quota("alice", new_quota);
        prop_assert!(ledger.usage("alice") <= new_quota);

        // Demoted keys must be an exact prefix of expected_order.
        prop_assert!(demoted.len() <= expected_order.len());
        for (pos, demoted_key) in demoted.iter().enumerate() {
            prop_assert_eq!(demoted_key.as_str(), expected_order[pos].1.as_str());
            prop_assert!(ledger.pin_of(demoted_key).is_none());
        }
        for (_, surviving_key, _) in expected_order.iter().skip(demoted.len()) {
            prop_assert!(ledger.pin_of(surviving_key).is_some());
        }

        // Bob's pin is completely untouched.
        prop_assert_eq!(ledger.usage("bob"), bob_bytes);
        prop_assert!(ledger.pin_of("bob-key").is_some());
    }

    #[test]
    fn grace_period_exemption_and_sweep_are_consistent_and_idempotent(
        grace_secs in 0_u64..10_000,
        terms in prop::collection::vec(0_u64..20_000, 1..15),
        sweep_now in 0_u64..35_000,
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        ledger.set_quota("alice", 1_000_000);

        let mut expected_exempt = BTreeSet::new();
        let mut expected_lapsed = BTreeSet::new();

        for (idx, until) in terms.into_iter().enumerate() {
            let key = format!("k-{idx:02}");
            prop_assert_eq!(ledger.pin("alice", key.clone(), 10, until, 0), Ok(()));
            let exempt = sweep_now <= until.saturating_add(grace_secs);
            prop_assert_eq!(ledger.is_exempt(&key, sweep_now), exempt);
            if exempt {
                expected_exempt.insert(key);
            } else {
                expected_lapsed.insert(key);
            }
        }

        prop_assert_eq!(ledger.lru_exempt(sweep_now), expected_exempt.clone());

        let swept: BTreeSet<String> = ledger.sweep(sweep_now).into_iter().collect();
        prop_assert_eq!(swept, expected_lapsed);
        prop_assert_eq!(ledger.lru_exempt(sweep_now), expected_exempt);

        // Immediate second sweep at the same timestamp is a no-op.
        prop_assert!(ledger.sweep(sweep_now).is_empty());
    }

    #[test]
    fn revoke_and_invalidate_account_for_removed_keys_exactly(
        sizes in prop::collection::vec(1_u64..1_000, 1..12),
        revoke_idx in 0_usize..12,
        invalidate_mask in prop::collection::vec(any::<bool>(), 1..12),
    ) {
        let mut ledger = PinLedger::new(DEFAULT_PIN_GRACE_SECS);
        let total: u64 = sizes.iter().copied().fold(0, u64::saturating_add);
        ledger.set_quota("alice", total.max(1));

        let mut present: Vec<(String, u64)> = Vec::new();
        for (idx, bytes) in sizes.into_iter().enumerate() {
            let key = format!("e-{idx:02}");
            prop_assert_eq!(ledger.pin("alice", key.clone(), bytes, 5_000, 0), Ok(()));
            present.push((key, bytes));
        }

        let r_idx = revoke_idx % present.len();
        let (revoked_key, revoked_bytes) = present.remove(r_idx);
        prop_assert!(ledger.revoke(&revoked_key));
        prop_assert!(!ledger.revoke(&revoked_key));
        let after_revoke: u64 = present.iter().map(|(_, b)| *b).fold(0, u64::saturating_add);
        prop_assert_eq!(ledger.usage("alice"), after_revoke);
        prop_assert_eq!(total.saturating_sub(revoked_bytes), after_revoke);

        let mut to_invalidate: Vec<String> = Vec::new();
        let mut expected_removed = 0_usize;
        let mut remaining_bytes = 0_u64;
        for (idx, (key, bytes)) in present.iter().enumerate() {
            let should_drop = invalidate_mask.get(idx % invalidate_mask.len()).copied().unwrap_or(false);
            if should_drop {
                to_invalidate.push(key.clone());
                // Duplicate entry tests that invalidate counts only actual removals.
                to_invalidate.push(key.clone());
                expected_removed += 1;
            } else {
                remaining_bytes = remaining_bytes.saturating_add(*bytes);
            }
        }
        to_invalidate.push("absent-key".to_owned());

        let refs: Vec<&str> = to_invalidate.iter().map(String::as_str).collect();
        let removed_count = ledger.invalidate(refs);
        prop_assert_eq!(removed_count, expected_removed);
        prop_assert_eq!(ledger.usage("alice"), remaining_bytes);
    }
}
