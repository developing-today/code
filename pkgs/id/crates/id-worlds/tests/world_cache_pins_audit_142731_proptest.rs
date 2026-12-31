//! Property-based and boundary audit tests for [`id_worlds::world_cache_pins`].
//!
//! Covers:
//! - Quota accounting and exact refusal precedence (`TermInPast` > `NoQuota` >
//!   `HeldByAnother` > `OverQuota`);
//! - Monotonic renewal terms (`until.max`), `last_hit` preservation, and
//!   monotonic `note_hit`;
//! - Coldest-first `(last_hit, key)` demotion ordering, minimality, and
//!   cross-pinner isolation in [`PinLedger::set_quota`];
//! - Saturating grace-window boundaries, `is_exempt` / `lru_exempt` agreement,
//!   and [`PinLedger::sweep`] idempotence;
//! - Hard-eviction `invalidate` / `revoke` semantics, `PinRefusal` formatting,
//!   zero-byte pins under `set_quota(_, 0)`, and pre-sweep expiry accounting.

use std::collections::BTreeSet;

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_quota_accounting_and_refusal_precedence(
        quota in 1u64..10_000,
        b1 in 1u64..5_000,
        b2 in 1u64..5_000,
        now in 1u64..10_000,
        term_delta in 0u64..10_000,
    ) {
        let until = now.saturating_add(term_delta);
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", quota);

        // TermInPast takes precedence even when pinner has no quota.
        prop_assert_eq!(
            ledger.pin("no-quota", "k1", 1, now.saturating_sub(1), now),
            Err(PinRefusal::TermInPast)
        );

        let first = b1.min(quota);
        prop_assert_eq!(ledger.pin("alice", "k1", first, until, now), Ok(()));
        prop_assert_eq!(ledger.usage("alice"), first);

        // NoQuota takes precedence over HeldByAnother.
        prop_assert_eq!(
            ledger.pin("no-quota", "k1", 1, until, now),
            Err(PinRefusal::NoQuota)
        );

        // HeldByAnother takes precedence over OverQuota when bob has a small non-zero quota.
        ledger.set_quota("bob", 1);
        prop_assert_eq!(
            ledger.pin("bob", "k1", 999_999, until, now),
            Err(PinRefusal::HeldByAnother("alice".to_owned()))
        );

        // OverQuota check on a second distinct key for alice.
        let expected_total = first.saturating_add(b2);
        let res = ledger.pin("alice", "k2", b2, until, now);
        if expected_total > quota {
            prop_assert_eq!(
                res,
                Err(PinRefusal::OverQuota {
                    would_hold: expected_total,
                    quota,
                })
            );
            prop_assert_eq!(ledger.usage("alice"), first);
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(ledger.usage("alice"), expected_total);
        }
        prop_assert!(ledger.usage("alice") <= quota);
    }

    #[test]
    fn prop_renewal_keeps_max_term_preserves_last_hit_and_recounts_bytes(
        bytes_1 in 1u64..5_000,
        bytes_2 in 1u64..5_000,
        now_1 in 0u64..10_000,
        delta_1 in 0u64..10_000,
        now_step in 0u64..5_000,
        delta_2 in 0u64..10_000,
        hit_1 in 0u64..20_000,
        hit_2 in 0u64..20_000,
    ) {
        let until_1 = now_1.saturating_add(delta_1);
        let now_2 = now_1.saturating_add(now_step);
        let until_2 = now_2.saturating_add(delta_2);
        let quota = bytes_1.max(bytes_2);

        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", quota);
        prop_assert_eq!(ledger.pin("alice", "world-a", bytes_1, until_1, now_1), Ok(()));

        ledger.note_hit("world-a", hit_1);
        ledger.note_hit("world-a", hit_2);
        let expected_hit = now_1.max(hit_1).max(hit_2);

        prop_assert_eq!(ledger.pin("alice", "world-a", bytes_2, until_2, now_2), Ok(()));

        let Some(pin) = ledger.pin_of("world-a") else {
            return Err(TestCaseError::fail("renewed pin missing from ledger"));
        };
        prop_assert_eq!(pin.pinner.as_str(), "alice");
        prop_assert_eq!(pin.bytes, bytes_2);
        prop_assert_eq!(pin.until, until_1.max(until_2));
        prop_assert_eq!(pin.last_hit, expected_hit);
        prop_assert_eq!(ledger.usage("alice"), bytes_2);
    }

    #[test]
    fn prop_set_quota_demotes_coldest_first_minimally_and_isolates_pinners(
        h0 in 0u64..500,
        h1 in 0u64..500,
        h2 in 0u64..500,
        h3 in 0u64..500,
        s0 in 1u64..500,
        s1 in 1u64..500,
        s2 in 1u64..500,
        s3 in 1u64..500,
        new_quota in 0u64..2_200,
    ) {
        let mut ledger = PinLedger::default();
        let total = s0
            .saturating_add(s1)
            .saturating_add(s2)
            .saturating_add(s3);
        ledger.set_quota("alice", total);
        ledger.set_quota("bob", 1_000);

        let entries = [
            ("k0", s0, h0),
            ("k1", s1, h1),
            ("k2", s2, h2),
            ("k3", s3, h3),
        ];
        for (k, sz, hit) in entries {
            prop_assert_eq!(ledger.pin("alice", k, sz, 10_000, 0), Ok(()));
            ledger.note_hit(k, hit);
        }
        prop_assert_eq!(ledger.pin("bob", "bob-pin", 250, 10_000, 0), Ok(()));

        let mut expected_order: Vec<(u64, &str, u64)> = entries
            .iter()
            .map(|(k, sz, hit)| (*hit, *k, *sz))
            .collect();
        expected_order.sort();

        let demoted = ledger.set_quota("alice", new_quota);

        // Bob's pins and usage are completely isolated from Alice's quota cut.
        prop_assert_eq!(ledger.usage("bob"), 250);
        prop_assert!(ledger.pin_of("bob-pin").is_some());

        // Alice's remaining usage fits within new_quota.
        prop_assert!(ledger.usage("alice") <= new_quota);

        // Demoted keys must be an exact prefix of the coldest-first (last_hit, key) ordering.
        prop_assert!(demoted.len() <= expected_order.len());
        for (idx, key) in demoted.iter().enumerate() {
            let Some((_, expected_key, _)) = expected_order.get(idx) else {
                return Err(TestCaseError::fail("demoted index out of bounds"));
            };
            prop_assert_eq!(key.as_str(), *expected_key);
            prop_assert!(ledger.pin_of(key).is_none());
        }

        // Minimality: if at least one key was demoted, restoring the last demoted key
        // would have exceeded new_quota.
        if let Some(last_idx) = demoted.len().checked_sub(1) {
            let Some((_, _, last_bytes)) = expected_order.get(last_idx) else {
                return Err(TestCaseError::fail("last demoted entry missing"));
            };
            prop_assert!(ledger.usage("alice").saturating_add(*last_bytes) > new_quota);
        }
    }

    #[test]
    fn prop_grace_boundary_lru_exempt_agreement_and_sweep_idempotence(
        grace in prop_oneof![Just(0u64), 1u64..10_000, Just(DEFAULT_PIN_GRACE_SECS), Just(u64::MAX)],
        until_a in prop_oneof![0u64..10_000, Just(u64::MAX - 5), Just(u64::MAX)],
        until_b in prop_oneof![0u64..10_000, Just(u64::MAX - 5), Just(u64::MAX)],
        now in prop_oneof![0u64..25_000, Just(u64::MAX - 1), Just(u64::MAX)],
    ) {
        let mut ledger = PinLedger::new(grace);
        ledger.set_quota("alice", 1_000);
        prop_assert_eq!(ledger.pin("alice", "a", 10, until_a, 0), Ok(()));
        prop_assert_eq!(ledger.pin("alice", "b", 20, until_b, 0), Ok(()));

        let exempt_set = ledger.lru_exempt(now);
        for (k, u) in [("a", until_a), ("b", until_b)] {
            let expected_exempt = now <= u.saturating_add(grace);
            prop_assert_eq!(ledger.is_exempt(k, now), expected_exempt);
            prop_assert_eq!(exempt_set.contains(k), expected_exempt);
        }

        let swept = ledger.sweep(now);
        let swept_set: BTreeSet<String> = swept.into_iter().collect();
        for k in ["a", "b"] {
            if exempt_set.contains(k) {
                prop_assert!(!swept_set.contains(k));
                prop_assert!(ledger.pin_of(k).is_some());
            } else {
                prop_assert!(swept_set.contains(k));
                prop_assert!(ledger.pin_of(k).is_none());
            }
        }

        // Sweeping again at the same timestamp is idempotent.
        prop_assert!(ledger.sweep(now).is_empty());
    }
}

#[test]
fn boundary_invalidation_revocation_far_future_and_refusal_display() -> Result<(), String> {
    let mut ledger = PinLedger::default();
    ledger.set_quota("alice", 100);
    ledger
        .pin("alice", "k1", 40, u64::MAX, 0)
        .map_err(|err| format!("unexpected pin refusal: {err}"))?;
    ledger
        .pin("alice", "k2", 60, u64::MAX, 0)
        .map_err(|err| format!("unexpected pin refusal: {err}"))?;

    if !ledger.is_exempt("k1", u64::MAX) || !ledger.sweep(u64::MAX).is_empty() {
        return Err("expected u64::MAX term to remain exempt without overflow".to_owned());
    }

    // Duplicate and missing keys in invalidate count only actually evicted pins.
    let removed = ledger.invalidate(["k1", "k1", "missing"]);
    if removed != 1 || ledger.pin_of("k1").is_some() || ledger.usage("alice") != 60 {
        return Err(format!(
            "unexpected invalidate result: removed={removed}, usage={}",
            ledger.usage("alice")
        ));
    }

    if !ledger.revoke("k2") || ledger.revoke("k2") || ledger.usage("alice") != 0 {
        return Err("expected revoke to succeed once and zero usage".to_owned());
    }

    // Verify Display output for all PinRefusal variants.
    let samples = [
        (PinRefusal::NoQuota, "pin_quota_none"),
        (
            PinRefusal::OverQuota {
                would_hold: 120,
                quota: 100,
            },
            "pin_quota_exceeded",
        ),
        (PinRefusal::HeldByAnother("alice".to_owned()), "pin_held"),
        (PinRefusal::TermInPast, "pin_term_in_past"),
    ];
    for (err, prefix) in samples {
        let rendered = format!("{err}");
        if !rendered.starts_with(prefix) {
            return Err(format!(
                "expected Display for {err:?} to start with {prefix:?}, got {rendered:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn boundary_zero_byte_pin_and_expired_pin_before_sweep() -> Result<(), String> {
    let mut ledger = PinLedger::new(10);
    ledger.set_quota("alice", 100);
    ledger.set_quota("bob", 100);

    // Zero-byte pin is permitted while quota > 0, and survives set_quota("alice", 0)
    // because usage == 0 <= 0 breaks the demotion loop immediately.
    ledger
        .pin("alice", "zero", 0, 50, 0)
        .map_err(|err| format!("zero-byte pin unexpectedly refused: {err}"))?;
    let demoted = ledger.set_quota("alice", 0);
    if !demoted.is_empty() || ledger.pin_of("zero").is_none() {
        return Err("expected zero-byte pin to remain undemoted under set_quota(0)".to_owned());
    }

    // Restore alice's quota and pin a non-zero key that expires at t=60 (term 50 + grace 10).
    ledger.set_quota("alice", 100);
    ledger
        .pin("alice", "expiring", 80, 50, 0)
        .map_err(|err| format!("expiring pin unexpectedly refused: {err}"))?;

    // At t=61, the pin is no longer LRU-exempt, yet still consumes usage and blocks bob
    // until sweep(61) removes it.
    if ledger.is_exempt("expiring", 61) || ledger.lru_exempt(61).contains("expiring") {
        return Err("expected expiring pin to be non-exempt past grace".to_owned());
    }
    if ledger.usage("alice") != 80 {
        return Err("expected pre-sweep usage to include expired pin".to_owned());
    }
    if ledger.pin("bob", "expiring", 10, 100, 61)
        != Err(PinRefusal::HeldByAnother("alice".to_owned()))
    {
        return Err("expected pre-sweep expired pin to still return HeldByAnother".to_owned());
    }

    let swept = ledger.sweep(61);
    if swept.len() != 2 || ledger.usage("alice") != 0 {
        return Err(format!(
            "expected sweep(61) to evict both expired pins, got {swept:?}"
        ));
    }
    ledger
        .pin("bob", "expiring", 10, 100, 61)
        .map_err(|err| format!("expected bob to pin after sweep, got {err}"))?;
    Ok(())
}
