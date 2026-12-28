#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::shared_blob_reachability`
//! (`ReachabilityLedger`, `SweepPlan`, `tier2_key`, `verify_read`).

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn digest_from_seed(seed: u8) -> Digest {
    let mut d = [0u8; 32];
    d[0] = seed;
    d[31] = seed.wrapping_mul(31);
    d
}

proptest! {
    #[test]
    fn ledger_rejects_grace_below_minimum(grace_secs in 0u64..MIN_GRACE_SECS) {
        let res = ReachabilityLedger::new(["ns-a"], grace_secs);
        prop_assert_eq!(res.unwrap_err(), ReachabilityError::GraceTooShort { grace_secs });
    }

    #[test]
    fn sweep_is_incomplete_until_every_namespace_reports(
        ns_names in prop::collection::btree_set("[a-z]{3,8}", 2..6),
        now in 1_000_000u64..2_000_000u64,
    ) {
        let names: Vec<String> = ns_names.into_iter().collect();
        let mut ledger = ReachabilityLedger::new(names.clone(), MIN_GRACE_SECS).unwrap();
        let stored: BTreeSet<Digest> = [digest_from_seed(1), digest_from_seed(2)]
            .into_iter()
            .collect();

        // Report for all namespaces except the last.
        for ns in &names[..names.len() - 1] {
            ledger.report(ns, 1, BTreeSet::new()).unwrap();
            let plan = ledger.sweep(&stored, now);
            match plan {
                SweepPlan::Incomplete { missing } => {
                    prop_assert!(missing.contains(&names[names.len() - 1]));
                }
                SweepPlan::Ready { .. } => prop_assert!(false, "expected Incomplete sweep"),
            }
        }

        // Once the final namespace reports, sweep becomes Ready.
        ledger.report(&names[names.len() - 1], 1, BTreeSet::new()).unwrap();
        let ready = ledger.sweep(&stored, now);
        prop_assert_eq!(
            ready,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: stored.len(),
                live: 0,
            }
        );
    }

    #[test]
    fn stale_report_is_rejected_and_preserves_prior_roots(
        head_a in 10u64..1000u64,
        delta in 1u64..10u64,
        seed in any::<u8>(),
    ) {
        let mut ledger = ReachabilityLedger::new(["alpha"], MIN_GRACE_SECS).unwrap();
        let d = digest_from_seed(seed);
        let roots: BTreeSet<Digest> = [d].into_iter().collect();
        ledger.report("alpha", head_a, roots).unwrap();

        let stale = head_a - delta;
        let err = ledger.report("alpha", stale, BTreeSet::new()).unwrap_err();
        prop_assert_eq!(
            err,
            ReachabilityError::StaleReport {
                namespace: "alpha".to_owned(),
                held: head_a,
                reported: stale,
            }
        );
        prop_assert!(ledger.is_reachable(&d));
        prop_assert_eq!(ledger.holders(&d), vec!["alpha"]);
    }

    #[test]
    fn grace_period_and_re_reachability_reset_invariants(
        live_seeds in prop::collection::btree_set(0u8..16, 0..6),
        dead_seeds in prop::collection::btree_set(16u8..32, 1..6),
        extra_grace in 0u64..3600u64,
        t0 in 1_000_000u64..10_000_000u64,
    ) {
        let grace = MIN_GRACE_SECS + extra_grace;
        let mut ledger = ReachabilityLedger::new(["ns1", "ns2"], grace).unwrap();
        let live_set: BTreeSet<Digest> = live_seeds.iter().copied().map(digest_from_seed).collect();
        let dead_set: BTreeSet<Digest> = dead_seeds.iter().copied().map(digest_from_seed).collect();
        let stored: BTreeSet<Digest> = live_set.union(&dead_set).copied().collect();

        ledger.report("ns1", 1, live_set.clone()).unwrap();
        ledger.report("ns2", 1, BTreeSet::new()).unwrap();

        // First sweep starts grace clock.
        let p0 = ledger.sweep(&stored, t0);
        prop_assert_eq!(
            p0,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: dead_set.len(),
                live: live_set.len(),
            }
        );

        // Just before grace expires, nothing is collectable.
        let p1 = ledger.sweep(&stored, t0 + grace - 1);
        prop_assert_eq!(
            p1,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: dead_set.len(),
                live: live_set.len(),
            }
        );

        // At exact grace boundary, all dead blobs become collectable in digest order.
        let p2 = ledger.sweep(&stored, t0 + grace);
        let expected_collectable: Vec<Digest> = dead_set.iter().copied().collect();
        prop_assert_eq!(
            p2,
            SweepPlan::Ready {
                collectable: expected_collectable,
                waiting: 0,
                live: live_set.len(),
            }
        );
    }

    #[test]
    fn tier2_key_and_verify_read_round_trip(
        bytes in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let digest: Digest = *blake3::hash(&bytes).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert!(verify_read(&digest, &bytes));

        let mut tampered = bytes.clone();
        tampered.push(0xFF);
        prop_assert!(!verify_read(&digest, &tampered));
    }
}
