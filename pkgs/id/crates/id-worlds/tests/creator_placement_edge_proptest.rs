//! Property-based edge tests for `id_worlds::creator_placement` (Refs #20785).

use proptest::prelude::*;

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;

fn identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        "[0-9a-f]{64}",
        "[a-z][a-z0-9_-]{0,16}",
        1u64..10_000,
        "[0-9a-f]{64}",
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn listing_facts_strategy() -> impl Strategy<Value = (ListingFacts, u64)> {
    (
        identity_strategy(),
        (40u64..200).prop_map(|d| d.saturating_mul(DAY_MS)),
        0u64..80,
        prop::collection::vec(0u64..80, 0..12),
        prop::collection::vec(world_name_strategy(), 0..6),
        prop::collection::vec(world_name_strategy(), 0..6),
        any::<bool>(),
    )
        .prop_map(
            |(
                identity,
                now_ms,
                listed_ago_days,
                pub_offsets,
                worlds,
                transparency_worlds,
                under_review,
            )| {
                let first_listed_at_ms =
                    now_ms.saturating_sub(listed_ago_days.saturating_mul(DAY_MS));
                let publication_times_ms = pub_offsets
                    .into_iter()
                    .map(|days_ago| now_ms.saturating_sub(days_ago.saturating_mul(DAY_MS)))
                    .collect();
                (
                    ListingFacts {
                        identity,
                        first_listed_at_ms,
                        publication_times_ms,
                        worlds,
                        transparency_worlds,
                        under_review,
                    },
                    now_ms,
                )
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn compute_signals_is_independent_of_under_review_and_publication_order(
        (facts, now_ms) in listing_facts_strategy()
    ) {
        let baseline = compute_signals(&facts, now_ms);

        let mut flipped = facts.clone();
        flipped.under_review = !facts.under_review;
        prop_assert_eq!(compute_signals(&flipped, now_ms), baseline);

        let mut reversed = facts;
        reversed.publication_times_ms.reverse();
        prop_assert_eq!(compute_signals(&reversed, now_ms), baseline);
    }

    #[test]
    fn publication_continuity_window_and_gap_invariants(
        (facts, now_ms) in listing_facts_strategy(),
        future_extra_days in 1u64..30
    ) {
        let c = publication_continuity(&facts, now_ms);
        let window_start = now_ms.saturating_sub(CONTINUITY_WINDOW_DAYS.saturating_mul(DAY_MS));
        prop_assert_eq!(c.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(c.listed_before_window, facts.first_listed_at_ms <= window_start);
        prop_assert_eq!(
            c.continuous,
            c.listed_before_window && c.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        // Publications strictly outside [window_start, now_ms] do not change continuity.
        let mut with_outside = facts;
        with_outside
            .publication_times_ms
            .push(now_ms.saturating_add(future_extra_days.saturating_mul(DAY_MS)));
        if window_start > 0 {
            with_outside
                .publication_times_ms
                .push(window_start.saturating_sub(1));
        }
        prop_assert_eq!(publication_continuity(&with_outside, now_ms), c);
    }

    #[test]
    fn update_recency_threshold_and_future_timestamp_invariants(
        (mut facts, now_ms) in listing_facts_strategy(),
        future_delta in 1u64..100_000
    ) {
        let rec = update_recency(&facts, now_ms);
        match facts.publication_times_ms.iter().max().copied() {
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

        // A future publication saturates age to 0 days -> Fresh.
        facts
            .publication_times_ms
            .push(now_ms.saturating_add(future_delta));
        let future_rec = update_recency(&facts, now_ms);
        prop_assert_eq!(future_rec.age_days, Some(0));
        prop_assert_eq!(future_rec.recency, Recency::Fresh);
    }

    #[test]
    fn transparency_completeness_bounds_and_vacuous_empty_invariants(
        (mut facts, _now_ms) in listing_facts_strategy(),
        extra_world in "unlisted_[a-z]{1,6}"
    ) {
        let t = transparency_completeness(&facts);
        prop_assert!(t.logged_worlds <= t.worlds);
        prop_assert_eq!(t.complete, t.logged_worlds == t.worlds);

        // Adding a world not named in `facts.worlds` never changes completeness.
        if !facts.worlds.contains(&extra_world) {
            let mut with_extra = facts.clone();
            with_extra.transparency_worlds.push(extra_world);
            prop_assert_eq!(transparency_completeness(&with_extra), t);
        }

        // Vacuously complete when listing names no worlds.
        facts.worlds.clear();
        let empty = transparency_completeness(&facts);
        prop_assert_eq!(empty.worlds, 0);
        prop_assert_eq!(empty.logged_worlds, 0);
        prop_assert!(empty.complete);
    }

    #[test]
    fn verify_served_detects_exact_signal_mismatches_and_json_denies_unknown_fields(
        (facts, now_ms) in listing_facts_strategy(),
        flip_continuity in any::<bool>(),
        flip_recency in any::<bool>(),
        flip_transparency in any::<bool>()
    ) {
        let computed = compute_signals(&facts, now_ms);
        prop_assert_eq!(verify_served(&computed, &facts, now_ms), Ok(()));

        let mut served = computed;
        let mut expected_mismatched = Vec::new();
        if flip_continuity {
            served.continuity.continuous = !served.continuity.continuous;
            expected_mismatched.push(SignalKind::Continuity);
        }
        if flip_recency {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected_mismatched.push(SignalKind::UpdateRecency);
        }
        if flip_transparency {
            served.transparency.complete = !served.transparency.complete;
            expected_mismatched.push(SignalKind::Transparency);
        }

        match verify_served(&served, &facts, now_ms) {
            Ok(()) => prop_assert!(expected_mismatched.is_empty()),
            Err(discrepancy) => {
                prop_assert_eq!(&discrepancy.mismatched, &expected_mismatched);
                prop_assert_eq!(discrepancy.served, served);
                prop_assert_eq!(discrepancy.recomputed, computed);
                let json = serde_json::to_string(&discrepancy)
                    .map_err(|err| TestCaseError::fail(format!("serialize discrepancy failed: {err}")))?;
                let decoded: Discrepancy = serde_json::from_str(&json)
                    .map_err(|err| TestCaseError::fail(format!("deserialize discrepancy failed: {err}")))?;
                prop_assert_eq!(decoded, discrepancy);
            }
        }

        // PlacementSignals JSON round-trip and deny_unknown_fields.
        let mut sig_val = serde_json::to_value(computed)
            .map_err(|err| TestCaseError::fail(format!("to_value signals failed: {err}")))?;
        let roundtrip: PlacementSignals = serde_json::from_value(sig_val.clone())
            .map_err(|err| TestCaseError::fail(format!("from_value signals failed: {err}")))?;
        prop_assert_eq!(roundtrip, computed);
        if let Some(obj) = sig_val.as_object_mut() {
            obj.insert(String::from("extra"), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<PlacementSignals>(sig_val).is_err());
    }
}
