//! Property-based tests for `id_worlds::world_cache_pins` (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
use proptest::prelude::*;

fn pinner_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("alice"), Just("bob"), Just("carol")]
}

fn key_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("k0"),
        Just("k1"),
        Just("k2"),
        Just("k3"),
        Just("k4"),
        Just("k5")
    ]
}

#[derive(Clone, Debug)]
enum Op {
    SetQuota(&'static str, u64),
    Pin(&'static str, &'static str, u64, u64, u64),
    NoteHit(&'static str, u64),
    Revoke(&'static str),
    Sweep(u64),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (pinner_strategy(), 0u64..=5_000u64).prop_map(|(p, q)| Op::SetQuota(p, q)),
        (
            pinner_strategy(),
            key_strategy(),
            1u64..=2_500u64,
            0u64..=10_000u64,
            0u64..=10_000u64
        )
            .prop_map(|(p, k, b, u, n)| Op::Pin(p, k, b, u, n)),
        (key_strategy(), 0u64..=10_000u64).prop_map(|(k, n)| Op::NoteHit(k, n)),
        key_strategy().prop_map(Op::Revoke),
        (0u64..=20_000u64).prop_map(Op::Sweep),
    ]
}

proptest! {
    #[test]
    fn prop_pin_quota_accounting_and_exclusivity(
        grace_secs in 0u64..=5_000u64,
        ops in prop::collection::vec(op_strategy(), 1..40),
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        let mut quotas = std::collections::BTreeMap::<&'static str, u64>::new();

        for op in ops {
            match op {
                Op::SetQuota(p, q) => {
                    let demoted = ledger.set_quota(p, q);
                    quotas.insert(p, q);
                    for k in &demoted {
                        prop_assert!(ledger.pin_of(k).is_none());
                    }
                    prop_assert!(ledger.usage(p) <= q);
                }
                Op::Pin(p, k, bytes, until, now) => {
                    let prev_owner = ledger.pin_of(k).map(|pin| pin.pinner.clone());
                    let res = ledger.pin(p, k, bytes, until, now);
                    if until < now {
                        prop_assert_eq!(res.clone(), Err(PinRefusal::TermInPast));
                    } else if quotas.get(p).copied().unwrap_or(0) == 0 {
                        prop_assert_eq!(res.clone(), Err(PinRefusal::NoQuota));
                    } else if let Some(owner) = prev_owner.as_deref() {
                        if owner != p {
                            prop_assert_eq!(
                                res.clone(),
                                Err(PinRefusal::HeldByAnother(owner.to_owned()))
                            );
                        }
                    }
                    if res.is_ok() {
                        let pin = ledger.pin_of(k);
                        prop_assert!(pin.is_some());
                        if let Some(pin) = pin {
                            prop_assert_eq!(pin.pinner.as_str(), p);
                            prop_assert_eq!(pin.bytes, bytes);
                        }
                    }
                }
                Op::NoteHit(k, now) => {
                    let before = ledger.pin_of(k).map(|pin| pin.last_hit);
                    ledger.note_hit(k, now);
                    if let (Some(prev), Some(after)) = (before, ledger.pin_of(k).map(|pin| pin.last_hit)) {
                        prop_assert_eq!(after, prev.max(now));
                    }
                }
                Op::Revoke(k) => {
                    let existed = ledger.pin_of(k).is_some();
                    prop_assert_eq!(ledger.revoke(k), existed);
                    prop_assert!(!ledger.revoke(k));
                }
                Op::Sweep(now) => {
                    let exempt_before = ledger.lru_exempt(now);
                    let demoted = ledger.sweep(now);
                    for k in &demoted {
                        prop_assert!(!exempt_before.contains(k));
                        prop_assert!(ledger.pin_of(k).is_none());
                    }
                    prop_assert_eq!(ledger.lru_exempt(now), exempt_before);
                }
            }

            // Every pinner's usage never exceeds its configured quota.
            for (&p, &q) in &quotas {
                prop_assert!(ledger.usage(p) <= q);
            }
        }
    }

    #[test]
    fn prop_renewal_keeps_max_term_and_preserves_last_hit(
        bytes_a in 1u64..=1_000u64,
        bytes_b in 1u64..=1_000u64,
        now_a in 0u64..=1_000u64,
        delta_a in 0u64..=5_000u64,
        now_b in 0u64..=1_000u64,
        delta_b in 0u64..=5_000u64,
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", 2_000);
        let until_a = now_a.saturating_add(delta_a);
        let until_b = now_b.saturating_add(delta_b);

        ledger
            .pin("alice", "entry-1", bytes_a, until_a, now_a)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        ledger
            .pin("alice", "entry-1", bytes_b, until_b, now_b)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let pin = ledger
            .pin_of("entry-1")
            .ok_or_else(|| TestCaseError::fail("pin missing after renewal"))?;
        prop_assert_eq!(pin.until, until_a.max(until_b));
        prop_assert_eq!(pin.last_hit, now_a);
        prop_assert_eq!(pin.bytes, bytes_b);
        prop_assert_eq!(ledger.usage("alice"), bytes_b);
    }

    #[test]
    fn prop_quota_cut_demotes_coldest_first_until_fit(
        hits in prop::collection::vec(1u64..=10_000u64, 3..=6),
        cut_quota in 0u64..=300u64,
    ) {
        let mut ledger = PinLedger::new(DEFAULT_PIN_GRACE_SECS);
        ledger.set_quota("alice", 10_000);
        ledger.set_quota("bob", 10_000);
        ledger
            .pin("bob", "bob-pin", 100, 50_000, 1)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let mut expected_order = Vec::new();
        for (idx, &hit) in hits.iter().enumerate() {
            let key = format!("a-{idx}");
            ledger
                .pin("alice", key.clone(), 100, 50_000, 0)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            ledger.note_hit(&key, hit);
            expected_order.push((hit, key));
        }
        expected_order.sort();

        let demoted = ledger.set_quota("alice", cut_quota);
        prop_assert!(ledger.usage("alice") <= cut_quota);
        // Bob's pin is never demoted by Alice's quota cut.
        prop_assert!(ledger.pin_of("bob-pin").is_some());

        // Demoted keys must be an exact prefix of the coldest-first ordering.
        let expected_prefix: Vec<String> = expected_order
            .iter()
            .take(demoted.len())
            .map(|(_, k)| k.clone())
            .collect();
        prop_assert_eq!(demoted, expected_prefix);
    }

    #[test]
    fn prop_grace_period_boundary_and_saturating_sweep(
        until in prop_oneof![0u64..=10_000u64, (u64::MAX - 100)..=u64::MAX],
        grace_secs in prop_oneof![0u64..=10_000u64, (u64::MAX - 100)..=u64::MAX],
        now in prop_oneof![0u64..=25_000u64, (u64::MAX - 100)..=u64::MAX],
    ) {
        let mut ledger = PinLedger::new(grace_secs);
        ledger.set_quota("alice", 1_000);
        ledger
            .pin("alice", "pinned", 100, until, 0)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let expected_exempt = now <= until.saturating_add(grace_secs);
        prop_assert_eq!(ledger.is_exempt("pinned", now), expected_exempt);

        let exempt_set = ledger.lru_exempt(now);
        prop_assert_eq!(exempt_set.contains("pinned"), expected_exempt);

        let demoted = ledger.sweep(now);
        if expected_exempt {
            prop_assert!(demoted.is_empty());
            prop_assert!(ledger.pin_of("pinned").is_some());
        } else {
            prop_assert_eq!(demoted, vec!["pinned".to_owned()]);
            prop_assert!(ledger.pin_of("pinned").is_none());
        }
    }

    #[test]
    fn prop_invalidate_overrides_active_terms(
        keys in prop::collection::btree_set("[a-z]{2,6}", 1..8),
        drop_mask in prop::collection::vec(any::<bool>(), 1..8),
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", 100_000);
        for k in &keys {
            ledger
                .pin("alice", k.clone(), 50, u64::MAX, 0)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        }

        let to_drop: Vec<String> = keys
            .iter()
            .zip(drop_mask.iter().cycle())
            .filter_map(|(k, &drop_it)| drop_it.then(|| k.clone()))
            .collect();
        let drop_refs: Vec<&str> = to_drop.iter().map(String::as_str).collect();
        let removed = ledger.invalidate(drop_refs);
        prop_assert_eq!(removed, to_drop.len());

        let dropped_set: BTreeSet<&str> = to_drop.iter().map(String::as_str).collect();
        for k in &keys {
            prop_assert_eq!(ledger.pin_of(k).is_some(), !dropped_set.contains(k.as_str()));
        }
    }
}
