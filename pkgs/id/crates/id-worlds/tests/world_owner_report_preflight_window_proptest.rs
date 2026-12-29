//! Property-based tests for `id_worlds::world_owner_report` preflight shortfall
//! participant deduplication, journal header validation, empty-world projection
//! baselines, and live-snapshot attachment invariants.

use std::io::Cursor;

use id_worlds::world::MAX_JOURNAL_VERSION;
use id_worlds::world_owner_report::{
    LiveSnapshot, Measure, Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError,
    PreflightShortfallKind, PreflightShortfallSample, ReportLimits, ReportRequest, ReportWindow,
    UnavailableReason, aggregate_preflight_shortfalls, check_schema_version, project,
};
use proptest::prelude::*;

fn kind_from_idx(idx: u8) -> PreflightShortfallKind {
    match idx % 3 {
        0 => PreflightShortfallKind::MissingCapability,
        1 => PreflightShortfallKind::IncompatibleProvider,
        _ => PreflightShortfallKind::InsufficientBudget,
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,19}".prop_map(String::from)
}

fn created_header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version,
        })
    )
}

proptest! {
    #[test]
    fn preflight_shortfall_deduplicates_participants_at_threshold_boundary(
        distinct_count in 0usize..10usize,
        repeats_per_participant in 1usize..4usize,
        min_participants in 2usize..8usize,
        kind_idx in 0u8..3u8,
    ) {
        let kind = kind_from_idx(kind_idx);
        let mut samples = Vec::with_capacity(distinct_count.saturating_mul(repeats_per_participant));
        for idx in 0..distinct_count {
            let byte = u8::try_from(idx).unwrap_or(u8::MAX);
            for _ in 0..repeats_per_participant {
                samples.push(PreflightShortfallSample {
                    participant: [byte; 16],
                    kind,
                });
            }
        }
        let budget = samples.len().saturating_add(4);
        let Ok(cells) = aggregate_preflight_shortfalls(&samples, min_participants, budget) else {
            return Err(TestCaseError::fail("valid bounded shortfall aggregation failed"));
        };

        if distinct_count >= min_participants {
            prop_assert_eq!(cells.len(), 1);
            if let Some(cell) = cells.first() {
                prop_assert_eq!(cell.kind, kind);
                prop_assert_eq!(cell.participants, distinct_count);
            }
        } else {
            prop_assert!(cells.is_empty());
        }
    }

    #[test]
    fn project_empty_world_baseline_and_schema_gate(
        world_id in world_id_strategy(),
        generated_at_unix_ms in any::<u64>(),
        from_unix_ms in 0u64..=1_000_000_000u64,
        span_ms in 0u64..=1_000_000_000u64,
    ) {
        let to_unix_ms = from_unix_ms.saturating_add(span_ms);
        let req = ReportRequest {
            world_id: world_id.clone(),
            generated_at_unix_ms,
            window: ReportWindow {
                from_unix_ms,
                to_unix_ms,
            },
            limits: ReportLimits::default(),
        };
        let header = created_header_line(&world_id, MAX_JOURNAL_VERSION);
        let Ok(report) = project(Cursor::new(header.as_bytes()), &req, None) else {
            return Err(TestCaseError::fail("valid header-only journal failed to project"));
        };

        prop_assert_eq!(report.schema_version, OWNER_REPORT_SCHEMA_VERSION);
        prop_assert_eq!(&report.world_id, &world_id);
        prop_assert_eq!(report.generated_at_unix_ms, generated_at_unix_ms);
        prop_assert_eq!(report.journal.entries, 1);
        prop_assert_eq!(report.journal.header_version, Some(MAX_JOURNAL_VERSION));
        prop_assert!(!report.journal.torn_tail);
        prop_assert_eq!(report.joins.count, 0);
        prop_assert_eq!(&report.joins.in_window, &Measure::Known(0));
        prop_assert!(report.joins.in_window_complete);
        // available_since and members.active_count are Measure<u64>
        // fields (world_owner_report.rs), not Measured — only `storage`
        // below is Measured.
        prop_assert_eq!(
            &report.joins.available_since,
            &Measure::Unavailable(UnavailableReason::NoJoins)
        );
        prop_assert_eq!(
            &report.members.active_count,
            &Measure::Unavailable(UnavailableReason::LiveStateNotProvided)
        );
        prop_assert_eq!(&report.storage, &Measured::Unavailable(UnavailableReason::StorageNotMeasured));

        let Ok(json_val) = serde_json::to_value(&report) else {
            return Err(TestCaseError::fail("report serialization failed"));
        };
        prop_assert_eq!(
            check_schema_version(&json_val),
            Ok(OWNER_REPORT_SCHEMA_VERSION)
        );
    }

    #[test]
    fn project_rejects_wrong_world_and_unsupported_version(
        expected_id in world_id_strategy(),
        other_id in world_id_strategy(),
        extra_ver in 1u32..100u32,
    ) {
        prop_assume!(expected_id != other_id);
        let req = ReportRequest {
            world_id: expected_id.clone(),
            generated_at_unix_ms: 1_000,
            window: ReportWindow {
                from_unix_ms: 0,
                to_unix_ms: 1_000,
            },
            limits: ReportLimits::default(),
        };

        let wrong_header = created_header_line(&other_id, MAX_JOURNAL_VERSION);
        let wrong_res = project(Cursor::new(wrong_header.as_bytes()), &req, None);
        prop_assert!(matches!(
            wrong_res,
            Err(OwnerReportError::WrongWorld { ref found }) if found == &other_id
        ), "expected Err");

        let bad_version = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
        let bad_ver_header = created_header_line(&expected_id, bad_version);
        let ver_res = project(Cursor::new(bad_ver_header.as_bytes()), &req, None);
        prop_assert!(matches!(
            ver_res,
            Err(OwnerReportError::UnsupportedJournalVersion { version }) if version == bad_version
        ), "expected Err");
    }

    #[test]
    fn with_live_populates_members_without_mutating_joins_or_storage(
        world_id in world_id_strategy(),
        as_of_unix_ms in any::<u64>(),
        connected_participants in any::<u64>(),
        sessions in any::<u64>(),
    ) {
        let req = ReportRequest {
            world_id: world_id.clone(),
            generated_at_unix_ms: as_of_unix_ms,
            window: ReportWindow {
                from_unix_ms: 0,
                to_unix_ms: as_of_unix_ms,
            },
            limits: ReportLimits::default(),
        };
        let header = created_header_line(&world_id, MAX_JOURNAL_VERSION);
        let Ok(base) = project(Cursor::new(header.as_bytes()), &req, None) else {
            return Err(TestCaseError::fail("base projection failed"));
        };
        let expected_joins = base.joins.clone();
        let expected_storage = base.storage.clone();

        let live = LiveSnapshot {
            as_of_unix_ms,
            connected_participants,
            sessions,
            program_calls: None,
        };
        let with_live = base.with_live(Some(&live));

        prop_assert_eq!(with_live.members.active_count, Measured::Known(connected_participants));
        prop_assert_eq!(with_live.members.sessions, Measure::Known(sessions));
        prop_assert_eq!(with_live.members.as_of_unix_ms, Some(as_of_unix_ms));
        prop_assert_eq!(with_live.joins, expected_joins);
        prop_assert_eq!(with_live.storage, expected_storage);
    }
}
