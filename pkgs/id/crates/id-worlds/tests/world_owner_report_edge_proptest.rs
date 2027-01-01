//! Edge-case property-based tests for `id_worlds::world_owner_report`.
//!
//! Exercises empty and torn-tail journals, header validation refusals,
//! oversized line rejection, extreme preflight shortfall budgets and debug
//! redaction, `with_live` durable-section immutability, and `Measured` /
//! `UnavailableReason` invariants.

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use id_worlds::world_owner_report::{
    LiveSnapshot, Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError,
    PreflightShortfallAccumulator, PreflightShortfallKind, PreflightShortfallSample,
    ProgramCallCounts, ProgramRunScope, ReportLimits, ReportRequest, ReportWindow,
    UnavailableReason, aggregate_preflight_shortfalls, project,
};
use proptest::prelude::*;

fn make_request(world_id: &str, from_unix_ms: u64, to_unix_ms: u64) -> ReportRequest {
    ReportRequest {
        world_id: world_id.to_owned(),
        generated_at_unix_ms: to_unix_ms,
        window: ReportWindow {
            from_unix_ms,
            to_unix_ms,
        },
        limits: ReportLimits::default(),
    }
}

fn kind_from_byte(b: u8) -> PreflightShortfallKind {
    match b % 3 {
        0 => PreflightShortfallKind::MissingCapability,
        1 => PreflightShortfallKind::IncompatibleProvider,
        _ => PreflightShortfallKind::InsufficientBudget,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_project_empty_and_torn_tail_journals(
        world_id in "[a-z][a-z0-9_-]{1,20}",
        from_ms in 0u64..=1_000_000u64,
        span_ms in 0u64..=1_000_000u64,
        tail_fragment in "[a-zA-Z0-9{}:\", ]{1,40}",
    ) {
        let to_ms = from_ms.saturating_add(span_ms);
        let req = make_request(&world_id, from_ms, to_ms);

        let Ok(empty_report) = project(Cursor::new(Vec::<u8>::new()), &req, None) else {
            prop_assert!(false, "empty journal should project cleanly");
            unreachable!();
        };
        prop_assert_eq!(empty_report.schema_version, OWNER_REPORT_SCHEMA_VERSION);
        prop_assert_eq!(empty_report.journal.header_version, None);
        prop_assert_eq!(empty_report.journal.entries, 0);
        prop_assert!(!empty_report.journal.torn_tail);
        prop_assert_eq!(empty_report.joins.count, 0);
        prop_assert_eq!(empty_report.joins.in_window, Measured::Known(0));
        prop_assert_eq!(
            empty_report.joins.available_since,
            Measured::Unavailable(UnavailableReason::NoJoins)
        );
        prop_assert!(empty_report.joins.complete);

        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let Ok(mut raw) = serde_json::to_vec(&header) else {
            prop_assert!(false, "header serialization failed");
            unreachable!();
        };
        raw.push(b'\n');
        raw.extend_from_slice(tail_fragment.as_bytes());

        let Ok(torn_report) = project(Cursor::new(raw), &req, None) else {
            prop_assert!(false, "torn-tail journal after valid header should project");
            unreachable!();
        };
        prop_assert_eq!(torn_report.journal.header_version, Some(MAX_JOURNAL_VERSION));
        prop_assert_eq!(torn_report.journal.entries, 1);
        prop_assert!(torn_report.journal.torn_tail);
        prop_assert!(!torn_report.joins.complete);
    }

    #[test]
    fn prop_project_rejects_wrong_world_bad_version_and_duplicate_header(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        other_suffix in "[a-z0-9]{1,8}",
        extra_ver in 1u32..=100u32,
    ) {
        let req = make_request(&world_id, 0, 1000);

        let wrong_world = format!("{world_id}-{other_suffix}");
        let wrong_entry = JournalEntry::Created {
            world_id: wrong_world.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let Ok(mut wrong_bytes) = serde_json::to_vec(&wrong_entry) else {
            prop_assert!(false, "serialize failed");
            unreachable!();
        };
        wrong_bytes.push(b'\n');
        match project(Cursor::new(wrong_bytes), &req, None) {
            Err(OwnerReportError::WrongWorld { found }) => prop_assert_eq!(found, wrong_world),
            other => prop_assert!(false, "expected WrongWorld, got {other:?}"),
        }

        let too_new_version = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
        let bad_ver_entry = JournalEntry::Created {
            world_id: world_id.clone(),
            version: too_new_version,
        };
        let Ok(mut bad_ver_bytes) = serde_json::to_vec(&bad_ver_entry) else {
            prop_assert!(false, "serialize failed");
            unreachable!();
        };
        bad_ver_bytes.push(b'\n');
        match project(Cursor::new(bad_ver_bytes), &req, None) {
            Err(OwnerReportError::UnsupportedJournalVersion { version }) => {
                prop_assert_eq!(version, too_new_version);
            }
            other => prop_assert!(false, "expected UnsupportedJournalVersion, got {other:?}"),
        }

        let valid_header = JournalEntry::Created {
            world_id,
            version: MAX_JOURNAL_VERSION,
        };
        let Ok(line_bytes) = serde_json::to_vec(&valid_header) else {
            prop_assert!(false, "serialize failed");
            unreachable!();
        };
        let mut dup_bytes = Vec::with_capacity(line_bytes.len().saturating_mul(2).saturating_add(2));
        dup_bytes.extend_from_slice(&line_bytes);
        dup_bytes.push(b'\n');
        dup_bytes.extend_from_slice(&line_bytes);
        dup_bytes.push(b'\n');
        match project(Cursor::new(dup_bytes), &req, None) {
            Err(OwnerReportError::Malformed { line }) => prop_assert_eq!(line, 2),
            other => prop_assert!(false, "expected Malformed line 2, got {other:?}"),
        }
    }

    #[test]
    fn prop_project_rejects_oversized_line(
        max_line in 1usize..=64usize,
        overflow in 1usize..=32usize,
    ) {
        let mut req = make_request("world-limit", 0, 100);
        req.limits.max_line_bytes = max_line;
        let payload = vec![b'a'; max_line.saturating_add(overflow)];
        match project(Cursor::new(payload), &req, None) {
            Err(OwnerReportError::OversizedLine { line }) => prop_assert_eq!(line, 1),
            other => prop_assert!(false, "expected OversizedLine, got {other:?}"),
        }
    }

    #[test]
    fn prop_preflight_shortfall_extreme_budget_and_debug_redaction(
        raw in proptest::collection::vec((any::<u8>(), 0u8..3u8), 0..=32),
        min_participants in 2usize..=5usize,
    ) {
        let samples: Vec<PreflightShortfallSample> = raw
            .iter()
            .map(|&(p, k)| PreflightShortfallSample {
                participant: [p; 16],
                kind: kind_from_byte(k),
            })
            .collect();

        let Ok(slice_cells) = aggregate_preflight_shortfalls(&samples, min_participants, usize::MAX)
        else {
            prop_assert!(false, "usize::MAX budget should clamp cleanly");
            unreachable!();
        };

        let Ok(mut acc) = PreflightShortfallAccumulator::new(min_participants, usize::MAX) else {
            prop_assert!(false, "accumulator construction should succeed");
            unreachable!();
        };
        for &s in &samples {
            let sample_dbg = format!("{s:?}");
            prop_assert!(sample_dbg.contains("PreflightShortfallSample"));
            prop_assert!(!sample_dbg.contains("participant"));
            prop_assert!(acc.observe(s).is_ok());
        }
        let Ok(stream_cells) = acc.finish() else {
            prop_assert!(false, "accumulator finish should succeed");
            unreachable!();
        };
        prop_assert_eq!(slice_cells, stream_cells);
    }

    #[test]
    fn prop_with_live_preserves_durable_sections_and_sets_program_runs(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        as_of in any::<u64>(),
        connected in any::<u64>(),
        sessions in any::<u64>(),
        updates in any::<u64>(),
        wants in any::<u64>(),
        include_calls in any::<bool>(),
    ) {
        let req = make_request(&world_id, 10, 200);
        let Ok(base) = project(Cursor::new(Vec::<u8>::new()), &req, None) else {
            prop_assert!(false, "empty projection failed");
            unreachable!();
        };

        let program_calls = include_calls.then(|| {
            let mut by_call = BTreeMap::new();
            by_call.insert("update", updates);
            by_call.insert("wants", wants);
            ProgramCallCounts {
                by_call,
                since_unix_ms: Some(as_of),
            }
        });
        let snapshot = LiveSnapshot {
            as_of_unix_ms: as_of,
            connected_participants: connected,
            sessions,
            program_calls,
        };

        let with_live = base.clone().with_live(Some(&snapshot));
        prop_assert_eq!(with_live.world_id, base.world_id);
        prop_assert_eq!(with_live.journal, base.journal);
        prop_assert_eq!(with_live.joins, base.joins);
        prop_assert_eq!(with_live.storage, base.storage);
        prop_assert_eq!(with_live.members.active_count, Measured::Known(connected));
        prop_assert_eq!(with_live.members.sessions, Measured::Known(sessions));
        prop_assert_eq!(with_live.members.as_of_unix_ms, Some(as_of));
        prop_assert!(!with_live.program_runs.complete);

        if include_calls {
            prop_assert_eq!(with_live.program_runs.count, Measured::Known(updates));
            prop_assert_eq!(
                with_live.program_runs.scope,
                ProgramRunScope::ProgramInstanceInProcess
            );
        } else {
            prop_assert_eq!(
                with_live.program_runs.count,
                Measured::Unavailable(UnavailableReason::ProgramRunsNotRecorded)
            );
            prop_assert_eq!(with_live.program_runs.scope, ProgramRunScope::None);
        }
    }

    #[test]
    fn prop_measured_accessors_and_unavailable_descriptions(
        value in any::<u64>(),
        reason_idx in 0u8..6u8,
    ) {
        let reason = match reason_idx {
            0 => UnavailableReason::JoinTimeNotRecorded,
            1 => UnavailableReason::RevokeTimeNotRecorded,
            2 => UnavailableReason::NoJoins,
            3 => UnavailableReason::LiveStateNotProvided,
            4 => UnavailableReason::ProgramRunsNotRecorded,
            _ => UnavailableReason::StorageNotMeasured,
        };
        let known = Measured::Known(value);
        prop_assert_eq!(known.value(), Some(&value));
        prop_assert_eq!(known.reason(), None);

        let unavailable: Measured<u64> = Measured::Unavailable(reason);
        prop_assert_eq!(unavailable.value(), None);
        prop_assert_eq!(unavailable.reason(), Some(reason));
        prop_assert!(!reason.describe().is_empty());
    }
}
