//! Property-based tests for `id_caps::query_ceiling` and `id_caps::world_limits`.
//!
//! Producer run: 2026-12-30T19:53:24Z (2026-12-30T13:53:24-06:00)
//! Seed: Gemini|2026-12-30T19:53:24Z|2026-12-30T13:53:24-06:00
//! Refs #4403, Refs #25105

use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn frontier_at(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn query_ceiling_attenuation_expiry_and_admits_invariants(
        graph_byte in any::<u8>(),
        digest_byte in any::<u8>(),
        ceiling_seq in 0u64..10_000u64,
        probe_seq in 0u64..10_000u64,
        expires_at in 0u64..100_000u64,
        now in 0u64..100_000u64,
        new_expiry in 0u64..100_000u64,
    ) {
        let cap = CeilingQueryCap {
            graph: LogicalGraphId::new([graph_byte; 32]),
            query_digest: [digest_byte; 32],
            ceiling: frontier_at("feed", ceiling_seq),
            expires_at,
        };

        // Expiry & remaining TTL invariants.
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.remaining_ttl_secs(now) == 0, cap.is_expired(now));

        // Freshness ceiling admission monotonicity on the same input.
        let probe = frontier_at("feed", probe_seq);
        prop_assert_eq!(cap.admits(&probe), probe_seq <= ceiling_seq);

        // Incomparable input is never admitted.
        let disjoint = frontier_at("other_feed", 0);
        prop_assert!(!cap.admits(&disjoint));

        // Attenuation enforces both expiry <= self.expires_at and ceiling <= self.ceiling.
        let atten = cap.attenuate(new_expiry, probe);
        if new_expiry > expires_at {
            prop_assert_eq!(
                atten,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_expiry,
                })
            );
        } else if probe_seq > ceiling_seq {
            prop_assert_eq!(atten, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            prop_assert!(atten.is_ok());
            if let Ok(narrowed) = atten {
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.expires_at, new_expiry);
                prop_assert!(cap.admits(&narrowed.ceiling));
            }
        }

        // Incomparable ceiling fails closed when expiry is valid.
        let inc = cap.attenuate(expires_at, disjoint);
        prop_assert_eq!(inc, Err(CeilingAttenuateError::IncomparableCeiling));
        prop_assert_eq!(
            CeilingAttenuateError::IncomparableCeiling.code(),
            "cap_incomparable_ceiling"
        );
    }

    #[test]
    fn world_memory_budget_charge_release_and_utilization_invariants(
        limit in 0u64..10_000_000u64,
        charges in prop::collection::vec(0u64..2_000_000u64, 0..20),
        releases in prop::collection::vec(0u64..2_000_000u64, 0..20),
        payload_len in 0usize..1_000_000usize,
    ) {
        prop_assert!(MAX_WORLD_MODULE_BYTES > 0);
        prop_assert!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES >= WORLD_MEMORY_BASE_BYTES);
        prop_assert_eq!(
            journal_entry_charge(payload_len),
            (payload_len as u64).saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );

        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);
        prop_assert!(!budget.has_refusals());

        let mut expected_charged: u64 = 0;
        let mut expected_hw: u64 = 0;
        let mut expected_refusals: u64 = 0;

        for amt in charges {
            let before = budget.charged_bytes();
            let res = budget.try_charge(amt);
            match expected_charged.checked_add(amt) {
                Some(total) if total <= limit => {
                    prop_assert_eq!(res, Ok(()));
                    expected_charged = total;
                    expected_hw = expected_hw.max(total);
                }
                _ => {
                    expected_refusals += 1;
                    prop_assert!(res.is_err());
                    if let Err(refusal) = res {
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, before);
                        prop_assert_eq!(refusal.requested_bytes, amt);
                        prop_assert_eq!(
                            refusal.deficit_bytes(),
                            before.saturating_add(amt).saturating_sub(limit)
                        );
                    }
                    // Refusal never mutates charged_bytes.
                    prop_assert_eq!(budget.charged_bytes(), before);
                }
            }
            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hw);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.utilization_bps() <= budget.high_water_bps());
        }

        for rel in releases {
            budget.release(rel);
            expected_charged = expected_charged.saturating_sub(rel);
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hw);
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit);
        }
    }
}
