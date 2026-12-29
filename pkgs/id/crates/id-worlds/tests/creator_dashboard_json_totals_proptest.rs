//! Property-based tests for `id_worlds::creator_dashboard` JSON schema
//! validation, saturating totals verification, duplicate-world refusal,
//! and author key validation (#20785).

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError, DashboardTotals,
    QueueCounts, WorldDashboard,
};
use proptest::prelude::*;

fn author_hex_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn world_row_strategy(idx: usize) -> impl Strategy<Value = WorldDashboard> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<bool>(),
        0_u64..10_000,
        0_u64..10_000,
        0_u64..10_000,
        0_u64..500,
        0_u64..500,
        0_u64..500,
        0_u64..500,
        proptest::option::of(any::<u64>()),
    )
        .prop_map(
            move |(
                journal_bytes,
                journal_entries,
                torn_tail,
                joins_issued,
                joins_revoked,
                program_runs,
                draft_programs,
                published_programs,
                queue_open,
                queue_closed,
                last_activity_ms,
            )| WorldDashboard {
                world_id: format!("world-{idx}"),
                journal_bytes,
                journal_entries,
                journal_version: 1,
                torn_tail,
                joins_issued,
                joins_revoked,
                program_runs,
                active_module: None,
                draft_programs,
                published_programs,
                queue_open,
                queue_closed,
                last_activity_ms,
            },
        )
}

fn compute_totals(worlds: &[WorldDashboard]) -> Result<DashboardTotals, TestCaseError> {
    let world_count = u64::try_from(worlds.len())
        .map_err(|err| TestCaseError::fail(format!("world len conversion failed: {err}")))?;
    let mut totals = DashboardTotals {
        worlds: world_count,
        ..DashboardTotals::default()
    };
    for w in worlds {
        totals.joins_issued = totals.joins_issued.saturating_add(w.joins_issued);
        totals.joins_revoked = totals.joins_revoked.saturating_add(w.joins_revoked);
        totals.program_runs = totals.program_runs.saturating_add(w.program_runs);
        totals.draft_programs = totals.draft_programs.saturating_add(w.draft_programs);
        totals.published_programs = totals
            .published_programs
            .saturating_add(w.published_programs);
    }
    Ok(totals)
}

proptest! {
    #[test]
    fn builder_accepts_32_byte_lowercase_hex_and_rejects_malformed_authors(
        valid_author in author_hex_strategy(),
        short_author in "[0-9a-f]{0,63}",
        built_at_ms in any::<u64>(),
    ) {
        prop_assert!(matches!(
            DashboardBuilder::new(&short_author, built_at_ms),
            Err(DashboardError::Author)
        ));

        let upper = valid_author.to_ascii_uppercase();
        if upper != valid_author {
            prop_assert!(matches!(
                DashboardBuilder::new(&upper, built_at_ms),
                Err(DashboardError::Author)
            ));
        }

        let builder = DashboardBuilder::new(&valid_author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("valid author rejected: {err}")))?;
        let dashboard = builder.finish(None);
        prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(&dashboard.author, &valid_author);
        prop_assert_eq!(dashboard.built_at_ms, built_at_ms);
        prop_assert!(dashboard.worlds.is_empty());
        prop_assert_eq!(dashboard.totals.clone(), DashboardTotals::default());
        prop_assert_eq!(dashboard.queue.clone(), QueueCounts::default());

        let json = dashboard
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&json), Some(dashboard));
    }

    #[test]
    fn author_dashboard_json_roundtrip_and_tamper_rejection(
        author in author_hex_strategy(),
        built_at_ms in any::<u64>(),
        w0 in world_row_strategy(0),
        w1 in world_row_strategy(1),
        w2 in world_row_strategy(2),
        bad_version in (DASHBOARD_SCHEMA_VERSION + 1)..1000,
    ) {
        let worlds = vec![w0, w1, w2];
        let totals = compute_totals(&worlds)?;
        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds,
            queue: QueueCounts::default(),
            totals,
        };

        let json = dashboard
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let decoded = AuthorDashboard::from_json(&json)
            .ok_or_else(|| TestCaseError::fail("valid AuthorDashboard JSON rejected"))?;
        prop_assert_eq!(&decoded, &dashboard);
        prop_assert_eq!(decoded.world("world-0"), Some(&dashboard.worlds[0]));
        prop_assert_eq!(decoded.world("world-1"), Some(&dashboard.worlds[1]));
        prop_assert_eq!(decoded.world("world-2"), Some(&dashboard.worlds[2]));
        prop_assert_eq!(decoded.world("world-missing"), None);

        // Wrong schema_version is refused.
        let mut wrong_ver = dashboard.clone();
        wrong_ver.schema_version = bad_version;
        let wrong_ver_json = wrong_ver
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("wrong_ver to_json failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&wrong_ver_json), None);

        // Duplicate world_id is refused even when totals match the row count.
        let mut dup_worlds = dashboard.clone();
        dup_worlds.worlds[1].world_id = dup_worlds.worlds[0].world_id.clone();
        dup_worlds.totals = compute_totals(&dup_worlds.worlds)?;
        let dup_json = dup_worlds
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("dup to_json failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&dup_json), None);

        // Tampered totals (off-by-1) are refused.
        let mut bad_totals = dashboard.clone();
        bad_totals.totals.joins_issued = bad_totals.totals.joins_issued.wrapping_add(1);
        let bad_totals_json = bad_totals
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("bad_totals to_json failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&bad_totals_json), None);

        // Unknown top-level JSON field is refused by #[serde(deny_unknown_fields)].
        let mut val: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("json value parse failed: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        let extra_json = serde_json::to_string(&val)
            .map_err(|err| TestCaseError::fail(format!("extra serialize failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&extra_json), None);
    }
}
