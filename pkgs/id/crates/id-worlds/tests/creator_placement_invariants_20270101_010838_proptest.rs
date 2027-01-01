//! Property-based invariant tests for `creator_placement` (#20785).
//!
//! Exercises deterministic featured-placement signals (`publication_continuity`,
//! `update_recency`, `transparency_completeness`, `compute_signals`) and
//! `verify_served` discrepancy reporting, including review-state independence,
//! publication-order permutation invariance, future timestamp clamping, and
//! canonical `SignalKind` mismatch ordering.

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, PlacementSignals,
    RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals,
    publication_continuity, transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        "[0-9a-f]{8,16}",
        "[a-z][a-z0-9_-]{0,15}",
        any::<u64>(),
        "[0-9a-f]{8,16}",
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "world-[a-z0-9]{1,6}".prop_map(String::from)
}

fn listing_facts_strategy() -> impl Strategy<Value = ListingFacts> {
    (
        identity_strategy(),
        0_u64..(1000 * DAY_MS),
        prop::collection::vec(0_u64..(1000 * DAY_MS), 0..16),
        prop::collection::vec(world_name_strategy(), 0..8),
        prop::collection::vec(world_name_strategy(), 0..8),
        any::<bool>(),
    )
        .prop_map(
            |(
                identity,
                first_listed_at_ms,
                publication_times_ms,
                worlds,
                transparency_worlds,
                under_review,
            )| ListingFacts {
                identity,
                first_listed_at_ms,
                publication_times_ms,
                worlds,
                transparency_worlds,
                under_review,
            },
        )
}

proptest! {
    #[test]
    fn signals_review_invariance_permutation_invariance_and_verify_reflexivity(
        facts in listing_facts_strategy(),
        now_ms in 0_u64..(1000 * DAY_MS),
        rotate_by in 0_usize..16_usize,
    ) {
        let base_signals = compute_signals(&facts, now_ms);
        prop_assert_eq!(verify_served(&base_signals, &facts, now_ms), Ok(()));

        let mut flipped = facts.clone();
        flipped.under_review = !facts.under_review;
        let flipped_signals = compute_signals(&flipped, now_ms);
        prop_assert_eq!(flipped_signals, base_signals);

        let mut permuted = facts.clone();
        permuted.publication_times_ms.reverse();
        if !permuted.publication_times_ms.is_empty() {
            let k = rotate_by % permuted.publication_times_ms.len();
            permuted.publication_times_ms.rotate_left(k);
        }
        prop_assert_eq!(
            publication_continuity(&permuted, now_ms),
            base_signals.continuity,
        );
        prop_assert_eq!(
            update_recency(&permuted, now_ms),
            base_signals.update_recency,
        );

        let c = base_signals.continuity;
        prop_assert_eq!(c.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            c.continuous,
            c.listed_before_window && c.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS,
        );
    }

    #[test]
    fn update_recency_thresholds_and_future_clamping(
        facts in listing_facts_strategy(),
        now_ms in any::<u64>(),
    ) {
        let rec = update_recency(&facts, now_ms);
        match facts.publication_times_ms.iter().copied().max() {
            None => {
                prop_assert_eq!(rec.age_days, None);
                prop_assert_eq!(rec.recency, Recency::Stale);
            }
            Some(newest) => {
                let expected_age = now_ms.saturating_sub(newest) / DAY_MS;
                prop_assert_eq!(rec.age_days, Some(expected_age));
                let expected_class = if expected_age <= RECENCY_FRESH_DAYS {
                    Recency::Fresh
                } else if expected_age <= RECENCY_RECENT_DAYS {
                    Recency::Recent
                } else {
                    Recency::Stale
                };
                prop_assert_eq!(rec.recency, expected_class);
            }
        }
    }

    #[test]
    fn transparency_monotonicity_and_discrepancy_subset_ordering(
        facts in listing_facts_strategy(),
        extra_logged in world_name_strategy(),
        now_ms in 0_u64..(1000 * DAY_MS),
        tamper_continuity in any::<bool>(),
        tamper_recency in any::<bool>(),
        tamper_transparency in any::<bool>(),
    ) {
        let t = transparency_completeness(&facts);
        prop_assert!(t.logged_worlds <= t.worlds);
        prop_assert_eq!(t.complete, t.logged_worlds == t.worlds);
        if facts.worlds.is_empty() {
            prop_assert!(t.complete);
        }

        let mut extended = facts.clone();
        extended.transparency_worlds.push(extra_logged);
        let t_ext = transparency_completeness(&extended);
        prop_assert_eq!(t_ext.worlds, t.worlds);
        prop_assert!(t_ext.logged_worlds >= t.logged_worlds);

        let recomputed = compute_signals(&facts, now_ms);
        let mut served: PlacementSignals = recomputed;
        let mut expected_kinds = Vec::new();
        if tamper_continuity {
            served.continuity.continuous = !served.continuity.continuous;
            expected_kinds.push(SignalKind::Continuity);
        }
        if tamper_recency {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected_kinds.push(SignalKind::UpdateRecency);
        }
        if tamper_transparency {
            served.transparency.complete = !served.transparency.complete;
            expected_kinds.push(SignalKind::Transparency);
        }

        let verdict = verify_served(&served, &facts, now_ms);
        if expected_kinds.is_empty() {
            prop_assert_eq!(verdict, Ok(()));
        } else {
            match verdict {
                Err(discrepancy) => {
                    prop_assert_eq!(discrepancy.identity, facts.identity);
                    prop_assert_eq!(discrepancy.mismatched, expected_kinds);
                    prop_assert_eq!(discrepancy.served, served);
                    prop_assert_eq!(discrepancy.recomputed, recomputed);
                }
                Ok(()) => prop_assert!(false, "expected Discrepancy for tampered served signals"),
            }
        }
    }
}
