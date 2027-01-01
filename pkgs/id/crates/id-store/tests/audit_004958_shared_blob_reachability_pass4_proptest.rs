//! Pass-4 property-based audit tests for `id_store::shared_blob_reachability`.
//!
//! Covers:
//! - Grace-period floor enforcement (`grace_secs < MIN_GRACE_SECS` rejected).
//! - Fail-closed `SweepPlan::Incomplete` whenever any registered namespace
//!   (initial or added via `add_namespace`) has not yet reported.
//! - Monotonic journal-head enforcement (`StaleReport` for `reported < held`,
//!   same-head replacement allowed) and `UnknownNamespace` rejection.
//! - Grace-clock start, boundary transition (`now - since >= grace_secs`),
//!   re-reachability clock reset, and partition conservation
//!   (`collectable.len() + waiting + live == stored.len()`).
//! - `tier2_key` 64-char lowercase hex contract and `verify_read` integrity check.
//!
//! Refs #22834.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn digest_from_byte(b: u8) -> Digest {
    [b; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn ledger_rejects_short_grace_unknown_namespace_and_stale_heads(
        short_grace in 0u64..MIN_GRACE_SECS,
        extra_grace in 0u64..100_000u64,
        head_a in 1u64..1_000u64,
        delta in 1u64..500u64,
    ) {
        prop_assert_eq!(
            ReachabilityLedger::new(["ns-a"], short_grace).unwrap_err(),
            ReachabilityError::GraceTooShort {
                grace_secs: short_grace,
            }
        );

        let mut ledger = ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS + extra_grace).unwrap();
        prop_assert_eq!(
            ledger.report("ns-unknown", head_a, BTreeSet::new()),
            Err(ReachabilityError::UnknownNamespace("ns-unknown".to_string()))
        );

        let head_high = head_a + delta;
        ledger.report("ns-a", head_high, BTreeSet::new()).unwrap();
        // Same head replaces cleanly.
        ledger
            .report("ns-a", head_high, BTreeSet::from([digest_from_byte(1)]))
            .unwrap();
        prop_assert!(ledger.is_reachable(&digest_from_byte(1)));

        // Strictly older head is rejected without overwriting the newer root set.
        prop_assert_eq!(
            ledger.report("ns-a", head_a, BTreeSet::new()),
            Err(ReachabilityError::StaleReport {
                namespace: "ns-a".to_string(),
                held: head_high,
                reported: head_a,
            })
        );
        prop_assert!(ledger.is_reachable(&digest_from_byte(1)));
    }

    #[test]
    fn sweep_is_incomplete_until_all_namespaces_report_and_conserves_counts(
        stored_bytes in prop::collection::btree_set(0u8..24u8, 1..12),
        ns_a_bytes in prop::collection::btree_set(0u8..24u8, 0..8),
        ns_b_bytes in prop::collection::btree_set(0u8..24u8, 0..8),
        t0 in 1_000_000u64..2_000_000u64,
        grace_extra in 0u64..10_000u64,
    ) {
        let grace = MIN_GRACE_SECS + grace_extra;
        let mut ledger = ReachabilityLedger::new(["ns-a", "ns-b"], grace).unwrap();

        let stored: BTreeSet<Digest> = stored_bytes.iter().copied().map(digest_from_byte).collect();
        let roots_a: BTreeSet<Digest> = ns_a_bytes.iter().copied().map(digest_from_byte).collect();
        let roots_b: BTreeSet<Digest> = ns_b_bytes.iter().copied().map(digest_from_byte).collect();

        // Only ns-a reported -> must be Incomplete naming ns-b.
        ledger.report("ns-a", 1, roots_a.clone()).unwrap();
        prop_assert_eq!(
            ledger.sweep(&stored, t0),
            SweepPlan::Incomplete {
                missing: vec!["ns-b".to_string()],
            }
        );

        // Once ns-b reports, sweep is Ready and starts the grace clock for unreachable blobs.
        ledger.report("ns-b", 1, roots_b.clone()).unwrap();
        let expected_live = stored
            .iter()
            .filter(|d| roots_a.contains(*d) || roots_b.contains(*d))
            .count();
        let expected_unreach = stored.len() - expected_live;

        let first = ledger.sweep(&stored, t0);
        prop_assert_eq!(
            first,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: expected_unreach,
                live: expected_live,
            }
        );

        // Just before grace expires, still nothing collectable.
        let before = ledger.sweep(&stored, t0 + grace - 1);
        prop_assert_eq!(
            before,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: expected_unreach,
                live: expected_live,
            }
        );

        // At exact grace expiry, all unreachable stored digests become collectable in sorted order.
        let after = ledger.sweep(&stored, t0 + grace);
        match after {
            SweepPlan::Ready {
                collectable,
                waiting,
                live,
            } => {
                prop_assert_eq!(waiting, 0);
                prop_assert_eq!(live, expected_live);
                prop_assert_eq!(collectable.len(), expected_unreach);
                prop_assert_eq!(collectable.len() + waiting + live, stored.len());
                for pair in collectable.windows(2) {
                    prop_assert!(pair[0] < pair[1]);
                }
                for d in &collectable {
                    prop_assert!(ledger.holders(d).is_empty());
                }
            }
            SweepPlan::Incomplete { .. } => prop_assert!(false, "expected Ready plan"),
        }

        // Adding a new namespace makes sweeps Incomplete again until it reports.
        ledger.add_namespace("ns-c");
        prop_assert_eq!(
            ledger.sweep(&stored, t0 + grace + 1),
            SweepPlan::Incomplete {
                missing: vec!["ns-c".to_string()],
            }
        );
    }

    #[test]
    fn re_reaching_blob_resets_its_grace_clock(
        target_byte in 0u8..=255u8,
        t0 in 1_000_000u64..2_000_000u64,
        half_wait in 1u64..(MIN_GRACE_SECS - 1),
    ) {
        let target = digest_from_byte(target_byte);
        let stored = BTreeSet::from([target]);
        let mut ledger = ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS).unwrap();

        // Initially unreachable at t0.
        ledger.report("ns-a", 1, BTreeSet::new()).unwrap();
        prop_assert_eq!(
            ledger.sweep(&stored, t0),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // Becomes reachable at t0 + half_wait -> grace clock cleared.
        let t1 = t0 + half_wait;
        ledger.report("ns-a", 2, BTreeSet::from([target])).unwrap();
        prop_assert_eq!(
            ledger.sweep(&stored, t1),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 0,
                live: 1,
            }
        );

        // Becomes unreachable again at t2 = t1 + 1 -> grace restarts from t2, NOT t0.
        let t2 = t1 + 1;
        ledger.report("ns-a", 3, BTreeSet::new()).unwrap();
        prop_assert_eq!(
            ledger.sweep(&stored, t2),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
        // At t0 + MIN_GRACE_SECS (which is < t2 + MIN_GRACE_SECS), it must still be waiting.
        prop_assert_eq!(
            ledger.sweep(&stored, t0 + MIN_GRACE_SECS),
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
        // At t2 + MIN_GRACE_SECS, it becomes collectable.
        prop_assert_eq!(
            ledger.sweep(&stored, t2 + MIN_GRACE_SECS),
            SweepPlan::Ready {
                collectable: vec![target],
                waiting: 0,
                live: 0,
            }
        );
    }

    #[test]
    fn tier2_key_is_lowercase_hex_and_verify_read_detects_bit_flips(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
    ) {
        let digest: Digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert!(verify_read(&digest, &payload));

        let mut corrupted = payload;
        let idx = flip_idx % corrupted.len();
        corrupted[idx] ^= 0x01;
        prop_assert!(!verify_read(&digest, &corrupted));
    }
}
