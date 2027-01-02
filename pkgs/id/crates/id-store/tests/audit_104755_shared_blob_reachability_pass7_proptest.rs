//! Pass 7 Batch 4 (`104755`) integration property tests for
//! `id_store::shared_blob_reachability` (`Refs #4405`, `Refs #8750`).

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn small_digest_strategy() -> impl Strategy<Value = Digest> {
    (0u8..16u8).prop_map(|b| [b; 32])
}

proptest! {
    #[test]
    fn reachability_ledger_rejects_grace_below_min(
        grace_below in 0u64..MIN_GRACE_SECS,
        extra in 0u64..1_000_000u64,
    ) {
        let err = ReachabilityLedger::new(["ns-a"], grace_below);
        prop_assert_eq!(
            err.err(),
            Some(ReachabilityError::GraceTooShort {
                grace_secs: grace_below
            })
        );

        let grace_ok = MIN_GRACE_SECS.saturating_add(extra);
        let ok = ReachabilityLedger::new(["ns-a", "ns-b"], grace_ok);
        prop_assert!(ok.is_ok());
    }

    #[test]
    fn reachability_ledger_incomplete_until_all_report_and_heads_monotonic(
        namespaces in prop::collection::btree_set("ns-[a-z]{1,6}", 2..6),
        head_a in 1u64..10_000u64,
        stale_delta in 1u64..10_000u64,
        stored in prop::collection::btree_set(small_digest_strategy(), 0..8),
        now in 1u64..1_000_000u64,
    ) {
        let ns_list: Vec<String> = namespaces.iter().cloned().collect();
        let mut ledger = ReachabilityLedger::new(ns_list.iter().cloned(), MIN_GRACE_SECS)
            .map_err(|e| TestCaseError::fail(format!("new failed: {e}")))?;

        let unknown_err = ledger.report("ns-unregistered", head_a, BTreeSet::new());
        prop_assert_eq!(
            unknown_err,
            Err(ReachabilityError::UnknownNamespace("ns-unregistered".to_owned()))
        );

        // Report all except the last namespace: sweep must remain Incomplete with exact missing list.
        let reported_count = ns_list.len() - 1;
        for ns in &ns_list[..reported_count] {
            ledger
                .report(ns, head_a, BTreeSet::new())
                .map_err(|e| TestCaseError::fail(format!("report failed: {e}")))?;
        }
        let plan = ledger.sweep(&stored, now);
        prop_assert_eq!(
            plan,
            SweepPlan::Incomplete {
                missing: vec![ns_list[reported_count].clone()]
            }
        );

        // Stale head on an already-reported namespace must be rejected.
        let stale_head = head_a.saturating_sub(stale_delta);
        if stale_head < head_a {
            let stale_err = ledger.report(&ns_list[0], stale_head, BTreeSet::new());
            prop_assert_eq!(
                stale_err,
                Err(ReachabilityError::StaleReport {
                    namespace: ns_list[0].clone(),
                    held: head_a,
                    reported: stale_head,
                })
            );
        }

        // Equal head replaces cleanly.
        let eq_res = ledger.report(&ns_list[0], head_a, BTreeSet::new());
        prop_assert!(eq_res.is_ok());

        // Final namespace reports -> sweep becomes Ready.
        ledger
            .report(&ns_list[reported_count], head_a, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("final report failed: {e}")))?;
        let ready = ledger.sweep(&stored, now);
        let ready_is_ready = matches!(ready, SweepPlan::Ready { .. });
        prop_assert!(ready_is_ready);
    }

    #[test]
    fn reachability_sweep_partition_and_grace_boundary(
        roots_a in prop::collection::btree_set(small_digest_strategy(), 0..6),
        roots_b in prop::collection::btree_set(small_digest_strategy(), 0..6),
        stored in prop::collection::btree_set(small_digest_strategy(), 0..10),
        grace_extra in 0u64..86_400u64,
        t0 in 1_000_000u64..2_000_000_000u64,
    ) {
        let grace = MIN_GRACE_SECS.saturating_add(grace_extra);
        let mut ledger = ReachabilityLedger::new(["ns-a", "ns-b"], grace)
            .map_err(|e| TestCaseError::fail(format!("new failed: {e}")))?;
        ledger
            .report("ns-a", 1, roots_a.clone())
            .map_err(|e| TestCaseError::fail(format!("report a failed: {e}")))?;
        ledger
            .report("ns-b", 1, roots_b.clone())
            .map_err(|e| TestCaseError::fail(format!("report b failed: {e}")))?;

        let union: BTreeSet<Digest> = roots_a.union(&roots_b).copied().collect();
        for d in &stored {
            let expected_reachable = union.contains(d);
            prop_assert_eq!(ledger.is_reachable(d), expected_reachable);
            prop_assert_eq!(!ledger.holders(d).is_empty(), expected_reachable);
        }

        let expected_live = stored.iter().filter(|d| union.contains(*d)).count();
        let expected_unreach: Vec<Digest> = stored
            .iter()
            .filter(|d| !union.contains(*d))
            .copied()
            .collect();

        // First sweep starts grace clock for all unreachable stored blobs.
        let p0 = ledger.sweep(&stored, t0);
        prop_assert_eq!(
            p0,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: expected_unreach.len(),
                live: expected_live,
            }
        );

        // One second before grace expires: still waiting.
        let p_before = ledger.sweep(&stored, t0.saturating_add(grace - 1));
        prop_assert_eq!(
            p_before,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: expected_unreach.len(),
                live: expected_live,
            }
        );

        // Exactly at grace boundary: all unreachable blobs become collectable in digest order.
        let p_at = ledger.sweep(&stored, t0.saturating_add(grace));
        prop_assert_eq!(
            p_at,
            SweepPlan::Ready {
                collectable: expected_unreach.clone(),
                waiting: 0,
                live: expected_live,
            }
        );
    }

    #[test]
    fn reachability_resurrection_resets_grace_clock(
        blob in small_digest_strategy(),
        t0 in 1_000_000u64..1_000_000_000u64,
        mid_offset in 1u64..(MIN_GRACE_SECS / 2),
        drop_offset in 1u64..(MIN_GRACE_SECS / 2),
    ) {
        let mut ledger = ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS)
            .map_err(|e| TestCaseError::fail(format!("new failed: {e}")))?;
        let stored: BTreeSet<Digest> = [blob].into_iter().collect();

        // Initially unreachable at t0.
        ledger
            .report("ns-a", 1, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("report 1 failed: {e}")))?;
        let _ = ledger.sweep(&stored, t0);

        // Becomes reachable at t1: clears grace clock.
        let t1 = t0.saturating_add(mid_offset);
        ledger
            .report("ns-a", 2, stored.clone())
            .map_err(|e| TestCaseError::fail(format!("report 2 failed: {e}")))?;
        let p1 = ledger.sweep(&stored, t1);
        prop_assert_eq!(
            p1,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 0,
                live: 1,
            }
        );

        // Becomes unreachable again at t2 > t0: grace restarts from t2.
        let t2 = t1.saturating_add(drop_offset);
        ledger
            .report("ns-a", 3, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("report 3 failed: {e}")))?;
        let _ = ledger.sweep(&stored, t2);

        // At t0 + MIN_GRACE_SECS (< t2 + MIN_GRACE_SECS), must NOT be collectable yet.
        let p_old_deadline = ledger.sweep(&stored, t0.saturating_add(MIN_GRACE_SECS));
        prop_assert_eq!(
            p_old_deadline,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // At t2 + MIN_GRACE_SECS, becomes collectable.
        let p_new_deadline = ledger.sweep(&stored, t2.saturating_add(MIN_GRACE_SECS));
        prop_assert_eq!(
            p_new_deadline,
            SweepPlan::Ready {
                collectable: vec![blob],
                waiting: 0,
                live: 0,
            }
        );
    }

    #[test]
    fn tier2_key_is_64_char_lowercase_hex_and_verify_read_detects_bitflip(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<prop::sample::Index>(),
        flip_bit in 0u8..8u8,
    ) {
        let digest: Digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        let decoded = hex::decode(&key)
            .map_err(|e| TestCaseError::fail(format!("hex decode failed: {e}")))?;
        prop_assert_eq!(decoded.as_slice(), digest.as_slice());

        prop_assert!(verify_read(&digest, &payload));

        let mut corrupted = payload;
        let idx = flip_idx.index(corrupted.len());
        corrupted[idx] ^= 1u8 << flip_bit;
        prop_assert!(!verify_read(&digest, &corrupted));
    }
}
