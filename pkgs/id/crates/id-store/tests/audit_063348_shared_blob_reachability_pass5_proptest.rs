//! Pass-5 property-based audit tests for `id_store::shared_blob_reachability`.
//!
//! Covers `ReachabilityLedger` grace-period floor enforcement, incomplete-sweep
//! safety when any namespace has not reported, stale/unknown report rejection,
//! holder/reachability equivalence, grace-window expiration and resurrection
//! reset, and `tier2_key` / `verify_read` content-addressing invariants.

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn digest_from_tag(tag: u8) -> Digest {
    [tag; 32]
}

proptest! {
    #[test]
    fn grace_below_minimum_is_rejected_and_missing_reports_block_collection(
        short_grace in 0u64..MIN_GRACE_SECS,
        extra_grace in 0u64..100_000u64,
        now in 0u64..1_000_000u64,
    ) {
        let short = ReachabilityLedger::new(["ns-a", "ns-b"], short_grace);
        let grace_too_short = matches!(
            short,
            Err(ReachabilityError::GraceTooShort { grace_secs }) if grace_secs == short_grace
        );
        prop_assert!(grace_too_short);

        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a", "ns-b"], MIN_GRACE_SECS + extra_grace)
        else {
            return Err(TestCaseError::fail("valid grace should succeed"));
        };
        let stored: BTreeSet<Digest> = [digest_from_tag(1)].into_iter().collect();

        // Neither namespace has reported yet.
        let plan0 = ledger.sweep(&stored, now);
        prop_assert_eq!(
            plan0,
            SweepPlan::Incomplete {
                missing: vec!["ns-a".to_owned(), "ns-b".to_owned()]
            }
        );

        // Only ns-a reports: ns-b is still missing.
        prop_assert!(ledger.report("ns-a", 1, BTreeSet::new()).is_ok());
        let plan1 = ledger.sweep(&stored, now);
        prop_assert_eq!(
            plan1,
            SweepPlan::Incomplete {
                missing: vec!["ns-b".to_owned()]
            }
        );

        // Both report, then adding a new namespace makes sweep Incomplete again.
        prop_assert!(ledger.report("ns-b", 1, BTreeSet::new()).is_ok());
        let ready = matches!(ledger.sweep(&stored, now), SweepPlan::Ready { .. });
        prop_assert!(ready);
        ledger.add_namespace("ns-c");
        prop_assert_eq!(
            ledger.sweep(&stored, now),
            SweepPlan::Incomplete {
                missing: vec!["ns-c".to_owned()]
            }
        );
    }

    #[test]
    fn stale_and_unknown_reports_fail_and_holders_match_is_reachable(
        head_hi in 2u64..10_000u64,
        head_lo_delta in 1u64..2u64,
        tags_a in prop::collection::btree_set(1u8..20u8, 0..6),
        tags_b in prop::collection::btree_set(1u8..20u8, 0..6),
    ) {
        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a", "ns-b"], MIN_GRACE_SECS) else {
            return Ok(());
        };

        prop_assert!(matches!(
            ledger.report("ns-unknown", 1, BTreeSet::new()),
            Err(ReachabilityError::UnknownNamespace(_))
        ));

        let roots_a: BTreeSet<Digest> = tags_a.iter().copied().map(digest_from_tag).collect();
        let roots_b: BTreeSet<Digest> = tags_b.iter().copied().map(digest_from_tag).collect();

        prop_assert!(ledger.report("ns-a", head_hi, roots_a.clone()).is_ok());
        prop_assert!(ledger.report("ns-b", head_hi, roots_b.clone()).is_ok());

        let stale_head = head_hi.saturating_sub(head_lo_delta);
        let stale = matches!(
            ledger.report("ns-a", stale_head, BTreeSet::new()),
            Err(ReachabilityError::StaleReport { held, reported, .. })
                if held == head_hi && reported == stale_head
        );
        prop_assert!(stale);

        // Same head is allowed (replaces report).
        prop_assert!(ledger.report("ns-a", head_hi, roots_a.clone()).is_ok());

        for tag in 1u8..20u8 {
            let d = digest_from_tag(tag);
            let holders = ledger.holders(&d);
            let reachable = ledger.is_reachable(&d);
            prop_assert_eq!(reachable, !holders.is_empty());
            prop_assert_eq!(holders.contains(&"ns-a"), roots_a.contains(&d));
            prop_assert_eq!(holders.contains(&"ns-b"), roots_b.contains(&d));
        }
    }

    #[test]
    fn grace_expiration_and_resurrection_reset_govern_collectability(
        extra_grace in 0u64..10_000u64,
        t0 in 1_000u64..1_000_000u64,
    ) {
        let grace = MIN_GRACE_SECS.saturating_add(extra_grace);
        let Ok(mut ledger) = ReachabilityLedger::new(["ns-a", "ns-b"], grace) else {
            return Ok(());
        };
        let target = digest_from_tag(7);
        let stored: BTreeSet<Digest> = [target].into_iter().collect();

        prop_assert!(ledger.report("ns-a", 1, BTreeSet::new()).is_ok());
        prop_assert!(ledger.report("ns-b", 1, BTreeSet::new()).is_ok());

        // First sweep marks unreachable_since = t0; still waiting.
        let p0 = ledger.sweep(&stored, t0);
        prop_assert_eq!(
            p0,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // Just before grace elapses: still waiting.
        let before_end = t0.saturating_add(grace.saturating_sub(1));
        let p1 = ledger.sweep(&stored, before_end);
        prop_assert_eq!(
            p1,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // Resurrect in ns-b before collection: becomes live and clears grace timer.
        let mut live_set = BTreeSet::new();
        live_set.insert(target);
        prop_assert!(ledger.report("ns-b", 2, live_set).is_ok());
        let p_live = ledger.sweep(&stored, t0.saturating_add(grace));
        prop_assert_eq!(
            p_live,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 0,
                live: 1,
            }
        );

        // Drop again at t_drop: must wait a fresh grace window from t_drop.
        let t_drop = t0.saturating_add(grace).saturating_add(10);
        prop_assert!(ledger.report("ns-b", 3, BTreeSet::new()).is_ok());
        let p_wait = ledger.sweep(&stored, t_drop);
        prop_assert_eq!(
            p_wait,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        let p_collect = ledger.sweep(&stored, t_drop.saturating_add(grace));
        prop_assert_eq!(
            p_collect,
            SweepPlan::Ready {
                collectable: vec![target],
                waiting: 0,
                live: 0,
            }
        );
    }

    #[test]
    fn tier2_key_and_verify_read_match_blake3_digest(
        bytes in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
    ) {
        let digest: Digest = *blake3::hash(&bytes).as_bytes();
        let key = tier2_key(&digest);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert!(verify_read(&digest, &bytes));

        let mut tampered = bytes.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(!verify_read(&digest, &tampered));
    }
}
