//! Property-based integration tests for [`id_worlds::world_cache_pins`].
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world_cache_pins.rs`
//! (run `20261228-235151`, `Refs #20785`).
//!
//! Exercises the Tier 2 compiled-world cache pin ledger:
//! - Refusal precedence (`TermInPast` > `NoQuota` > `HeldByAnother` > `OverQuota`)
//!   and atomicity (no ledger mutation on error);
//! - Same-pinner renewal keeping the later term, preserving `last_hit`, and
//!   replacing billed byte usage without double-counting;
//! - Monotonic `note_hit` timestamps;
//! - `set_quota` coldest-first `(last_hit, key)` demotion ordering and
//!   cross-pinner isolation;
//! - Grace-period boundary (`until.saturating_add(grace_secs)`), `is_exempt` /
//!   `lru_exempt` parity, and `sweep` idempotence;
//! - `revoke` and `invalidate` hard-eviction semantics over active pins.

use std::collections::BTreeSet;
use std::error::Error;

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, Pin, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    /// Refusal checks run in strict order (`TermInPast`, `NoQuota`, `HeldByAnother`,
    /// `OverQuota`) and never mutate the ledger when returning `Err`.
    #[test]
    fn refusal_precedence_and_no_mutation_on_error(
        now in 1u64..=1_000_000u64,
        past_delta in 1u64..=10_000u64,
        quota in 1u64..=100_000u64,
        extra in 1u64..=50_000u64,
    ) {
        let mut ledger = PinLedger::default();
        let past_until = now.saturating_sub(past_delta);
        prop_assume!(past_until < now);

        // TermInPast beats NoQuota even before any quota is set.
        let before = ledger.clone();
        prop_assert_eq!(
            ledger.pin("unregistered", "k1", 10, past_until, now),
            Err(PinRefusal::TermInPast)
        );
        prop_assert_eq!(&ledger, &before);

        // NoQuota when pinner has no entry or quota == 0.
        prop_assert_eq!(
            ledger.pin("unregistered", "k1", 10, now, now),
            Err(PinRefusal::NoQuota)
        );
        ledger.set_quota("zero", 0);
        prop_assert_eq!(
            ledger.pin("zero", "k1", 10, now, now),
            Err(PinRefusal::NoQuota)
        );

        // HeldByAnother beats OverQuota for a competing pinner.
        ledger.set_quota("alice", quota);
        ledger.set_quota("bob", 1);
        prop_assert_eq!(ledger.pin("alice", "shared", quota, now, now), Ok(()));
        let snap = ledger.clone();
        prop_assert_eq!(
            ledger.pin("bob", "shared", 10_000, now, now),
            Err(PinRefusal::HeldByAnother("alice".to_owned()))
        );
        prop_assert_eq!(&ledger, &snap);

        // OverQuota reports exact would_hold and quota without mutating state.
        let over = quota.saturating_add(extra);
        prop_assert_eq!(
            ledger.pin("alice", "other", extra, now, now),
            Err(PinRefusal::OverQuota {
                would_hold: over,
                quota,
            })
        );
        prop_assert_eq!(&ledger, &snap);
    }

    /// Renewing an existing pin keeps `max(old_until, new_until)`, preserves
    /// `last_hit` (updated monotonically by `note_hit`), and replaces billed bytes.
    #[test]
    fn renewal_keeps_later_term_preserves_last_hit_and_replaces_bytes(
        quota in 10u64..=100_000u64,
        b1_frac in 1u64..=100u64,
        b2_frac in 1u64..=100u64,
        t1 in 100u64..=50_000u64,
        hit_ts in 0u64..=100_000u64,
        u1_add in 0u64..=10_000u64,
        u2_add in 0u64..=10_000u64,
        t2_add in 0u64..=5_000u64,
    ) {
        let b1 = (quota / 100).max(1).saturating_mul(b1_frac).min(quota);
        let b2 = (quota / 100).max(1).saturating_mul(b2_frac).min(quota);
        let u1 = t1.saturating_add(u1_add);
        let t2 = t1.saturating_add(t2_add);
        let u2 = t2.saturating_add(u2_add);

        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", quota);
        prop_assert_eq!(ledger.pin("alice", "k", b1, u1, t1), Ok(()));
        prop_assert_eq!(ledger.usage("alice"), b1);

        ledger.note_hit("k", hit_ts);
        let expected_hit = t1.max(hit_ts);

        prop_assert_eq!(ledger.pin("alice", "k", b2, u2, t2), Ok(()));
        prop_assert_eq!(ledger.usage("alice"), b2);
        prop_assert_eq!(
            ledger.pin_of("k"),
            Some(&Pin {
                pinner: "alice".to_owned(),
                bytes: b2,
                until: u1.max(u2),
                last_hit: expected_hit,
            })
        );
    }

    /// Lowering a pinner's quota demotes that pinner's pins in ascending
    /// `(last_hit, key)` order until `usage <= new_quota`, leaving other
    /// pinners completely untouched.
    #[test]
    fn set_quota_demotes_coldest_first_and_isolates_other_pinners(
        entries in proptest::collection::vec((1u64..=500u64, 0u64..=10_000u64), 1..=12),
        bob_bytes in 1u64..=500u64,
        cut_ratio in 0u64..=100u64,
    ) {
        let mut ledger = PinLedger::default();
        let total_alice: u64 = entries.iter().map(|(b, _)| *b).fold(0, u64::saturating_add);
        ledger.set_quota("alice", total_alice);
        ledger.set_quota("bob", bob_bytes);
        prop_assert_eq!(ledger.pin("bob", "bob-pin", bob_bytes, 1_000, 100), Ok(()));

        let mut order_before: Vec<(u64, String)> = Vec::with_capacity(entries.len());
        for (idx, (bytes, hit_ts)) in entries.iter().enumerate() {
            let key = format!("k-{idx:02}");
            prop_assert_eq!(ledger.pin("alice", key.clone(), *bytes, 20_000, 0), Ok(()));
            ledger.note_hit(&key, *hit_ts);
            order_before.push((*hit_ts, key));
        }
        order_before.sort();

        let new_quota = total_alice.saturating_mul(cut_ratio) / 100;
        let demoted = ledger.set_quota("alice", new_quota);

        // Bob is untouched; Alice fits the new quota.
        prop_assert_eq!(ledger.usage("bob"), bob_bytes);
        prop_assert!(ledger.pin_of("bob-pin").is_some());
        prop_assert!(ledger.usage("alice") <= new_quota);

        // Demoted keys are an exact prefix of the coldest-first sorted order.
        let expected_prefix: Vec<String> = order_before
            .iter()
            .take(demoted.len())
            .map(|(_, k)| k.clone())
            .collect();
        prop_assert_eq!(&demoted, &expected_prefix);
        for key in &demoted {
            prop_assert!(ledger.pin_of(key).is_none());
        }
        for (_, key) in order_before.iter().skip(demoted.len()) {
            prop_assert!(ledger.pin_of(key).is_some());
        }
    }

    /// `is_exempt`, `lru_exempt`, and `sweep` agree on the inclusive grace
    /// boundary `until.saturating_add(grace_secs)` (including `u64::MAX` saturation),
    /// and `sweep` is idempotent.
    #[test]
    fn grace_boundary_exemption_and_sweep_idempotence(
        grace_secs in prop_oneof![
            0u64..=10_000u64,
            Just(DEFAULT_PIN_GRACE_SECS),
            Just(u64::MAX),
        ],
        until in prop_oneof![
            0u64..=100_000u64,
            (u64::MAX - 100)..=u64::MAX,
        ],
        probe_offset in -10i64..=10i64,
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        ledger.set_quota("alice", 100);
        prop_assert_eq!(ledger.pin("alice", "k", 42, until, 0), Ok(()));

        let deadline = until.saturating_add(grace_secs);
        let probe = if probe_offset >= 0 {
            deadline.saturating_add(probe_offset.unsigned_abs())
        } else {
            deadline.saturating_sub(probe_offset.unsigned_abs())
        };

        let expected_exempt = probe <= deadline;
        prop_assert_eq!(ledger.is_exempt("k", probe), expected_exempt);
        let exempt_set = ledger.lru_exempt(probe);
        prop_assert_eq!(exempt_set.contains("k"), expected_exempt);

        let swept = ledger.sweep(probe);
        if expected_exempt {
            prop_assert!(swept.is_empty());
            prop_assert!(ledger.pin_of("k").is_some());
            prop_assert_eq!(ledger.usage("alice"), 42);
        } else {
            prop_assert_eq!(swept, vec!["k".to_owned()]);
            prop_assert!(ledger.pin_of("k").is_none());
            prop_assert_eq!(ledger.usage("alice"), 0);
        }
        // Second sweep at the same timestamp is always a no-op.
        prop_assert!(ledger.sweep(probe).is_empty());
    }

    /// `revoke` and `invalidate` remove active pins regardless of term and
    /// immediately reclaim billed quota usage and `lru_exempt` membership.
    #[test]
    fn revoke_and_invalidate_override_active_term_and_reclaim_usage(
        keys_count in 1usize..=8,
        bytes in 1u64..=1_000u64,
        revoke_idx in 0usize..8,
    ) {
        let mut ledger = PinLedger::default();
        let total = bytes.saturating_mul(u64::try_from(keys_count).unwrap_or(8));
        ledger.set_quota("alice", total);

        let keys: Vec<String> = (0..keys_count).map(|i| format!("entry-{i}")).collect();
        for key in &keys {
            prop_assert_eq!(ledger.pin("alice", key.clone(), bytes, 10_000, 100), Ok(()));
        }

        let target_idx = revoke_idx % keys_count;
        if let Some(target_key) = keys.get(target_idx) {
            prop_assert!(ledger.revoke(target_key));
            prop_assert!(!ledger.revoke(target_key));
            prop_assert!(ledger.pin_of(target_key).is_none());
        }

        // Invalidate remaining keys (plus duplicates and an absent key).
        let mut batch: Vec<&str> = keys.iter().map(String::as_str).collect();
        if let Some(first) = keys.first() {
            batch.push(first.as_str());
        }
        batch.push("never-pinned");
        let removed = ledger.invalidate(batch);
        prop_assert_eq!(removed, keys_count - 1);
        prop_assert_eq!(ledger.usage("alice"), 0);
        prop_assert_eq!(ledger.lru_exempt(100), BTreeSet::new());
    }
}

#[test]
fn defaults_and_pin_refusal_display_error_invariants() {
    assert_eq!(DEFAULT_PIN_GRACE_SECS, 30 * 24 * 60 * 60);
    assert_eq!(PinLedger::default(), PinLedger::new(DEFAULT_PIN_GRACE_SECS));

    let cases: [(PinRefusal, &str); 4] = [
        (PinRefusal::NoQuota, "pin_quota_none"),
        (
            PinRefusal::OverQuota {
                would_hold: 150,
                quota: 100,
            },
            "pin_quota_exceeded: 150 bytes against 100",
        ),
        (
            PinRefusal::HeldByAnother("bob".to_owned()),
            "pin_held: pinned by bob",
        ),
        (PinRefusal::TermInPast, "pin_term_in_past"),
    ];
    for (refusal, expected) in cases {
        let err: &dyn Error = &refusal;
        assert_eq!(format!("{err}"), expected);
        assert!(err.source().is_none());
    }
}
