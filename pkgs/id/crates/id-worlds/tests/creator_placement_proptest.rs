//! Property-based tests for `id_worlds::creator_placement` (#20785).
//!
//! ABI drift-audit scope (Run 225, 2026-12-31T14:13:53Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `a843a1b50d3a`.
//! This file is a pure Rust `id-worlds` property-based creator placement test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn sample_identity() -> ProgramIdentity {
    ProgramIdentity {
        author: "a".repeat(64),
        name: "plaza-app".to_owned(),
        version: 1,
        content_hash: "b".repeat(64),
    }
}

fn world_list_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-z][a-z0-9-]{0,7}", 0..10)
}

proptest! {
    #[test]
    fn signals_are_permutation_invariant_and_never_coupled_to_under_review(
        now_days in 40_u64..10_000,
        first_listed_days in 0_u64..10_000,
        pub_days in prop::collection::vec(0_u64..10_050, 0..16),
        worlds in world_list_strategy(),
        transparency_worlds in world_list_strategy(),
    ) {
        let now_ms = now_days * DAY_MS;
        let pub_times: Vec<u64> = pub_days.iter().map(|d| d * DAY_MS).collect();
        let mut reversed_times = pub_times.clone();
        reversed_times.reverse();

        let facts_a = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: first_listed_days * DAY_MS,
            publication_times_ms: pub_times,
            worlds: worlds.clone(),
            transparency_worlds: transparency_worlds.clone(),
            under_review: false,
        };
        let facts_b = ListingFacts {
            publication_times_ms: reversed_times,
            under_review: true,
            ..facts_a.clone()
        };

        let sig_a = compute_signals(&facts_a, now_ms);
        let sig_b = compute_signals(&facts_b, now_ms);
        prop_assert_eq!(sig_a, sig_b);
        prop_assert!(verify_served(&sig_a, &facts_a, now_ms).is_ok());

        // Continuity structural invariants
        prop_assert_eq!(sig_a.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        let window_start = now_ms.saturating_sub(CONTINUITY_WINDOW_DAYS * DAY_MS);
        prop_assert_eq!(
            sig_a.continuity.listed_before_window,
            facts_a.first_listed_at_ms <= window_start
        );
        prop_assert_eq!(
            sig_a.continuity.continuous,
            sig_a.continuity.listed_before_window
                && sig_a.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        // Transparency completeness invariants
        prop_assert!(sig_a.transparency.logged_worlds <= sig_a.transparency.worlds);
        prop_assert_eq!(
            sig_a.transparency.complete,
            sig_a.transparency.logged_worlds == sig_a.transparency.worlds
        );

        // JSON round-trip of PlacementSignals
        let encoded = serde_json::to_string(&sig_a)
            .map_err(|err| TestCaseError::fail(format!("signals serialize failed: {err}")))?;
        let decoded: PlacementSignals = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("signals deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, sig_a);
    }

    #[test]
    fn update_recency_thresholds_and_future_clamping_hold(
        now_days in 100_u64..10_000,
        newest_age_days in 0_u64..100,
        future_offset_days in 1_u64..30,
    ) {
        let now_ms = now_days * DAY_MS;

        // Empty history -> None / Stale
        let empty = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: 0,
            publication_times_ms: Vec::new(),
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let empty_rec = update_recency(&empty, now_ms);
        prop_assert_eq!(empty_rec.age_days, None);
        prop_assert_eq!(empty_rec.recency, Recency::Stale);

        // Past publication -> exact threshold bucket
        let past = ListingFacts {
            publication_times_ms: vec![(now_days - newest_age_days) * DAY_MS],
            ..empty.clone()
        };
        let past_rec = update_recency(&past, now_ms);
        prop_assert_eq!(past_rec.age_days, Some(newest_age_days));
        let expected = if newest_age_days <= RECENCY_FRESH_DAYS {
            Recency::Fresh
        } else if newest_age_days <= RECENCY_RECENT_DAYS {
            Recency::Recent
        } else {
            Recency::Stale
        };
        prop_assert_eq!(past_rec.recency, expected);

        // Future publication -> clamped to 0 days / Fresh
        let future = ListingFacts {
            publication_times_ms: vec![(now_days + future_offset_days) * DAY_MS],
            ..empty
        };
        let future_rec = update_recency(&future, now_ms);
        prop_assert_eq!(future_rec.age_days, Some(0));
        prop_assert_eq!(future_rec.recency, Recency::Fresh);
    }

    #[test]
    fn dense_weekly_schedule_is_always_continuous(
        now_days in 60_u64..5_000,
        extra_lead_days in 0_u64..30,
        step_days in 1_u64..=CONTINUITY_MAX_GAP_DAYS,
    ) {
        let now_ms = now_days * DAY_MS;
        let window_start_days = now_days - CONTINUITY_WINDOW_DAYS;
        let mut pub_times = Vec::new();
        let mut cursor = window_start_days;
        while cursor <= now_days {
            pub_times.push(cursor * DAY_MS);
            cursor += step_days;
        }
        pub_times.push(now_ms);

        let facts = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: (window_start_days - extra_lead_days) * DAY_MS,
            publication_times_ms: pub_times,
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let cont = publication_continuity(&facts, now_ms);
        prop_assert!(cont.listed_before_window);
        prop_assert!(cont.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS);
        prop_assert!(cont.continuous);
    }

    #[test]
    fn transparency_vacuous_and_superset_completeness_hold(
        worlds in world_list_strategy(),
        extras in world_list_strategy(),
    ) {
        // Empty worlds is vacuously complete
        let empty_worlds = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: 0,
            publication_times_ms: Vec::new(),
            worlds: Vec::new(),
            transparency_worlds: extras.clone(),
            under_review: false,
        };
        let empty_tc = transparency_completeness(&empty_worlds);
        prop_assert_eq!(empty_tc.worlds, 0);
        prop_assert_eq!(empty_tc.logged_worlds, 0);
        prop_assert!(empty_tc.complete);

        // Superset transparency log guarantees complete == true
        let mut superset = worlds.clone();
        superset.extend(extras);
        let full = ListingFacts {
            worlds,
            transparency_worlds: superset,
            ..empty_worlds
        };
        let full_tc = transparency_completeness(&full);
        prop_assert_eq!(full_tc.logged_worlds, full_tc.worlds);
        prop_assert!(full_tc.complete);
    }

    #[test]
    fn verify_served_reports_mismatched_signals_in_definition_order(
        flip_cont in any::<bool>(),
        flip_rec in any::<bool>(),
        flip_trans in any::<bool>(),
    ) {
        prop_assume!(flip_cont || flip_rec || flip_trans);
        let now_ms = 100 * DAY_MS;
        let facts = ListingFacts {
            identity: sample_identity(),
            first_listed_at_ms: 50 * DAY_MS,
            publication_times_ms: vec![98 * DAY_MS],
            worlds: vec!["w1".to_owned()],
            transparency_worlds: vec!["w1".to_owned()],
            under_review: false,
        };
        let mut served = compute_signals(&facts, now_ms);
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

        let Err(discrepancy) = verify_served(&served, &facts, now_ms) else {
            return Err(TestCaseError::fail("tampered signals should fail verify_served".to_owned()));
        };
        prop_assert_eq!(&discrepancy.mismatched, &expected);

        let encoded = serde_json::to_string(&discrepancy)
            .map_err(|err| TestCaseError::fail(format!("discrepancy serialize failed: {err}")))?;
        let decoded: Discrepancy = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("discrepancy deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, discrepancy);
    }
}
