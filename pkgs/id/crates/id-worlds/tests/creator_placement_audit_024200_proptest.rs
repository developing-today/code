//! Property-based and boundary audit tests for `id_worlds::creator_placement`.
//!
//! Refs #20785.

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, Continuity, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    TransparencyCompleteness, UpdateRecency, compute_signals, publication_continuity,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn sample_identity() -> ProgramIdentity {
    ProgramIdentity {
        author: "aa".repeat(32),
        name: String::from("placement-audit"),
        version: 1,
        content_hash: "bb".repeat(32),
    }
}

fn make_facts(
    first_listed_at_ms: u64,
    publication_times_ms: Vec<u64>,
    worlds: Vec<String>,
    transparency_worlds: Vec<String>,
    under_review: bool,
) -> ListingFacts {
    ListingFacts {
        identity: sample_identity(),
        first_listed_at_ms,
        publication_times_ms,
        worlds,
        transparency_worlds,
        under_review,
    }
}

proptest! {
    #[test]
    fn prop_continuity_and_recency_are_permutation_invariant_and_review_independent(
        first_listed_at_ms in any::<u64>(),
        pub_times in prop::collection::vec(any::<u64>(), 0..=24),
        worlds in prop::collection::vec("[a-z0-9-]{1,10}", 0..=8),
        transparency_worlds in prop::collection::vec("[a-z0-9-]{1,10}", 0..=8),
        now_ms in any::<u64>(),
    ) {
        let mut reversed = pub_times.clone();
        reversed.reverse();
        let mut sorted = pub_times.clone();
        sorted.sort_unstable();

        let facts_orig = make_facts(
            first_listed_at_ms,
            pub_times,
            worlds.clone(),
            transparency_worlds.clone(),
            false,
        );
        let facts_rev = make_facts(
            first_listed_at_ms,
            reversed,
            worlds.clone(),
            transparency_worlds.clone(),
            true,
        );
        let facts_sorted = make_facts(
            first_listed_at_ms,
            sorted,
            worlds,
            transparency_worlds,
            false,
        );

        let sig_orig = compute_signals(&facts_orig, now_ms);
        let sig_rev = compute_signals(&facts_rev, now_ms);
        let sig_sorted = compute_signals(&facts_sorted, now_ms);

        prop_assert_eq!(sig_orig, sig_rev);
        prop_assert_eq!(sig_orig, sig_sorted);
        prop_assert_eq!(sig_orig.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            sig_orig.continuity.continuous,
            sig_orig.continuity.listed_before_window
                && sig_orig.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );
        prop_assert_eq!(verify_served(&sig_orig, &facts_orig, now_ms), Ok(()));
    }

    #[test]
    fn prop_continuity_monotonicity_under_added_in_window_publication(
        now_days in CONTINUITY_WINDOW_DAYS..=365_u64,
        first_listed_days in 0_u64..=365_u64,
        existing_offsets in prop::collection::vec(0_u64..=40_u64, 0..=16),
        extra_offset_days in 0_u64..=CONTINUITY_WINDOW_DAYS,
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let first_listed_at_ms = first_listed_days.saturating_mul(DAY_MS);
        let pub_times: Vec<u64> = existing_offsets
            .into_iter()
            .map(|d| now_ms.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();
        let extra_ts = now_ms.saturating_sub(extra_offset_days.saturating_mul(DAY_MS));

        let before_facts = make_facts(
            first_listed_at_ms,
            pub_times.clone(),
            Vec::new(),
            Vec::new(),
            false,
        );
        let mut expanded = pub_times;
        expanded.push(extra_ts);
        let after_facts = make_facts(first_listed_at_ms, expanded, Vec::new(), Vec::new(), false);

        let before = publication_continuity(&before_facts, now_ms);
        let after = publication_continuity(&after_facts, now_ms);

        prop_assert!(after.longest_gap_days <= before.longest_gap_days);
        if before.continuous {
            prop_assert!(after.continuous);
        }
    }

    #[test]
    fn prop_verify_served_reports_exact_subset_of_mismatched_signals_in_definition_order(
        first_listed_at_ms in any::<u64>(),
        pub_times in prop::collection::vec(any::<u64>(), 0..=8),
        worlds in prop::collection::vec("[a-z0-9]{1,6}", 0..=5),
        transparency_worlds in prop::collection::vec("[a-z0-9]{1,6}", 0..=5),
        now_ms in any::<u64>(),
        flip_continuity in any::<bool>(),
        flip_recency in any::<bool>(),
        flip_transparency in any::<bool>(),
    ) {
        let facts = make_facts(
            first_listed_at_ms,
            pub_times,
            worlds,
            transparency_worlds,
            false,
        );
        let recomputed = compute_signals(&facts, now_ms);
        let mut served = recomputed;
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

        let res = verify_served(&served, &facts, now_ms);
        if expected_mismatched.is_empty() {
            prop_assert_eq!(res, Ok(()));
        } else {
            let Err(discrepancy) = res else {
                return Err(TestCaseError::fail("mutated served signals must return Discrepancy"));
            };
            prop_assert_eq!(discrepancy.identity, facts.identity);
            prop_assert_eq!(discrepancy.mismatched, expected_mismatched);
            prop_assert_eq!(discrepancy.served, served);
            prop_assert_eq!(discrepancy.recomputed, recomputed);
        }
    }

    #[test]
    fn prop_transparency_bounds_and_discrepancy_json_roundtrip(
        worlds in prop::collection::vec("[a-z]{1,4}", 0..=10),
        transparency_worlds in prop::collection::vec("[a-z]{1,4}", 0..=10),
    ) {
        let base_facts = make_facts(0, Vec::new(), worlds.clone(), transparency_worlds.clone(), false);
        let base_tc = transparency_completeness(&base_facts);
        prop_assert!(base_tc.logged_worlds <= base_tc.worlds);
        prop_assert_eq!(base_tc.complete, base_tc.logged_worlds == base_tc.worlds);

        let mut extra_tw = transparency_worlds;
        extra_tw.push(String::from("unrelated-999"));
        let extra_facts = make_facts(0, Vec::new(), worlds, extra_tw, false);
        prop_assert_eq!(transparency_completeness(&extra_facts), base_tc);

        let signals = compute_signals(&base_facts, 0);
        let Ok(sig_json) = serde_json::to_string(&signals) else {
            return Err(TestCaseError::fail("PlacementSignals must serialize"));
        };
        let Ok(sig_decoded) = serde_json::from_str::<PlacementSignals>(&sig_json) else {
            return Err(TestCaseError::fail("PlacementSignals must deserialize"));
        };
        prop_assert_eq!(sig_decoded, signals);

        let mut bad = signals;
        bad.transparency.complete = !bad.transparency.complete;
        if let Err(discrepancy) = verify_served(&bad, &base_facts, 0) {
            let Ok(disc_json) = serde_json::to_string(&discrepancy) else {
                return Err(TestCaseError::fail("Discrepancy must serialize"));
            };
            let Ok(disc_decoded) = serde_json::from_str::<Discrepancy>(&disc_json) else {
                return Err(TestCaseError::fail("Discrepancy must deserialize"));
            };
            prop_assert_eq!(disc_decoded, discrepancy);
        }
    }
}

#[test]
fn boundary_epoch_zero_u64_max_and_exact_day_thresholds() {
    let zero_facts = make_facts(0, vec![0], Vec::new(), Vec::new(), false);
    let at_zero = compute_signals(&zero_facts, 0);
    assert!(at_zero.continuity.continuous);
    assert_eq!(at_zero.update_recency.age_days, Some(0));
    assert_eq!(at_zero.update_recency.recency, Recency::Fresh);

    let max_facts = make_facts(u64::MAX, vec![u64::MAX], Vec::new(), Vec::new(), false);
    let at_max = compute_signals(&max_facts, u64::MAX);
    assert!(!at_max.continuity.listed_before_window);
    assert_eq!(at_max.update_recency.age_days, Some(0));

    let now = 100_u64.saturating_mul(DAY_MS);
    let fresh_edge = make_facts(
        0,
        vec![now.saturating_sub(RECENCY_FRESH_DAYS.saturating_mul(DAY_MS))],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert_eq!(update_recency(&fresh_edge, now).recency, Recency::Fresh);

    let recent_start = make_facts(
        0,
        vec![now.saturating_sub(RECENCY_FRESH_DAYS.saturating_add(1).saturating_mul(DAY_MS))],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert_eq!(update_recency(&recent_start, now).recency, Recency::Recent);

    let recent_edge = make_facts(
        0,
        vec![now.saturating_sub(RECENCY_RECENT_DAYS.saturating_mul(DAY_MS))],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert_eq!(update_recency(&recent_edge, now).recency, Recency::Recent);

    let stale_start = make_facts(
        0,
        vec![now.saturating_sub(RECENCY_RECENT_DAYS.saturating_add(1).saturating_mul(DAY_MS))],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert_eq!(update_recency(&stale_start, now).recency, Recency::Stale);
}

#[test]
fn boundary_serde_deny_unknown_fields_on_placement_types() -> serde_json::Result<()> {
    let facts = make_facts(
        0,
        vec![DAY_MS],
        vec![String::from("w1")],
        vec![String::from("w1")],
        false,
    );
    let signals = compute_signals(&facts, DAY_MS);

    let mut facts_val = serde_json::to_value(&facts)?;
    if let Some(obj) = facts_val.as_object_mut() {
        obj.insert(String::from("extra"), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<ListingFacts>(facts_val).is_err());

    let mut sig_val = serde_json::to_value(&signals)?;
    if let Some(obj) = sig_val.as_object_mut() {
        obj.insert(String::from("extra"), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<PlacementSignals>(sig_val).is_err());

    let mut cont_val = serde_json::to_value(signals.continuity)?;
    if let Some(obj) = cont_val.as_object_mut() {
        obj.insert(String::from("extra"), serde_json::json!(1));
    }
    assert!(serde_json::from_value::<Continuity>(cont_val).is_err());

    let mut rec_val = serde_json::to_value(signals.update_recency)?;
    if let Some(obj) = rec_val.as_object_mut() {
        obj.insert(String::from("extra"), serde_json::json!(1));
    }
    assert!(serde_json::from_value::<UpdateRecency>(rec_val).is_err());

    let mut tc_val = serde_json::to_value(signals.transparency)?;
    if let Some(obj) = tc_val.as_object_mut() {
        obj.insert(String::from("extra"), serde_json::json!(1));
    }
    assert!(serde_json::from_value::<TransparencyCompleteness>(tc_val).is_err());
    Ok(())
}
