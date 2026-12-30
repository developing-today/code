#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::shared_blob_reachability`.
//!
//! Verifies minimum grace enforcement, incomplete-sweep gating across
//! namespaces, monotonic journal-head reporting, grace-window timing and
//! resurrection resets, and `tier2_key` / `verify_read` integrity.

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn arb_digest() -> impl Strategy<Value = Digest> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn grace_period_enforces_minimum_bound(
        short_grace in 0u64..MIN_GRACE_SECS,
        extra in 0u64..=1_000_000u64,
    ) {
        prop_assert_eq!(
            ReachabilityLedger::new(["ns-a"], short_grace).unwrap_err(),
            ReachabilityError::GraceTooShort {
                grace_secs: short_grace
            }
        );
        let valid_grace = MIN_GRACE_SECS.saturating_add(extra);
        prop_assert!(ReachabilityLedger::new(["ns-a"], valid_grace).is_ok());
    }

    #[test]
    fn incomplete_until_all_namespaces_report_and_heads_are_monotonic(
        head_hi in 1u64..=1_000_000u64,
        delta in 1u64..=1_000u64,
        d1 in arb_digest(),
    ) {
        let head_lo = head_hi.saturating_sub(delta);
        prop_assume!(head_lo < head_hi);

        let mut ledger = ReachabilityLedger::new(["alpha", "beta"], MIN_GRACE_SECS).unwrap();
        let stored: BTreeSet<Digest> = [d1].into_iter().collect();

        // Unknown namespace rejected.
        prop_assert_eq!(
            ledger.report("gamma", 1, BTreeSet::new()),
            Err(ReachabilityError::UnknownNamespace("gamma".to_owned()))
        );

        // Partial reporting yields Incomplete naming missing namespaces.
        ledger.report("alpha", head_hi, stored.clone()).unwrap();
        prop_assert_eq!(
            ledger.sweep(&stored, 100),
            SweepPlan::Incomplete {
                missing: vec!["beta".to_owned()]
            }
        );

        // Stale report for alpha is rejected.
        prop_assert_eq!(
            ledger.report("alpha", head_lo, BTreeSet::new()),
            Err(ReachabilityError::StaleReport {
                namespace: "alpha".to_owned(),
                held: head_hi,
                reported: head_lo,
            })
        );

        // Same head replaces prior report cleanly.
        ledger.report("alpha", head_hi, stored.clone()).unwrap();
        prop_assert!(ledger.is_reachable(&d1));
        prop_assert_eq!(ledger.holders(&d1), vec!["alpha"]);

        // Adding a new namespace makes sweeps incomplete again until it reports.
        ledger.report("beta", 1, BTreeSet::new()).unwrap();
        ledger.add_namespace("delta");
        prop_assert_eq!(
            ledger.sweep(&stored, 100),
            SweepPlan::Incomplete {
                missing: vec!["delta".to_owned()]
            }
        );
    }

    #[test]
    fn sweep_grace_window_and_resurrection_invariants(
        stored_vec in prop::collection::vec(arb_digest(), 1..=10),
        live_a_idx in prop::collection::vec(0usize..10usize, 0..=4),
        live_b_idx in prop::collection::vec(0usize..10usize, 0..=4),
        t0 in 0u64..=10_000_000u64,
        extra_grace in 0u64..=86_400u64,
    ) {
        let grace = MIN_GRACE_SECS + extra_grace;
        let stored: BTreeSet<Digest> = stored_vec.iter().copied().collect();
        let stored_list: Vec<Digest> = stored.iter().copied().collect();

        let roots_a: BTreeSet<Digest> = live_a_idx
            .iter()
            .map(|&i| stored_list[i % stored_list.len()])
            .collect();
        let roots_b: BTreeSet<Digest> = live_b_idx
            .iter()
            .map(|&i| stored_list[i % stored_list.len()])
            .collect();
        let live_union: BTreeSet<Digest> = roots_a.union(&roots_b).copied().collect();
        let unreachable_expected: Vec<Digest> =
            stored.difference(&live_union).copied().collect();

        let mut ledger = ReachabilityLedger::new(["ns-a", "ns-b"], grace).unwrap();
        ledger.report("ns-a", 1, roots_a.clone()).unwrap();
        ledger.report("ns-b", 1, roots_b).unwrap();

        // At t0: unreachable blobs start waiting; nothing collectable yet.
        let plan0 = ledger.sweep(&stored, t0);
        prop_assert_eq!(
            plan0,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: unreachable_expected.len(),
                live: live_union.len(),
            }
        );

        // One second before grace expires: still nothing collectable.
        let plan_before = ledger.sweep(&stored, t0 + grace - 1);
        prop_assert_eq!(
            plan_before,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: unreachable_expected.len(),
                live: live_union.len(),
            }
        );

        // Exactly at grace expiry: all unreachable blobs become collectable in sorted order.
        let plan_after = ledger.sweep(&stored, t0 + grace);
        prop_assert_eq!(
            plan_after,
            SweepPlan::Ready {
                collectable: unreachable_expected.clone(),
                waiting: 0,
                live: live_union.len(),
            }
        );

        // Resurrection: if ns-a re-adopts an unreachable digest, it stops being collectable.
        if let Some(&resurrected) = unreachable_expected.first() {
            let mut next_a = roots_a;
            next_a.insert(resurrected);
            ledger.report("ns-a", 2, next_a).unwrap();
            let plan_res = ledger.sweep(&stored, t0 + grace + 1);
            match plan_res {
                SweepPlan::Ready { collectable, live, .. } => {
                    prop_assert!(!collectable.contains(&resurrected));
                    prop_assert_eq!(live, live_union.len() + 1);
                }
                SweepPlan::Incomplete { .. } => {
                    prop_assert!(false, "expected Ready after all namespaces reported");
                }
            }
        }
    }

    #[test]
    fn tier2_key_and_verify_read_invariants(payload in prop::collection::vec(any::<u8>(), 0..=256)) {
        let digest: Digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(key, hex::encode(digest));
        prop_assert!(verify_read(&digest, &payload));

        let mut tampered = payload;
        tampered.push(0x42);
        prop_assert!(!verify_read(&digest, &tampered));
    }
}
