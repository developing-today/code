//! Property-based audit tests for `id_store::shared_blob_reachability`.
//!
//! Covers grace-period validation, incomplete-sweep gating, monotonic
//! `journal_head` enforcement, multi-step sweep grace-clock state-machine
//! equivalence, and tier-2 key / BLAKE3 read-verification integrity.

use std::collections::{BTreeMap, BTreeSet};

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn arb_digest() -> impl Strategy<Value = Digest> {
    any::<[u8; 32]>()
}

fn arb_namespace() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,7}"
}

#[derive(Debug, Clone)]
enum Step {
    Report {
        ns_idx: usize,
        head_delta: u64,
        root_mask: u8,
    },
    Sweep {
        dt: u64,
        stored_mask: u8,
    },
}

fn arb_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0usize..4usize, 0u64..=3u64, any::<u8>()).prop_map(|(ns_idx, head_delta, root_mask)| {
            Step::Report {
                ns_idx,
                head_delta,
                root_mask,
            }
        }),
        (0u64..=(MIN_GRACE_SECS * 2), any::<u8>())
            .prop_map(|(dt, stored_mask)| Step::Sweep { dt, stored_mask }),
    ]
}

fn select_digests(universe: &[Digest], mask: u8) -> BTreeSet<Digest> {
    let mut out = BTreeSet::new();
    for (idx, digest) in universe.iter().enumerate() {
        if idx < 8 && (mask & (1u8 << idx)) != 0 {
            out.insert(*digest);
        }
    }
    out
}

proptest! {
    #[test]
    fn prop_grace_period_validation_and_error_display(
        short_grace in 0u64..MIN_GRACE_SECS,
        extra_grace in 0u64..=1_000_000u64,
        namespaces in prop::collection::vec(arb_namespace(), 1..=5),
    ) {
        let err = match ReachabilityLedger::new(namespaces.clone(), short_grace) {
            Err(err) => err,
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected GraceTooShort error below MIN_GRACE_SECS",
                ));
            }
        };
        prop_assert_eq!(&err, &ReachabilityError::GraceTooShort { grace_secs: short_grace });
        let rendered = format!("{err}");
        prop_assert!(!rendered.is_empty());
        prop_assert!(rendered.contains(&format!("{short_grace}")), "expected the asserted condition to hold");

        let valid_grace = MIN_GRACE_SECS.saturating_add(extra_grace);
        let ok = ReachabilityLedger::new(namespaces, valid_grace);
        prop_assert!(ok.is_ok());
    }

    #[test]
    fn prop_incomplete_sweep_gate_and_dynamic_namespace_addition(
        namespaces in prop::collection::btree_set(arb_namespace(), 2..=6),
        report_ratio in 0usize..6usize,
        stored in prop::collection::btree_set(arb_digest(), 0..=8),
        now in 0u64..=10_000_000u64,
    ) {
        let ns_list: Vec<String> = namespaces.iter().cloned().collect();
        let report_count = report_ratio % ns_list.len();

        let Ok(mut ledger) = ReachabilityLedger::new(ns_list.iter().cloned(), MIN_GRACE_SECS)
        else {
            return Err(TestCaseError::fail("valid ledger construction failed"));
        };

        for ns in ns_list.iter().take(report_count) {
            prop_assert_eq!(ledger.report(ns, 1, BTreeSet::new()), Ok(()));
        }

        let expected_missing: Vec<String> = ns_list.iter().skip(report_count).cloned().collect();
        prop_assert_eq!(
            ledger.sweep(&stored, now),
            SweepPlan::Incomplete {
                missing: expected_missing,
            }
        );

        for ns in ns_list.iter().skip(report_count) {
            prop_assert_eq!(ledger.report(ns, 1, BTreeSet::new()), Ok(()));
        }

        match ledger.sweep(&stored, now) {
            SweepPlan::Ready {
                collectable,
                waiting,
                live,
            } => {
                prop_assert!(collectable.is_empty());
                prop_assert_eq!(waiting, stored.len());
                prop_assert_eq!(live, 0);
            }
            SweepPlan::Incomplete { .. } => {
                return Err(TestCaseError::fail(
                    "expected Ready once all namespaces reported",
                ));
            }
        }

        let extra_ns = format!("z_added_{}", ns_list.len());
        ledger.add_namespace(extra_ns.clone());
        prop_assert_eq!(
            ledger.sweep(&stored, now),
            SweepPlan::Incomplete {
                missing: vec![extra_ns.clone()],
            }
        );

        prop_assert_eq!(ledger.report(&extra_ns, 1, BTreeSet::new()), Ok(()));
        // Re-adding an already-reported namespace must not drop its report.
        ledger.add_namespace(extra_ns);
        prop_assert!(matches!(ledger.sweep(&stored, now), SweepPlan::Ready { .. }), "expected the asserted condition to hold");
    }

    #[test]
    fn prop_monotonic_journal_head_and_holder_queries(
        namespaces in prop::collection::btree_set(arb_namespace(), 2..=5),
        first_head in 1u64..=1_000_000u64,
        stale_delta in 1u64..=100u64,
        advance_delta in 0u64..=100u64,
        roots_a in prop::collection::btree_set(arb_digest(), 1..=4),
        roots_b in prop::collection::btree_set(arb_digest(), 1..=4),
        roots_c in prop::collection::btree_set(arb_digest(), 1..=4),
    ) {
        let ns_list: Vec<String> = namespaces.iter().cloned().collect();
        let Some(ns0) = ns_list.first() else {
            return Err(TestCaseError::fail("expected at least two namespaces"));
        };
        let Some(ns1) = ns_list.get(1) else {
            return Err(TestCaseError::fail("expected second namespace"));
        };

        let Ok(mut ledger) = ReachabilityLedger::new(ns_list.iter().cloned(), MIN_GRACE_SECS)
        else {
            return Err(TestCaseError::fail("valid ledger construction failed"));
        };

        // Unknown namespace fails closed.
        let unknown = String::from("zz_unknown_ns");
        let unknown_err = ledger.report(&unknown, 1, roots_a.clone());
        prop_assert_eq!(
            unknown_err,
            Err(ReachabilityError::UnknownNamespace(unknown))
        );

        // Initial reports from ns0 and ns1.
        prop_assert_eq!(ledger.report(ns0, first_head, roots_a.clone()), Ok(()));
        prop_assert_eq!(ledger.report(ns1, first_head, roots_b.clone()), Ok(()));

        // Stale report for ns0 must fail closed and leave prior roots intact.
        let stale_head = first_head.saturating_sub(stale_delta.min(first_head));
        if stale_head < first_head {
            let stale_err = ledger.report(ns0, stale_head, roots_c.clone());
            prop_assert_eq!(
                stale_err,
                Err(ReachabilityError::StaleReport {
                    namespace: ns0.clone(),
                    held: first_head,
                    reported: stale_head,
                })
            );
            for digest in &roots_a {
                prop_assert!(ledger.is_reachable(digest));
                prop_assert!(ledger.holders(digest).contains(&ns0.as_str()));
            }
        }

        // Equal or advancing head replaces ns0's roots; holders stay sorted.
        let next_head = first_head.saturating_add(advance_delta);
        prop_assert_eq!(ledger.report(ns0, next_head, roots_c.clone()), Ok(()));

        let mut all_digests = BTreeSet::new();
        all_digests.extend(roots_a.iter().copied());
        all_digests.extend(roots_b.iter().copied());
        all_digests.extend(roots_c.iter().copied());

        for digest in &all_digests {
            let mut expected_holders = Vec::new();
            if roots_c.contains(digest) {
                expected_holders.push(ns0.as_str());
            }
            if roots_b.contains(digest) {
                expected_holders.push(ns1.as_str());
            }
            prop_assert_eq!(ledger.holders(digest), expected_holders.clone());
            prop_assert_eq!(ledger.is_reachable(digest), !expected_holders.is_empty());
        }
    }

    #[test]
    fn prop_sweep_grace_clock_state_machine_equivalence(
        namespaces in prop::collection::btree_set(arb_namespace(), 2..=4),
        universe in prop::collection::vec(arb_digest(), 1..=6),
        extra_grace in 0u64..=MIN_GRACE_SECS,
        start_now in 0u64..=1_000_000u64,
        steps in prop::collection::vec(arb_step(), 1..=20),
    ) {
        let grace_secs = MIN_GRACE_SECS.saturating_add(extra_grace);
        let ns_list: Vec<String> = namespaces.iter().cloned().collect();
        let Ok(mut ledger) = ReachabilityLedger::new(ns_list.iter().cloned(), grace_secs) else {
            return Err(TestCaseError::fail("valid ledger construction failed"));
        };

        // Reference model state.
        let mut model_heads: BTreeMap<String, u64> = BTreeMap::new();
        let mut model_roots: BTreeMap<String, BTreeSet<Digest>> = BTreeMap::new();
        let mut model_unreachable_since: BTreeMap<Digest, u64> = BTreeMap::new();

        // Seed every namespace with an initial report at head 0 so sweeps are Ready.
        for ns in &ns_list {
            prop_assert_eq!(ledger.report(ns, 0, BTreeSet::new()), Ok(()));
            model_heads.insert(ns.clone(), 0);
            model_roots.insert(ns.clone(), BTreeSet::new());
        }

        let mut now = start_now;
        for step in steps {
            match step {
                Step::Report {
                    ns_idx,
                    head_delta,
                    root_mask,
                } => {
                    let Some(ns) = ns_list.get(ns_idx % ns_list.len()) else {
                        return Err(TestCaseError::fail("namespace index out of range"));
                    };
                    let prev_head = model_heads.get(ns).copied().unwrap_or(0);
                    let next_head = prev_head.saturating_add(head_delta);
                    let roots = select_digests(&universe, root_mask);
                    prop_assert_eq!(ledger.report(ns, next_head, roots.clone()), Ok(()));
                    model_heads.insert(ns.clone(), next_head);
                    model_roots.insert(ns.clone(), roots);
                }
                Step::Sweep { dt, stored_mask } => {
                    now = now.saturating_add(dt);
                    let stored = select_digests(&universe, stored_mask);

                    model_unreachable_since.retain(|digest, _| stored.contains(digest));
                    let mut expected_collectable = Vec::new();
                    let mut expected_waiting = 0usize;
                    let mut expected_live = 0usize;

                    for digest in &stored {
                        let reachable = model_roots.values().any(|roots| roots.contains(digest));
                        if reachable {
                            model_unreachable_since.remove(digest);
                            expected_live += 1;
                        } else {
                            let since = *model_unreachable_since.entry(*digest).or_insert(now);
                            if now.saturating_sub(since) >= grace_secs {
                                expected_collectable.push(*digest);
                            } else {
                                expected_waiting += 1;
                            }
                        }
                    }

                    let plan = ledger.sweep(&stored, now);
                    prop_assert_eq!(
                        plan,
                        SweepPlan::Ready {
                            collectable: expected_collectable.clone(),
                            waiting: expected_waiting,
                            live: expected_live,
                        }
                    );
                    prop_assert_eq!(
                        expected_collectable.len() + expected_waiting + expected_live,
                        stored.len()
                    );
                    for digest in &expected_collectable {
                        prop_assert!(!ledger.is_reachable(digest));
                    }
                }
            }
        }
    }

    #[test]
    fn prop_tier2_key_and_verify_read_integrity(
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        flip_idx in 0usize..256usize,
        flip_bit in 0u8..8u8,
        other_digest in arb_digest(),
    ) {
        let digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(
            key.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        prop_assert!(verify_read(&digest, &payload));

        if !payload.is_empty() {
            let mut tampered = payload.clone();
            let idx = flip_idx % tampered.len();
            if let Some(byte) = tampered.get_mut(idx) {
                *byte ^= 1u8 << flip_bit;
            }
            prop_assert!(!verify_read(&digest, &tampered));
        }

        if other_digest != digest {
            prop_assert_ne!(tier2_key(&other_digest), key);
            prop_assert!(!verify_read(&other_digest, &payload));
        }
    }
}
