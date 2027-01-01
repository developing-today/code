//! Property-based edge-case tests for [`id_worlds::world_cache_pins`].
//!
//! Exercises quota and ownership refusal gates, renewal single-billing and monotonic
//! term/hit invariants, coldest-first quota demotion with cross-pinner isolation,
//! saturating grace-period boundaries including `u64::MAX`, and hard `revoke`/`invalidate`.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pin_refusal_gates_precedence_and_display_leave_state_unchanged(
        quota in 1u64..=10_000,
        held_bytes in 1u64..=5_000,
        extra_bytes in 1u64..=10_000,
        now in 1u64..=1_000_000,
        past_delta in 1u64..=1_000,
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", quota);
        ledger.set_quota("bob", quota);
        ledger.set_quota("zero", 0);

        let past_until = now.saturating_sub(past_delta);
        prop_assume!(past_until < now);

        // TermInPast takes precedence even when pinner has no quota.
        let past_err = ledger.pin("unknown", "k-past", 10, past_until, now);
        prop_assert_eq!(past_err, Err(PinRefusal::TermInPast));
        prop_assert_eq!(PinRefusal::TermInPast.to_string(), "pin_term_in_past");

        // Unknown and zero-quota pinners are refused with NoQuota.
        prop_assert_eq!(
            ledger.pin("unknown", "k-noq", 1, now, now),
            Err(PinRefusal::NoQuota)
        );
        prop_assert_eq!(
            ledger.pin("zero", "k-zero", 1, now, now),
            Err(PinRefusal::NoQuota)
        );
        prop_assert_eq!(PinRefusal::NoQuota.to_string(), "pin_quota_none");

        // Valid pin succeeds when held_bytes <= quota.
        let initial_bytes = held_bytes.min(quota);
        prop_assert_eq!(ledger.pin("alice", "k-held", initial_bytes, now, now), Ok(()));

        // Another pinner cannot take an already-held key.
        let held_err = ledger.pin("bob", "k-held", 1, now, now);
        prop_assert_eq!(held_err, Err(PinRefusal::HeldByAnother("alice".to_owned())));
        prop_assert_eq!(
            PinRefusal::HeldByAnother("alice".to_owned()).to_string(),
            "pin_held: pinned by alice"
        );
        prop_assert_eq!(ledger.usage("bob"), 0);

        // Exceeding quota returns exact would_hold and quota without mutating state.
        let over_bytes = quota.saturating_sub(initial_bytes).saturating_add(extra_bytes);
        let expected_would_hold = initial_bytes.saturating_add(over_bytes);
        prop_assume!(expected_would_hold > quota);
        let over_err = ledger.pin("alice", "k-over", over_bytes, now, now);
        prop_assert_eq!(
            over_err,
            Err(PinRefusal::OverQuota {
                would_hold: expected_would_hold,
                quota,
            })
        );
        prop_assert_eq!(
            PinRefusal::OverQuota {
                would_hold: expected_would_hold,
                quota,
            }
            .to_string(),
            format!("pin_quota_exceeded: {expected_would_hold} bytes against {quota}")
        );
        prop_assert_eq!(ledger.usage("alice"), initial_bytes);
        prop_assert!(ledger.pin_of("k-over").is_none());
    }

    #[test]
    fn renewal_is_single_billed_keeps_later_term_and_preserves_last_hit(
        quota in 1u64..=100_000,
        bytes1 in 0u64..=100_000,
        bytes2 in 0u64..=100_000,
        now1 in 0u64..=1_000_000,
        term1_delta in 0u64..=100_000,
        hit_ts in 0u64..=2_000_000,
        now2 in 0u64..=1_000_000,
        term2_delta in 0u64..=100_000,
    ) {
        let b1 = bytes1 % (quota + 1);
        let b2 = bytes2 % (quota + 1);
        let until1 = now1.saturating_add(term1_delta);
        let until2 = now2.saturating_add(term2_delta);

        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", quota);

        prop_assert_eq!(ledger.pin("alice", "k1", b1, until1, now1), Ok(()));
        ledger.note_hit("k1", hit_ts);
        let expected_last_hit = now1.max(hit_ts);

        prop_assert_eq!(ledger.pin("alice", "k1", b2, until2, now2), Ok(()));
        prop_assert_eq!(ledger.usage("alice"), b2);

        let Some(pin) = ledger.pin_of("k1") else {
            return Err(TestCaseError::fail("renewed pin must still exist"));
        };
        prop_assert_eq!(pin.pinner.as_str(), "alice");
        prop_assert_eq!(pin.bytes, b2);
        prop_assert_eq!(pin.until, until1.max(until2));
        prop_assert_eq!(pin.last_hit, expected_last_hit);
    }

    #[test]
    fn note_hit_is_monotonic_and_noop_on_absent_keys(
        initial_now in 0u64..=1_000_000,
        hits in proptest::collection::vec(0u64..=2_000_000, 0..=20),
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", 100);
        ledger.note_hit("absent", initial_now);
        prop_assert!(ledger.pin_of("absent").is_none());

        prop_assert_eq!(ledger.pin("alice", "k1", 10, initial_now, initial_now), Ok(()));
        let mut expected = initial_now;
        for ts in hits {
            ledger.note_hit("k1", ts);
            expected = expected.max(ts);
            let Some(pin) = ledger.pin_of("k1") else {
                return Err(TestCaseError::fail("pin disappeared after note_hit"));
            };
            prop_assert_eq!(pin.last_hit, expected);
        }
    }

    #[test]
    fn set_quota_demotes_coldest_first_and_preserves_other_pinners(
        alice_entries in proptest::collection::vec(
            ("[a-z]{1,6}", 1u64..=500, 0u64..=500),
            1..=12,
        ),
        bob_entries in proptest::collection::vec(
            ("[a-z]{1,6}", 1u64..=500),
            1..=6,
        ),
        new_quota in 0u64..=2_000,
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", u64::MAX);
        ledger.set_quota("bob", u64::MAX);

        let mut alice_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for (suffix, bytes, hit) in alice_entries {
            let key = format!("a-{suffix}");
            if ledger.pin("alice", key.clone(), bytes, 10_000, 0).is_ok() {
                ledger.note_hit(&key, hit);
                // Production: renewal replaces bytes but preserves last_hit,
                // and note_hit only ever raises it (world_cache_pins.rs
                // pin/note_hit) — the model tracks max-hit, latest bytes.
                let entry = alice_map.entry(key).or_insert((0, bytes));
                entry.0 = entry.0.max(hit);
                entry.1 = bytes;
            }
        }

        let mut bob_map: BTreeMap<String, u64> = BTreeMap::new();
        for (suffix, bytes) in bob_entries {
            let key = format!("b-{suffix}");
            if ledger.pin("bob", key.clone(), bytes, 10_000, 0).is_ok() {
                bob_map.insert(key, bytes);
            }
        }
        let bob_usage_before = ledger.usage("bob");

        // Compute expected coldest-first demotion order: (last_hit, key) ascending.
        let mut ordered: Vec<(u64, String, u64)> = alice_map
            .iter()
            .map(|(k, (hit, bytes))| (*hit, k.clone(), *bytes))
            .collect();
        ordered.sort();
        let mut expected_usage: u64 = ordered
            .iter()
            .map(|(_, _, b)| *b)
            .fold(0, u64::saturating_add);
        let mut expected_demoted = Vec::new();
        for (_, key, bytes) in ordered {
            if expected_usage <= new_quota {
                break;
            }
            expected_usage = expected_usage.saturating_sub(bytes);
            expected_demoted.push(key);
        }

        let demoted = ledger.set_quota("alice", new_quota);
        prop_assert_eq!(&demoted, &expected_demoted);
        prop_assert!(ledger.usage("alice") <= new_quota);
        prop_assert_eq!(ledger.usage("alice"), expected_usage);

        for key in &demoted {
            prop_assert!(ledger.pin_of(key).is_none());
        }
        let demoted_set: BTreeSet<String> = demoted.into_iter().collect();
        for key in alice_map.keys() {
            prop_assert_eq!(ledger.pin_of(key).is_some(), !demoted_set.contains(key));
        }

        // Bob's pins and usage are completely untouched.
        prop_assert_eq!(ledger.usage("bob"), bob_usage_before);
        for key in bob_map.keys() {
            prop_assert!(ledger.pin_of(key).is_some());
        }
    }

    #[test]
    fn grace_boundary_saturation_and_sweep_complement(
        grace_secs in prop_oneof![
            0u64..=10_000,
            Just(DEFAULT_PIN_GRACE_SECS),
            (u64::MAX - 100)..=u64::MAX,
        ],
        entries in proptest::collection::vec(
            ("[a-z]{1,5}", 1u64..=100, prop_oneof![0u64..=10_000, (u64::MAX - 100)..=u64::MAX]),
            1..=10,
        ),
        check_now in prop_oneof![0u64..=20_000, (u64::MAX - 50)..=u64::MAX],
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        ledger.set_quota("alice", u64::MAX);

        let mut inserted: BTreeMap<String, u64> = BTreeMap::new();
        for (k, bytes, until) in entries {
            if ledger.pin("alice", k.clone(), bytes, until, 0).is_ok() {
                inserted
                    .entry(k)
                    .and_modify(|prev| *prev = (*prev).max(until))
                    .or_insert(until);
            }
        }

        for (k, until) in &inserted {
            let boundary = until.saturating_add(grace_secs);
            prop_assert!(ledger.is_exempt(k, boundary));
            if boundary < u64::MAX {
                prop_assert!(!ledger.is_exempt(k, boundary + 1));
            }
        }

        let exempt_before = ledger.lru_exempt(check_now);
        let expected_lapsed: Vec<String> = inserted
            .keys()
            .filter(|k| !exempt_before.contains(*k))
            .cloned()
            .collect();

        let swept = ledger.sweep(check_now);
        prop_assert_eq!(&swept, &expected_lapsed);
        prop_assert_eq!(ledger.lru_exempt(check_now), exempt_before);
        // Second sweep at the same timestamp is idempotent.
        prop_assert!(ledger.sweep(check_now).is_empty());
    }

    #[test]
    fn revoke_and_invalidate_override_max_term_and_reconcile_usage(
        entries in proptest::collection::vec(("[a-z]{1,5}", 1u64..=500), 1..=10),
        revoke_idx in 0usize..10,
        invalidate_keys in proptest::collection::vec("[a-z]{1,5}", 0..=8),
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", u64::MAX);

        let mut live: BTreeMap<String, u64> = BTreeMap::new();
        for (k, bytes) in entries {
            prop_assert_eq!(ledger.pin("alice", k.clone(), bytes, u64::MAX, 0), Ok(()));
            live.insert(k, bytes);
        }

        let keys_vec: Vec<String> = live.keys().cloned().collect();
        let target = keys_vec[revoke_idx % keys_vec.len()].clone();
        prop_assert!(ledger.revoke(&target));
        prop_assert!(!ledger.revoke(&target));
        prop_assert!(!ledger.is_exempt(&target, 0));
        live.remove(&target);

        let mut expected_invalidated = 0usize;
        for k in &invalidate_keys {
            if live.remove(k).is_some() {
                expected_invalidated += 1;
            }
        }
        let inv_refs: Vec<&str> = invalidate_keys.iter().map(String::as_str).collect();
        let actual_invalidated = ledger.invalidate(inv_refs);
        prop_assert_eq!(actual_invalidated, expected_invalidated);

        let expected_usage: u64 = live.values().copied().fold(0, u64::saturating_add);
        prop_assert_eq!(ledger.usage("alice"), expected_usage);
        for k in &invalidate_keys {
            prop_assert!(!ledger.is_exempt(k, 0));
            prop_assert!(ledger.pin_of(k).is_none());
        }
    }
}
