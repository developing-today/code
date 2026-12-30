//! Property-based integration tests for `id_worlds::creator_placement`.
//!
//! Covers `compute_signals` permutation invariance on unsorted publication
//! histories, `under_review` independence, `verify_served` discrepancy
//! reporting in definition order, `Recency` day-bound monotonicity, vacuous
//! and extra-world transparency isolation, and strict JSON serde round-trips.

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn sample_identity(name: String, version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "aa".repeat(32),
        name,
        version,
        content_hash: "bb".repeat(32),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Reversing or sorting `publication_times_ms` and toggling `under_review`
    /// never alters any computed signal (`continuity`, `update_recency`, or
    /// `transparency`).
    #[test]
    fn prop_compute_signals_permutation_and_review_invariant(
        now_days in 40_u64..=5_000,
        first_listed_offset_days in 0_u64..=90,
        pub_offsets_days in prop::collection::vec(0_u64..=90, 0..=16),
        worlds in prop::collection::vec("[a-z][a-z0-9-]{1,10}", 0..=6),
        transparency_worlds in prop::collection::vec("[a-z][a-z0-9-]{1,10}", 0..=6),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let first_listed_at_ms = now_ms.saturating_sub(first_listed_offset_days.saturating_mul(DAY_MS));
        let times: Vec<u64> = pub_offsets_days
            .iter()
            .map(|&d| now_ms.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();

        let base = ListingFacts {
            identity: sample_identity("prog".to_owned(), 1),
            first_listed_at_ms,
            publication_times_ms: times.clone(),
            worlds: worlds.clone(),
            transparency_worlds: transparency_worlds.clone(),
            under_review: false,
        };

        let mut reversed_times = times;
        reversed_times.reverse();
        let flipped = ListingFacts {
            identity: sample_identity("prog".to_owned(), 1),
            first_listed_at_ms,
            publication_times_ms: reversed_times,
            worlds,
            transparency_worlds,
            under_review: true,
        };

        let sig_base = compute_signals(&base, now_ms);
        let sig_flipped = compute_signals(&flipped, now_ms);
        prop_assert_eq!(sig_base, sig_flipped);
        prop_assert!(verify_served(&sig_base, &base, now_ms).is_ok());
        prop_assert!(verify_served(&sig_base, &flipped, now_ms).is_ok());
    }

    /// `update_recency` classifies non-empty histories strictly according to
    /// `RECENCY_FRESH_DAYS` and `RECENCY_RECENT_DAYS`, and treats future
    /// publication timestamps as zero days old (`Fresh`).
    #[test]
    fn prop_update_recency_day_bounds_and_future_clamping(
        now_days in 100_u64..=5_000,
        age_days in 0_u64..=120,
        future_delta_ms in 1_u64..=DAY_MS,
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let pub_ms = now_ms.saturating_sub(age_days.saturating_mul(DAY_MS));

        let facts = ListingFacts {
            identity: sample_identity("recency-app".to_owned(), 2),
            first_listed_at_ms: 0,
            publication_times_ms: vec![pub_ms],
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let rec = update_recency(&facts, now_ms);
        prop_assert_eq!(rec.age_days, Some(age_days));
        let expected_class = if age_days <= RECENCY_FRESH_DAYS {
            Recency::Fresh
        } else if age_days <= RECENCY_RECENT_DAYS {
            Recency::Recent
        } else {
            Recency::Stale
        };
        prop_assert_eq!(rec.recency, expected_class);

        let future_facts = ListingFacts {
            publication_times_ms: vec![now_ms.saturating_add(future_delta_ms)],
            ..facts
        };
        let future_rec = update_recency(&future_facts, now_ms);
        prop_assert_eq!(future_rec.age_days, Some(0));
        prop_assert_eq!(future_rec.recency, Recency::Fresh);
    }

    /// `publication_continuity` always reports `window_days == CONTINUITY_WINDOW_DAYS`,
    /// bounds `longest_gap_days <= CONTINUITY_WINDOW_DAYS`, and marks `continuous`
    /// iff `listed_before_window && longest_gap_days <= CONTINUITY_MAX_GAP_DAYS`.
    #[test]
    fn prop_continuity_invariants_and_window_bounds(
        now_days in 40_u64..=5_000,
        listed_age_days in 0_u64..=60,
        in_window_offsets in prop::collection::vec(0_u64..=CONTINUITY_WINDOW_DAYS, 0..=12),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let first_listed_at_ms = now_ms.saturating_sub(listed_age_days.saturating_mul(DAY_MS));
        let publication_times_ms: Vec<u64> = in_window_offsets
            .iter()
            .map(|&d| now_ms.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();

        let facts = ListingFacts {
            identity: sample_identity("cont-app".to_owned(), 3),
            first_listed_at_ms,
            publication_times_ms,
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };

        let cont = publication_continuity(&facts, now_ms);
        prop_assert_eq!(cont.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert!(cont.longest_gap_days <= CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            cont.listed_before_window,
            listed_age_days >= CONTINUITY_WINDOW_DAYS,
        );
        prop_assert_eq!(
            cont.continuous,
            cont.listed_before_window && cont.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS,
        );
    }

    /// `transparency_completeness` is vacuously complete for empty `worlds`,
    /// never exceeds `logged_worlds <= worlds`, and ignores extra unreferenced
    /// worlds present in `transparency_worlds`.
    #[test]
    fn prop_transparency_completeness_bounds_and_extra_world_isolation(
        worlds in prop::collection::vec("[a-z]{2,8}", 0..=8),
        extra_logged in prop::collection::vec("extra-[a-z]{2,6}", 0..=6),
    ) {
        let facts_empty_log = ListingFacts {
            identity: sample_identity("trans-app".to_owned(), 4),
            first_listed_at_ms: 0,
            publication_times_ms: Vec::new(),
            worlds: worlds.clone(),
            transparency_worlds: extra_logged.clone(),
            under_review: false,
        };
        let t_none = transparency_completeness(&facts_empty_log);
        prop_assert_eq!(t_none.worlds, u64::try_from(worlds.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(t_none.logged_worlds, 0);
        prop_assert_eq!(t_none.complete, worlds.is_empty());

        let mut all_logged = worlds.clone();
        all_logged.extend(extra_logged);
        let facts_full_log = ListingFacts {
            transparency_worlds: all_logged,
            ..facts_empty_log
        };
        let t_full = transparency_completeness(&facts_full_log);
        prop_assert_eq!(t_full.logged_worlds, t_full.worlds);
        prop_assert!(t_full.complete);
    }

    /// Perturbing any non-empty subset of the three served signals produces an
    /// `Err(Discrepancy)` whose `mismatched` list matches the perturbed subset
    /// in exact definition order (`Continuity`, `UpdateRecency`, `Transparency`),
    /// and `Discrepancy` round-trips cleanly through JSON.
    #[test]
    fn prop_verify_served_discrepancy_subset_order_and_serde_roundtrip(
        flip_cont in any::<bool>(),
        flip_rec in any::<bool>(),
        flip_trans in any::<bool>(),
        now_days in 50_u64..=1_000,
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let facts = ListingFacts {
            identity: sample_identity("verify-app".to_owned(), 7),
            first_listed_at_ms: now_ms.saturating_sub(40 * DAY_MS),
            publication_times_ms: vec![now_ms.saturating_sub(3 * DAY_MS)],
            worlds: vec!["w1".to_owned()],
            transparency_worlds: vec!["w1".to_owned()],
            under_review: false,
        };
        let recomputed = compute_signals(&facts, now_ms);
        let mut served = recomputed;
        let mut expected = Vec::new();
        if flip_cont {
            served.continuity.continuous = !served.continuity.continuous;
            expected.push(SignalKind::Continuity);
        }
        if flip_rec {
            served.update_recency.recency = Recency::Stale;
            expected.push(SignalKind::UpdateRecency);
        }
        if flip_trans {
            served.transparency.complete = !served.transparency.complete;
            expected.push(SignalKind::Transparency);
        }

        let res = verify_served(&served, &facts, now_ms);
        if expected.is_empty() {
            prop_assert!(res.is_ok());
        } else {
            let Err(discrepancy) = res else {
                return Err(TestCaseError::fail("expected discrepancy for perturbed signal"));
            };
            prop_assert_eq!(&discrepancy.mismatched, &expected);
            prop_assert_eq!(discrepancy.served, served);
            prop_assert_eq!(discrepancy.recomputed, recomputed);
            let Ok(encoded) = serde_json::to_string(&discrepancy) else {
                return Err(TestCaseError::fail("Discrepancy must serialize to JSON"));
            };
            let Ok(decoded) = serde_json::from_str::<Discrepancy>(&encoded) else {
                return Err(TestCaseError::fail("Discrepancy must deserialize from JSON"));
            };
            prop_assert_eq!(decoded, discrepancy);
        }

        // PlacementSignals JSON round-trip check.
        let Ok(sig_json) = serde_json::to_string(&recomputed) else {
            return Err(TestCaseError::fail("PlacementSignals must serialize"));
        };
        let Ok(sig_back) = serde_json::from_str::<PlacementSignals>(&sig_json) else {
            return Err(TestCaseError::fail("PlacementSignals must deserialize"));
        };
        prop_assert_eq!(sig_back, recomputed);
    }
}
