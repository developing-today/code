//! Property-based tests for `id_worlds::creator_placement` signals and discrepancy reporting.

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn sample_identity(version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
        name: "demo-world-program".to_string(),
        version,
        content_hash: "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
            .to_string(),
    }
}

fn arb_world_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "alpha".to_string(),
        "beta".to_string(),
        "gamma".to_string(),
        "delta".to_string(),
        "epsilon".to_string(),
    ])
}

proptest! {
    #[test]
    fn under_review_and_publication_order_do_not_affect_signals(
        version in 1_u64..1000,
        first_listed_at_ms in 0_u64..(200 * DAY_MS),
        now_ms in 0_u64..(200 * DAY_MS),
        mut pub_times in prop::collection::vec(0_u64..(200 * DAY_MS), 0..16),
        worlds in prop::collection::vec(arb_world_name(), 0..8),
        transparency_worlds in prop::collection::vec(arb_world_name(), 0..8),
        under_review in any::<bool>(),
    ) {
        let base_facts = ListingFacts {
            identity: sample_identity(version),
            first_listed_at_ms,
            publication_times_ms: pub_times.clone(),
            worlds: worlds.clone(),
            transparency_worlds: transparency_worlds.clone(),
            under_review,
        };
        let flipped_review = ListingFacts {
            under_review: !under_review,
            ..base_facts.clone()
        };
        pub_times.reverse();
        let reversed_pubs = ListingFacts {
            publication_times_ms: pub_times,
            ..base_facts.clone()
        };

        let s_base = compute_signals(&base_facts, now_ms);
        let s_flipped = compute_signals(&flipped_review, now_ms);
        let s_reversed = compute_signals(&reversed_pubs, now_ms);

        prop_assert_eq!(s_base, s_flipped);
        prop_assert_eq!(s_base, s_reversed);
        prop_assert!(verify_served(&s_base, &base_facts, now_ms).is_ok());
    }

    #[test]
    fn continuity_window_and_edge_gap_bounds(
        first_listed_at_ms in 0_u64..(120 * DAY_MS),
        now_ms in 0_u64..(120 * DAY_MS),
        pub_times in prop::collection::vec(0_u64..(120 * DAY_MS), 0..16),
    ) {
        let facts = ListingFacts {
            identity: sample_identity(1),
            first_listed_at_ms,
            publication_times_ms: pub_times.clone(),
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let c = publication_continuity(&facts, now_ms);
        let window_start = now_ms.saturating_sub(CONTINUITY_WINDOW_DAYS * DAY_MS);

        prop_assert_eq!(c.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(c.listed_before_window, first_listed_at_ms <= window_start);
        prop_assert_eq!(
            c.continuous,
            c.listed_before_window && c.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        let mut with_outside = pub_times;
        if window_start > 0 {
            with_outside.push(window_start - 1);
        }
        if let Some(future_ts) = now_ms.checked_add(1) {
            with_outside.push(future_ts);
        }
        let facts_outside = ListingFacts {
            publication_times_ms: with_outside,
            ..facts
        };
        prop_assert_eq!(c, publication_continuity(&facts_outside, now_ms));
    }

    #[test]
    fn update_recency_thresholds_and_empty_behavior(
        now_ms in 0_u64..(200 * DAY_MS),
        pub_times in prop::collection::vec(0_u64..(220 * DAY_MS), 0..12),
    ) {
        let facts = ListingFacts {
            identity: sample_identity(2),
            first_listed_at_ms: 0,
            publication_times_ms: pub_times.clone(),
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let rec = update_recency(&facts, now_ms);

        match pub_times.iter().max().copied() {
            None => {
                prop_assert_eq!(rec.age_days, None);
                prop_assert_eq!(rec.recency, Recency::Stale);
            }
            Some(newest) => {
                let expected_age = now_ms.saturating_sub(newest) / DAY_MS;
                let expected_class = if expected_age <= RECENCY_FRESH_DAYS {
                    Recency::Fresh
                } else if expected_age <= RECENCY_RECENT_DAYS {
                    Recency::Recent
                } else {
                    Recency::Stale
                };
                prop_assert_eq!(rec.age_days, Some(expected_age));
                prop_assert_eq!(rec.recency, expected_class);
            }
        }
    }

    #[test]
    fn transparency_completeness_and_discrepancy_subset_reporting(
        now_ms in 0_u64..(100 * DAY_MS),
        worlds in prop::collection::vec(arb_world_name(), 0..8),
        transparency_worlds in prop::collection::vec(arb_world_name(), 0..8),
        mask in 1_u8..=7_u8,
    ) {
        let facts = ListingFacts {
            identity: sample_identity(3),
            first_listed_at_ms: 0,
            publication_times_ms: vec![now_ms],
            worlds: worlds.clone(),
            transparency_worlds,
            under_review: false,
        };
        let t = transparency_completeness(&facts);
        prop_assert!(t.logged_worlds <= t.worlds);
        prop_assert_eq!(t.complete, t.logged_worlds == t.worlds);
        if worlds.is_empty() {
            prop_assert_eq!(t.worlds, 0);
            prop_assert_eq!(t.logged_worlds, 0);
            prop_assert!(t.complete);
        }

        let recomputed = compute_signals(&facts, now_ms);
        let mut served: PlacementSignals = recomputed;
        let mut expected_kinds = Vec::new();
        if (mask & 1) != 0 {
            served.continuity.continuous = !served.continuity.continuous;
            expected_kinds.push(SignalKind::Continuity);
        }
        if (mask & 2) != 0 {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected_kinds.push(SignalKind::UpdateRecency);
        }
        if (mask & 4) != 0 {
            served.transparency.complete = !served.transparency.complete;
            expected_kinds.push(SignalKind::Transparency);
        }

        let err = verify_served(&served, &facts, now_ms);
        prop_assert!(err.is_err());
        if let Err(discrepancy) = err {
            prop_assert_eq!(discrepancy.identity.clone(), facts.identity);
            prop_assert_eq!(discrepancy.mismatched.clone(), expected_kinds);
            prop_assert_eq!(discrepancy.served, served);
            prop_assert_eq!(discrepancy.recomputed, recomputed);

            let encoded = serde_json::to_string(&discrepancy);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded: Result<Discrepancy, _> = serde_json::from_str(&json_str);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtrip) = decoded {
                    prop_assert_eq!(roundtrip, discrepancy);
                }
            }
        }
    }
}
