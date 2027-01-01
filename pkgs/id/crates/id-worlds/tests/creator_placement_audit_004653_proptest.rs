//! Property-based audit tests for `id_worlds::creator_placement` (Run 20261228-004653).

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn sample_identity() -> ProgramIdentity {
    ProgramIdentity {
        author: "11".repeat(32),
        name: "audit-app".to_owned(),
        version: 1,
        content_hash: "22".repeat(32),
    }
}

fn arb_facts(now_ms: u64) -> impl Strategy<Value = ListingFacts> {
    let min_t = now_ms.saturating_sub(90 * DAY_MS);
    (
        min_t..=now_ms,
        prop::collection::vec(min_t..=now_ms, 0..16),
        prop::collection::vec(arb_world_name(), 0..8),
        prop::collection::vec(arb_world_name(), 0..8),
        any::<bool>(),
    )
        .prop_map(
            |(
                first_listed_at_ms,
                publication_times_ms,
                worlds,
                transparency_worlds,
                under_review,
            )| {
                ListingFacts {
                    identity: sample_identity(),
                    first_listed_at_ms,
                    publication_times_ms,
                    worlds,
                    transparency_worlds,
                    under_review,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn compute_signals_is_invariant_to_under_review_and_publication_permutation(
        now_ms in (100 * DAY_MS)..(10_000 * DAY_MS),
        mut facts in arb_facts(500 * DAY_MS),
    ) {
        let mut flipped = facts.clone();
        flipped.under_review = !facts.under_review;
        prop_assert_eq!(compute_signals(&facts, now_ms), compute_signals(&flipped, now_ms));

        facts.publication_times_ms.reverse();
        prop_assert_eq!(compute_signals(&facts, now_ms), compute_signals(&flipped, now_ms));

        let continuity = publication_continuity(&facts, now_ms);
        prop_assert_eq!(continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            continuity.continuous,
            continuity.listed_before_window && continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );
    }

    #[test]
    fn update_recency_matches_exact_day_thresholds_and_empty_is_stale(
        now_ms in (100 * DAY_MS)..(10_000 * DAY_MS),
        age_days in 0_u64..90,
        sub_day_ms in 0_u64..DAY_MS,
    ) {
        let mut facts = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: now_ms.saturating_sub(90 * DAY_MS),
            publication_times_ms: Vec::new(),
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let empty_recency = update_recency(&facts, now_ms);
        prop_assert_eq!(empty_recency.age_days, None);
        prop_assert_eq!(empty_recency.recency, Recency::Stale);

        let offset = age_days
            .saturating_mul(DAY_MS)
            .saturating_add(sub_day_ms);
        let pub_time = now_ms.saturating_sub(offset);
        facts.publication_times_ms.push(pub_time);

        let rec = update_recency(&facts, now_ms);
        let expected_age = now_ms.saturating_sub(pub_time) / DAY_MS;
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

    #[test]
    fn transparency_completeness_tracks_coverage_and_vacuous_empty(
        worlds in prop::collection::vec(arb_world_name(), 0..10),
        transparency_worlds in prop::collection::vec(arb_world_name(), 0..10),
    ) {
        let facts = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: 0,
            publication_times_ms: Vec::new(),
            worlds: worlds.clone(),
            transparency_worlds: transparency_worlds.clone(),
            under_review: false,
        };
        let tc = transparency_completeness(&facts);
        prop_assert_eq!(tc.worlds, u64::try_from(worlds.len()).unwrap_or(u64::MAX));
        prop_assert!(tc.logged_worlds <= tc.worlds);
        prop_assert_eq!(tc.complete, tc.logged_worlds == tc.worlds);
        if worlds.is_empty() {
            prop_assert!(tc.complete);
        }
    }

    #[test]
    fn verify_served_accepts_recomputed_and_reports_mismatches_in_definition_order(
        facts in arb_facts(500 * DAY_MS),
        flip_continuity in any::<bool>(),
        flip_recency in any::<bool>(),
        flip_transparency in any::<bool>(),
    ) {
        let now_ms = 500 * DAY_MS;
        let expected = compute_signals(&facts, now_ms);
        // `expected` is moved into `served` below; the recomputed oracle is
        // re-derived deterministically for the discrepancy comparison.
        let expected_recomputed = compute_signals(&facts, now_ms);
        prop_assert!(verify_served(&expected, &facts, now_ms).is_ok());

        prop_assume!(flip_continuity || flip_recency || flip_transparency);
        let mut served = expected;
        let mut expected_kinds = Vec::new();
        if flip_continuity {
            served.continuity.continuous = !served.continuity.continuous;
            expected_kinds.push(SignalKind::Continuity);
        }
        if flip_recency {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected_kinds.push(SignalKind::UpdateRecency);
        }
        if flip_transparency {
            served.transparency.complete = !served.transparency.complete;
            expected_kinds.push(SignalKind::Transparency);
        }

        let res = verify_served(&served, &facts, now_ms);
        match res {
            Ok(()) => return Err(TestCaseError::fail("mutated served signals must fail verify_served")),
            Err(discrepancy) => {
                prop_assert_eq!(&discrepancy.identity, &facts.identity);
                prop_assert_eq!(&discrepancy.mismatched, &expected_kinds);
                prop_assert_eq!(&discrepancy.served, &served);
                prop_assert_eq!(&discrepancy.recomputed, &expected_recomputed);

                let encoded = serde_json::to_string(&discrepancy)
                    .map_err(|err| TestCaseError::fail(format!("serialize discrepancy failed: {err}")))?;
                let decoded: Discrepancy = serde_json::from_str(&encoded)
                    .map_err(|err| TestCaseError::fail(format!("deserialize discrepancy failed: {err}")))?;
                prop_assert_eq!(decoded, discrepancy);
            }
        }
    }

    #[test]
    fn listing_facts_and_signals_json_round_trip_and_deny_unknown_fields(
        facts in arb_facts(500 * DAY_MS),
    ) {
        let signals = compute_signals(&facts, 500 * DAY_MS);

        let facts_json = serde_json::to_string(&facts)
            .map_err(|err| TestCaseError::fail(format!("serialize facts failed: {err}")))?;
        let facts_back: ListingFacts = serde_json::from_str(&facts_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize facts failed: {err}")))?;
        prop_assert_eq!(facts_back, facts);

        let sig_json = serde_json::to_string(&signals)
            .map_err(|err| TestCaseError::fail(format!("serialize signals failed: {err}")))?;
        let sig_back: PlacementSignals = serde_json::from_str(&sig_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize signals failed: {err}")))?;
        prop_assert_eq!(sig_back, signals);

        let mut sig_val = serde_json::to_value(signals)
            .map_err(|err| TestCaseError::fail(format!("to_value signals failed: {err}")))?;
        if let Some(map) = sig_val.as_object_mut() {
            map.insert("extra_field".to_owned(), serde_json::Value::from(1_u64));
        }
        prop_assert!(serde_json::from_value::<PlacementSignals>(sig_val).is_err());
    }
}
