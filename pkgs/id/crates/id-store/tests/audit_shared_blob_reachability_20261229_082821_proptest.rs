#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::shared_blob_reachability`.
//!
//! Producer batch: `id-store-audit-shared-blob-reachability-20261229-082821-v1` (Refs #22834).

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn digest_from_byte(tag: u8) -> Digest {
    *blake3::hash(&[tag]).as_bytes()
}

fn arb_ns_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn arb_digest_set(max_len: usize) -> impl Strategy<Value = BTreeSet<Digest>> {
    prop::collection::btree_set(0u8..32u8, 0..=max_len)
        .prop_map(|tags| tags.into_iter().map(digest_from_byte).collect())
}

proptest! {
    #[test]
    fn new_enforces_min_grace_boundary(
        below in 0u64..MIN_GRACE_SECS,
        extra in 0u64..1_000_000u64,
    ) {
        let err_res = ReachabilityLedger::new(["ns-a"], below);
        prop_assert_eq!(
            err_res.as_ref().err(),
            Some(&ReachabilityError::GraceTooShort { grace_secs: below })
        );
        if let Err(err) = err_res {
            let err_text = format!("{err}");
            prop_assert!(!err_text.is_empty());
        }

        let valid_grace = MIN_GRACE_SECS.saturating_add(extra);
        let ok_res = ReachabilityLedger::new(["ns-a"], valid_grace);
        prop_assert!(ok_res.is_ok());
    }

    #[test]
    fn incomplete_sweep_reports_exact_sorted_missing_namespaces(
        ns_set in prop::collection::btree_set(arb_ns_name(), 1..=6),
        reported_mask in prop::collection::vec(any::<bool>(), 6..=6),
        stored in arb_digest_set(8),
        now in 0u64..10_000_000u64,
    ) {
        let ns_list: Vec<String> = ns_set.iter().cloned().collect();
        let Ok(mut ledger) = ReachabilityLedger::new(ns_list.iter().cloned(), MIN_GRACE_SECS) else {
            prop_assert!(false, "MIN_GRACE_SECS must be accepted");
            return Ok(());
        };

        let mut expected_missing = Vec::new();
        for (idx, ns) in ns_list.iter().enumerate() {
            if reported_mask[idx] {
                let res = ledger.report(ns, 1, BTreeSet::new());
                prop_assert!(res.is_ok());
            } else {
                expected_missing.push(ns.clone());
            }
        }

        let plan = ledger.sweep(&stored, now);
        if expected_missing.is_empty() {
            prop_assert!(matches!(plan, SweepPlan::Ready { .. }), "expected Ready");
            ledger.add_namespace("zz-late-joiner");
            let after_add = ledger.sweep(&stored, now);
            prop_assert_eq!(
                after_add,
                SweepPlan::Incomplete {
                    missing: vec![String::from("zz-late-joiner")],
                }
            );
        } else {
            prop_assert_eq!(plan, SweepPlan::Incomplete { missing: expected_missing });
        }
    }

    #[test]
    fn report_enforces_known_namespace_and_monotonic_head(
        head_a in 1u64..10_000u64,
        delta in 1u64..1_000u64,
        roots_a in arb_digest_set(6),
        roots_b in arb_digest_set(6),
    ) {
        let Ok(mut ledger) = ReachabilityLedger::new(["alpha"], MIN_GRACE_SECS) else {
            prop_assert!(false, "MIN_GRACE_SECS must be accepted");
            return Ok(());
        };

        let unknown_err = ledger.report("unknown-ns", head_a, roots_a.clone());
        prop_assert_eq!(
            unknown_err,
            Err(ReachabilityError::UnknownNamespace(String::from("unknown-ns")))
        );

        prop_assert!(ledger.report("alpha", head_a, roots_a.clone()).is_ok());

        let stale_head = head_a.saturating_sub(delta).min(head_a - 1);
        let stale_err = ledger.report("alpha", stale_head, roots_b.clone());
        prop_assert_eq!(
            stale_err,
            Err(ReachabilityError::StaleReport {
                namespace: String::from("alpha"),
                held: head_a,
                reported: stale_head,
            })
        );
        for d in &roots_a {
            prop_assert!(ledger.is_reachable(d));
            prop_assert_eq!(ledger.holders(d), vec!["alpha"]);
        }

        // Same-head replacement is explicitly permitted and updates roots.
        prop_assert!(ledger.report("alpha", head_a, roots_b.clone()).is_ok());
        for d in &roots_b {
            prop_assert!(ledger.is_reachable(d));
        }
        for d in roots_a.difference(&roots_b) {
            prop_assert!(!ledger.is_reachable(d));
        }
    }

    #[test]
    fn ready_sweep_conserves_counts_and_emits_sorted_unreachable_collectables(
        roots_a in arb_digest_set(8),
        roots_b in arb_digest_set(8),
        stored in arb_digest_set(12),
        t0 in 0u64..1_000_000_000u64,
        grace_extra in 0u64..100_000u64,
    ) {
        let grace = MIN_GRACE_SECS.saturating_add(grace_extra);
        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a", "ns-b"], grace) else {
            prop_assert!(false, "valid grace must be accepted");
            return Ok(());
        };
        prop_assert!(ledger.report("ns-a", 1, roots_a.clone()).is_ok());
        prop_assert!(ledger.report("ns-b", 1, roots_b.clone()).is_ok());

        let expected_live = stored
            .iter()
            .filter(|d| roots_a.contains(*d) || roots_b.contains(*d))
            .count();

        let plan1 = ledger.sweep(&stored, t0);
        match plan1 {
            SweepPlan::Ready { collectable, waiting, live } => {
                prop_assert!(collectable.is_empty());
                prop_assert_eq!(live, expected_live);
                prop_assert_eq!(waiting + live, stored.len());
            }
            SweepPlan::Incomplete { .. } => {
                prop_assert!(false, "all namespaces reported");
            }
        }

        let t_ready = t0.saturating_add(grace);
        let plan2 = ledger.sweep(&stored, t_ready);
        match plan2 {
            SweepPlan::Ready { collectable, waiting, live } => {
                prop_assert_eq!(live, expected_live);
                prop_assert_eq!(waiting, 0);
                prop_assert_eq!(collectable.len() + waiting + live, stored.len());
                prop_assert!(collectable.windows(2).all(|w| w[0] < w[1]));
                for d in &collectable {
                    prop_assert!(stored.contains(d));
                    prop_assert!(!ledger.is_reachable(d));
                    prop_assert!(ledger.holders(d).is_empty());
                }
            }
            SweepPlan::Incomplete { .. } => {
                prop_assert!(false, "all namespaces reported");
            }
        }
    }

    #[test]
    fn grace_boundary_and_resurrection_restart_clock(
        tag in 0u8..64u8,
        t0 in 1_000u64..1_000_000_000u64,
        grace_extra in 0u64..50_000u64,
    ) {
        let grace = MIN_GRACE_SECS.saturating_add(grace_extra);
        let digest = digest_from_byte(tag);
        let mut stored = BTreeSet::new();
        stored.insert(digest);

        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a"], grace) else {
            prop_assert!(false, "valid grace must be accepted");
            return Ok(());
        };
        prop_assert!(ledger.report("ns-a", 1, BTreeSet::new()).is_ok());

        // First seen unreachable at t0 -> waiting.
        prop_assert_eq!(
            ledger.sweep(&stored, t0),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // One second before grace expires -> still waiting.
        prop_assert_eq!(
            ledger.sweep(&stored, t0 + grace - 1),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // Resurrect before collection -> clears unreachable clock.
        let mut roots = BTreeSet::new();
        roots.insert(digest);
        prop_assert!(ledger.report("ns-a", 2, roots).is_ok());
        let t_resurrect = t0 + grace;
        prop_assert_eq!(
            ledger.sweep(&stored, t_resurrect),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 0,
                live: 1,
            }
        );

        // Drop again -> grace must restart from t_drop.
        prop_assert!(ledger.report("ns-a", 3, BTreeSet::new()).is_ok());
        let t_drop = t_resurrect + 10;
        prop_assert_eq!(
            ledger.sweep(&stored, t_drop),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
        prop_assert_eq!(
            ledger.sweep(&stored, t_drop + grace - 1),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
        prop_assert_eq!(
            ledger.sweep(&stored, t_drop + grace),
            SweepPlan::Ready {
                collectable: vec![digest],
                waiting: 0,
                live: 0,
            }
        );
    }

    #[test]
    fn backward_clock_skew_never_collects_early(
        tag in 0u8..64u8,
        t0 in 10_000u64..1_000_000_000u64,
        skew in 1u64..10_000u64,
    ) {
        let digest = digest_from_byte(tag);
        let mut stored = BTreeSet::new();
        stored.insert(digest);

        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS) else {
            prop_assert!(false, "MIN_GRACE_SECS must be accepted");
            return Ok(());
        };
        prop_assert!(ledger.report("ns-a", 1, BTreeSet::new()).is_ok());

        prop_assert_eq!(
            ledger.sweep(&stored, t0),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
        let skewed_now = t0.saturating_sub(skew);
        prop_assert_eq!(
            ledger.sweep(&stored, skewed_now),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
    }

    #[test]
    fn tier2_key_and_verify_read_detect_mutation(
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        flip_pos in any::<proptest::sample::Index>(),
        bit in 0u8..8u8,
    ) {
        let digest: Digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(key, hex::encode(digest));
        prop_assert!(verify_read(&digest, &payload));

        let mut corrupted = payload;
        let idx = flip_pos.index(corrupted.len());
        corrupted[idx] ^= 1u8 << bit;
        prop_assert!(!verify_read(&digest, &corrupted));
    }
}
