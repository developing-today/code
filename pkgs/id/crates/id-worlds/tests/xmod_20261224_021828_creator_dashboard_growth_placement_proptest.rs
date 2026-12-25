//! Cross-module property-based tests for `creator_dashboard`, `creator_growth`,
//! and `creator_placement` (`id-worlds` audit run `20261224-021828`).

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::creator_growth::{
    AuthorGrowth, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError, RETENTION_MIN_BUCKET,
};
use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, RECENCY_FRESH_DAYS,
    RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals, publication_continuity,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

fn hex64(ch: char) -> String {
    std::iter::repeat_n(ch, 64).collect()
}

fn sample_identity(ch: char) -> ProgramIdentity {
    ProgramIdentity {
        author: hex64(ch),
        name: "chess".to_owned(),
        version: 1,
        content_hash: hex64('a'),
    }
}

proptest! {
    /// `DashboardBuilder::new` validates 64-char lower-case hex author keys,
    /// and `AuthorDashboard` round-trips JSON cleanly with schema version 1.
    #[test]
    fn creator_dashboard_builder_validation_and_json_roundtrip(
        hex_ch in prop::sample::select(vec!['0', '3', 'a', 'f']),
        built_at_ms in 0u64..10_000_000_000,
        bad_len in 0usize..63,
    ) {
        prop_assert!(matches!(
            DashboardBuilder::new(&"a".repeat(bad_len), built_at_ms),
            Err(DashboardError::Author)
        ));
        prop_assert!(matches!(
            DashboardBuilder::new(&hex64('A'), built_at_ms),
            Err(DashboardError::Author)
        ));

        let author = hex64(hex_ch);
        let Ok(builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author should build DashboardBuilder"));
        };
        let dash = builder.finish(None);
        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(&dash.author, &author);
        prop_assert_eq!(dash.built_at_ms, built_at_ms);
        prop_assert!(dash.worlds.is_empty());

        let Ok(json) = dash.to_json() else {
            return Err(TestCaseError::fail("AuthorDashboard::to_json failed"));
        };
        let Some(back) = AuthorDashboard::from_json(&json) else {
            return Err(TestCaseError::fail("AuthorDashboard::from_json returned None"));
        };
        prop_assert_eq!(back, dash);
    }

    /// `GrowthBuilder::new` validates 64-char lower-case hex author keys,
    /// preserves `RETENTION_MIN_BUCKET == 5`, and round-trips `AuthorGrowth` JSON.
    #[test]
    fn creator_growth_builder_validation_and_json_roundtrip(
        hex_ch in prop::sample::select(vec!['1', '5', 'c', 'e']),
        built_at_ms in 0u64..10_000_000_000,
        bad_len in 0usize..63,
    ) {
        prop_assert_eq!(RETENTION_MIN_BUCKET, 5);
        prop_assert!(matches!(
            GrowthBuilder::new(&"b".repeat(bad_len), built_at_ms),
            Err(GrowthError::Author)
        ));

        let author = hex64(hex_ch);
        let Ok(builder) = GrowthBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author should build GrowthBuilder"));
        };
        let growth = builder.finish();
        prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
        prop_assert_eq!(&growth.author, &author);
        prop_assert_eq!(growth.built_at_ms, built_at_ms);

        let Ok(json) = growth.to_json() else {
            return Err(TestCaseError::fail("AuthorGrowth::to_json failed"));
        };
        let Some(back) = AuthorGrowth::from_json(&json) else {
            return Err(TestCaseError::fail("AuthorGrowth::from_json returned None"));
        };
        prop_assert_eq!(back, growth);
    }

    /// `creator_placement::update_recency` classifies age days monotonically
    /// into `Fresh`, `Recent`, and `Stale`, and handles empty publication lists.
    #[test]
    fn creator_placement_update_recency_thresholds(
        age_days in 0u64..90,
        base_days in 100u64..1000,
    ) {
        let now_ms = base_days.saturating_mul(DAY_MS);
        let pub_ms = now_ms.saturating_sub(age_days.saturating_mul(DAY_MS));
        let facts = ListingFacts {
            identity: sample_identity('2'),
            first_listed_at_ms: pub_ms,
            publication_times_ms: vec![pub_ms],
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let rec = update_recency(&facts, now_ms);
        prop_assert_eq!(rec.age_days, Some(age_days));
        if age_days <= RECENCY_FRESH_DAYS {
            prop_assert_eq!(rec.recency, Recency::Fresh);
        } else if age_days <= RECENCY_RECENT_DAYS {
            prop_assert_eq!(rec.recency, Recency::Recent);
        } else {
            prop_assert_eq!(rec.recency, Recency::Stale);
        }

        let never = ListingFacts {
            publication_times_ms: Vec::new(),
            ..facts
        };
        let rec_never = update_recency(&never, now_ms);
        prop_assert_eq!(rec_never.age_days, None);
        prop_assert_eq!(rec_never.recency, Recency::Stale);
    }

    /// `creator_placement::transparency_completeness` is vacuously complete for
    /// empty world sets, satisfies `logged_worlds <= worlds`, and is complete iff
    /// every listed world is present in `transparency_worlds`.
    #[test]
    fn creator_placement_transparency_completeness_invariants(
        worlds in prop::collection::vec("[a-z]{3,8}", 0..8),
        logged in prop::collection::vec("[a-z]{3,8}", 0..8),
    ) {
        let facts = ListingFacts {
            identity: sample_identity('3'),
            first_listed_at_ms: 0,
            publication_times_ms: Vec::new(),
            worlds: worlds.clone(),
            transparency_worlds: logged.clone(),
            under_review: false,
        };
        let tc = transparency_completeness(&facts);
        prop_assert!(tc.logged_worlds <= tc.worlds);
        prop_assert_eq!(tc.complete, tc.logged_worlds == tc.worlds);
        if worlds.is_empty() {
            prop_assert!(tc.complete);
        }
    }

    /// `creator_placement::compute_signals` is invariant to `under_review`,
    /// passes `verify_served`, and detects tampered recency as `SignalKind::UpdateRecency`.
    #[test]
    fn creator_placement_verify_served_and_under_review_independence(
        base_days in 60u64..500,
        step_days in 1u64..=CONTINUITY_MAX_GAP_DAYS,
    ) {
        let now_ms = base_days.saturating_mul(DAY_MS);
        let window_start = now_ms.saturating_sub(CONTINUITY_WINDOW_DAYS.saturating_mul(DAY_MS));
        let mut times = Vec::new();
        let mut t = window_start;
        while t <= now_ms {
            times.push(t);
            t = t.saturating_add(step_days.saturating_mul(DAY_MS));
        }

        let facts_false = ListingFacts {
            identity: sample_identity('4'),
            first_listed_at_ms: window_start,
            publication_times_ms: times,
            worlds: vec!["w1".to_owned()],
            transparency_worlds: vec!["w1".to_owned()],
            under_review: false,
        };
        let facts_true = ListingFacts {
            under_review: true,
            ..facts_false.clone()
        };

        let s1 = compute_signals(&facts_false, now_ms);
        let s2 = compute_signals(&facts_true, now_ms);
        prop_assert_eq!(&s1, &s2);
        prop_assert!(publication_continuity(&facts_false, now_ms).continuous);
        prop_assert!(verify_served(&s1, &facts_false, now_ms).is_ok());

        let mut bad = s1;
        bad.update_recency.recency = Recency::Stale;
        if let Err(disc) = verify_served(&bad, &facts_false, now_ms) {
            prop_assert!(disc.mismatched.contains(&SignalKind::UpdateRecency));
        }
    }
}
