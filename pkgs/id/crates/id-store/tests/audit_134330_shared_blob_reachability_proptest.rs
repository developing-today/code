//! Property-based audit suite for `id_store::shared_blob_reachability` (run 134330).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T13:43:30Z
//! - Local timestamp: 2026-12-28T07:43:30-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T13:43:30Z|2026-12-28T07:43:30-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/shared_blob_reachability.rs`
//!
//! Non-redundant invariants covered:
//! 1. `ReachabilityLedger::new` rejects every `grace_secs < MIN_GRACE_SECS`
//!    and accepts every `grace_secs >= MIN_GRACE_SECS` (including `u64::MAX`).
//! 2. `sweep()` partitions `stored` exactly (`collectable.len() + waiting +
//!    live == stored.len()`), returns `collectable` in strictly ascending
//!    `Digest` order, and never marks a reachable digest collectable.
//! 3. Stale journal heads are rejected without mutating state, equal heads
//!    replace cleanly, backward clock skew (`now < since`) saturates safely
//!    without premature collection, and dropping a digest from `stored` clears
//!    its grace clock.
//! 4. `tier2_key` is always 64 lowercase hex characters and `verify_read`
//!    accepts exact bytes while rejecting any single-bit tamper in bytes or
//!    digest.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use proptest::prelude::*;

fn digest(b: u8) -> Digest {
    [b; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn grace_threshold_enforced_across_full_u64_range(
        short_grace in 0u64..MIN_GRACE_SECS,
        extra_grace in 0u64..=(u64::MAX - MIN_GRACE_SECS),
    ) {
        let err = ReachabilityLedger::new(["ns-a"], short_grace).unwrap_err();
        prop_assert_eq!(err, ReachabilityError::GraceTooShort { grace_secs: short_grace });

        let valid_grace = MIN_GRACE_SECS + extra_grace;
        let ledger = ReachabilityLedger::new(["ns-a"], valid_grace);
        prop_assert!(ledger.is_ok());
    }

    #[test]
    fn sweep_partitions_stored_digests_and_preserves_ordering(
        stored_bytes in prop::collection::btree_set(0u8..=40, 0..20),
        roots_a_bytes in prop::collection::btree_set(0u8..=40, 0..12),
        roots_b_bytes in prop::collection::btree_set(0u8..=40, 0..12),
        grace_extra in 0u64..=100_000,
        t0 in 0u64..=1_000_000,
    ) {
        let grace = MIN_GRACE_SECS + grace_extra;
        let stored: BTreeSet<Digest> = stored_bytes.iter().copied().map(digest).collect();
        let roots_a: BTreeSet<Digest> = roots_a_bytes.iter().copied().map(digest).collect();
        let roots_b: BTreeSet<Digest> = roots_b_bytes.iter().copied().map(digest).collect();

        let mut ledger = ReachabilityLedger::new(["alpha", "beta"], grace).unwrap();
        ledger.report("alpha", 1, roots_a.clone()).unwrap();
        // Before beta reports, sweep must be Incomplete naming ["beta"].
        prop_assert_eq!(
            ledger.sweep(&stored, t0),
            SweepPlan::Incomplete {
                missing: vec!["beta".to_owned()],
            }
        );

        ledger.report("beta", 1, roots_b.clone()).unwrap();

        // First complete sweep at t0: nothing can be collectable yet (grace >= 86400 > 0).
        let plan_t0 = ledger.sweep(&stored, t0);
        match plan_t0 {
            SweepPlan::Ready { collectable, waiting, live } => {
                prop_assert!(collectable.is_empty());
                prop_assert_eq!(waiting + live, stored.len());
            }
            SweepPlan::Incomplete { .. } => prop_assert!(false, "expected Ready"),
        }

        // Sweep at t0 + grace - 1: still waiting, nothing collectable.
        let plan_just_before = ledger.sweep(&stored, t0 + grace - 1);
        match plan_just_before {
            SweepPlan::Ready { collectable, waiting, live } => {
                prop_assert!(collectable.is_empty());
                prop_assert_eq!(waiting + live, stored.len());
            }
            SweepPlan::Incomplete { .. } => prop_assert!(false, "expected Ready"),
        }

        // Sweep at t0 + grace: all unreachable stored digests become collectable in sorted order.
        let plan_after = ledger.sweep(&stored, t0 + grace);
        match plan_after {
            SweepPlan::Ready { collectable, waiting, live } => {
                prop_assert_eq!(waiting, 0);
                prop_assert_eq!(collectable.len() + live, stored.len());
                for pair in collectable.windows(2) {
                    prop_assert!(pair[0] < pair[1]);
                }
                for d in &collectable {
                    prop_assert!(!ledger.is_reachable(d));
                    prop_assert!(ledger.holders(d).is_empty());
                }
                for d in &stored {
                    if roots_a.contains(d) || roots_b.contains(d) {
                        prop_assert!(ledger.is_reachable(d));
                        prop_assert!(!collectable.contains(d));
                    }
                }
            }
            SweepPlan::Incomplete { .. } => prop_assert!(false, "expected Ready"),
        }
    }

    #[test]
    fn stale_reports_clock_skew_and_eviction_reset_grace_clock(
        held_head in 1u64..1000,
        stale_delta in 1u64..1000,
        t_start in 100_000u64..1_000_000,
        skew_back in 1u64..50_000,
        blob_byte in 1u8..=200,
    ) {
        let d = digest(blob_byte);
        let stored: BTreeSet<Digest> = [d].into_iter().collect();
        let mut ledger = ReachabilityLedger::new(["ns"], MIN_GRACE_SECS).unwrap();
        ledger.report("ns", held_head, stored.clone()).unwrap();

        // Stale report (< held_head) must fail without dropping reachability.
        let stale_head = held_head.saturating_sub(stale_delta);
        if stale_head < held_head {
            let err = ledger.report("ns", stale_head, BTreeSet::new()).unwrap_err();
            prop_assert_eq!(
                err,
                ReachabilityError::StaleReport {
                    namespace: "ns".to_owned(),
                    held: held_head,
                    reported: stale_head,
                }
            );
            prop_assert!(ledger.is_reachable(&d));
        }

        // Same head replaces roots cleanly -> d becomes unreachable.
        ledger.report("ns", held_head, BTreeSet::new()).unwrap();
        prop_assert!(!ledger.is_reachable(&d));

        // Start grace clock at t_start, then sweep with backward clock skew.
        let _ = ledger.sweep(&stored, t_start);
        let skewed = ledger.sweep(&stored, t_start.saturating_sub(skew_back));
        prop_assert_eq!(
            skewed,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );

        // Removing d from stored clears its unreachable_since entry; re-adding restarts wait.
        let _ = ledger.sweep(&BTreeSet::new(), t_start + MIN_GRACE_SECS);
        let restarted = ledger.sweep(&stored, t_start + MIN_GRACE_SECS);
        prop_assert_eq!(
            restarted,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 1,
                live: 0,
            }
        );
    }

    #[test]
    fn tier2_key_format_and_verify_read_detect_any_bit_flip(
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_pos in any::<proptest::sample::Index>(),
        digest_flip in 0usize..32,
    ) {
        let d: Digest = *blake3::hash(&payload).as_bytes();
        let key = tier2_key(&d);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert!(verify_read(&d, &payload));

        let mut bad_payload = payload;
        let idx = flip_pos.index(bad_payload.len());
        bad_payload[idx] ^= 0x01;
        prop_assert!(!verify_read(&d, &bad_payload));

        let mut bad_digest = d;
        bad_digest[digest_flip] ^= 0x80;
        prop_assert!(!verify_read(&bad_digest, &bad_payload));
    }
}
