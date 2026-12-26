//! Property-based tests for `id_worlds::world_owner_report`.
//!
//! Exercises journal projection (`project`), `ReportWindow` and `ReportLimits`
//! invariants, torn-tail and participant-cap incompleteness, `with_live`
//! non-interference with durable facts, `check_schema_version`, `Measured<T>`
//! JSON serialization, and `PreflightShortfallAccumulator` JSON invariants.

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Participant};
use id_worlds::world_owner_report::{
    LiveSnapshot, Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample, ProgramCallCounts,
    ProgramRunScope, ReportLimits, ReportRequest, ReportWindow, UnavailableReason,
    aggregate_preflight_shortfalls, check_schema_version, project,
};
use proptest::prelude::*;

const WORLD_ID: &str = "world-prop-owner";

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry)?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

fn issued_entry(
    id: u64,
    parent: Option<u64>,
    subject: Option<String>,
    issued_at: Option<u64>,
) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("user-{id}"),
        },
        digest: format!("{id:064x}"),
        scopes: 1,
        parent,
        expires_at: None,
        uses: None,
        used: 0,
        subject,
        issued_at,
    }
}

fn revoked_entry(id: u64, revoked_at: Option<u64>) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id: id,
        by: None,
        revoked_at,
    }
}

fn kind_from_idx(idx: u8) -> PreflightShortfallKind {
    match idx % 3 {
        0 => PreflightShortfallKind::MissingCapability,
        1 => PreflightShortfallKind::IncompatibleProvider,
        _ => PreflightShortfallKind::InsufficientBudget,
    }
}

proptest! {
    #[test]
    fn project_conserves_join_and_revoke_invariants_and_is_deterministic(
        window_from in 1_000u64..50_000u64,
        window_span in 0u64..50_000u64,
        sample_limit in 0usize..12usize,
        max_participants in 1usize..25usize,
        events in prop::collection::vec(
            (
                1u64..20u64,
                any::<bool>(),
                proptest::option::of(0u8..5u8),
                proptest::option::of(1_000u64..100_000u64),
                any::<bool>(),
                proptest::option::of(1_000u64..100_000u64),
            ),
            0..30,
        ),
        append_torn_tail in any::<bool>(),
    ) {
        let mut entries = vec![JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        }];
        for (pid, delegated, subj_idx, issued_at, do_revoke, revoked_at) in events {
            let parent = if delegated { Some(0) } else { None };
            let subject = subj_idx.map(|s| format!("acct-{s}"));
            entries.push(issued_entry(pid, parent, subject, issued_at));
            if do_revoke {
                entries.push(revoked_entry(pid, revoked_at));
            }
        }

        let Ok(mut bytes) = encode_journal(&entries) else {
            return Err(TestCaseError::fail("failed to encode journal"));
        };
        if append_torn_tail {
            bytes.extend_from_slice(b"{\"partial_unterminated\":");
        }

        let req = ReportRequest {
            world_id: WORLD_ID.to_owned(),
            generated_at_unix_ms: 200_000,
            window: ReportWindow {
                from_unix_ms: window_from,
                to_unix_ms: window_from.saturating_add(window_span),
            },
            limits: ReportLimits {
                max_line_bytes: 64 * 1024,
                max_participants,
                sample_limit,
            },
        };

        let Ok(report_a) = project(Cursor::new(&bytes), &req, None) else {
            return Err(TestCaseError::fail("project returned unexpected error"));
        };
        let Ok(report_b) = project(Cursor::new(&bytes), &req, None) else {
            return Err(TestCaseError::fail("second project returned unexpected error"));
        };
        prop_assert_eq!(&report_a, &report_b);

        prop_assert_eq!(report_a.schema_version, OWNER_REPORT_SCHEMA_VERSION);
        prop_assert_eq!(report_a.journal.torn_tail, append_torn_tail);
        if append_torn_tail {
            prop_assert!(!report_a.joins.complete);
        }

        let j = &report_a.joins;
        prop_assert!(j.count <= max_participants as u64);
        prop_assert_eq!(j.count, j.host_issued.saturating_add(j.delegated));
        prop_assert!(j.revoked <= j.count);
        prop_assert!(j.untimed <= j.count);
        prop_assert!(j.revoked_untimed <= j.revoked);
        prop_assert!(j.recent.len() <= sample_limit);
        prop_assert!(j.recent.len() as u64 <= j.count);

        if j.count == 0 {
            prop_assert_eq!(&j.in_window, &Measured::Known(0));
            prop_assert_eq!(&j.available_since, &Measured::Unavailable(UnavailableReason::NoJoins));
            prop_assert!(j.in_window_complete);
        }
        if j.revoked_untimed > 0 {
            prop_assert_eq!(
                &j.revoked_in_window,
                &Measured::Unavailable(UnavailableReason::RevokeTimeNotRecorded)
            );
        }

        // JSON schema check passes and Unavailable storage encodes null + reason.
        let Ok(json_val) = serde_json::to_value(&report_a) else {
            return Err(TestCaseError::fail("failed to serialize OwnerReport"));
        };
        prop_assert_eq!(check_schema_version(&json_val), Ok(OWNER_REPORT_SCHEMA_VERSION));
        prop_assert_eq!(&json_val["storage"]["value"], &serde_json::Value::Null);
        prop_assert_eq!(
            &json_val["storage"]["reason"],
            &serde_json::Value::String("storage_not_measured".to_owned())
        );
    }

    #[test]
    fn project_rejects_inverted_window_and_wrong_world(
        from_ms in 1u64..100_000u64,
        delta in 1u64..100_000u64,
    ) {
        let Ok(bytes) = encode_journal(&[JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        }]) else {
            return Err(TestCaseError::fail("encode failed"));
        };

        let bad_window = ReportRequest {
            world_id: WORLD_ID.to_owned(),
            generated_at_unix_ms: 100_000,
            window: ReportWindow {
                from_unix_ms: from_ms.saturating_add(delta),
                to_unix_ms: from_ms,
            },
            limits: ReportLimits::default(),
        };
        prop_assert!(matches!(
            project(Cursor::new(&bytes), &bad_window, None),
            Err(OwnerReportError::InvalidWindow)
        ));

        let wrong_world = ReportRequest {
            world_id: "other-world".to_owned(),
            generated_at_unix_ms: 100_000,
            window: ReportWindow {
                from_unix_ms: 0,
                to_unix_ms: 100_000,
            },
            limits: ReportLimits::default(),
        };
        prop_assert!(matches!(
            project(Cursor::new(&bytes), &wrong_world, None),
            Err(OwnerReportError::WrongWorld { .. })
        ), "assertion failed");
    }

    #[test]
    fn with_live_preserves_durable_sections_and_marks_program_runs_incomplete(
        as_of in any::<u64>(),
        connected in any::<u64>(),
        sessions in any::<u64>(),
        update_calls in any::<u64>(),
        has_calls in any::<bool>(),
    ) {
        let Ok(bytes) = encode_journal(&[
            JournalEntry::Created {
                world_id: WORLD_ID.to_owned(),
                version: MAX_JOURNAL_VERSION,
            },
            issued_entry(1, None, Some("alice".to_owned()), Some(5_000)),
        ]) else {
            return Err(TestCaseError::fail("encode failed"));
        };
        let req = ReportRequest {
            world_id: WORLD_ID.to_owned(),
            generated_at_unix_ms: 10_000,
            window: ReportWindow {
                from_unix_ms: 0,
                to_unix_ms: 10_000,
            },
            limits: ReportLimits::default(),
        };
        let Ok(base) = project(Cursor::new(&bytes), &req, None) else {
            return Err(TestCaseError::fail("project failed"));
        };

        let program_calls = if has_calls {
            let mut by_call = BTreeMap::new();
            by_call.insert("update", update_calls);
            Some(ProgramCallCounts {
                by_call,
                since_unix_ms: Some(1_000),
            })
        } else {
            None
        };
        let snapshot = LiveSnapshot {
            as_of_unix_ms: as_of,
            connected_participants: connected,
            sessions,
            program_calls,
        };

        let enriched = base.clone().with_live(Some(&snapshot));
        prop_assert_eq!(enriched.joins, base.joins);
        prop_assert_eq!(enriched.journal, base.journal);
        prop_assert_eq!(enriched.storage, base.storage);
        prop_assert_eq!(enriched.members.active_count, Measured::Known(connected));
        prop_assert_eq!(enriched.members.sessions, Measured::Known(sessions));
        prop_assert_eq!(enriched.members.as_of_unix_ms, Some(as_of));
        prop_assert!(!enriched.program_runs.complete);
        if has_calls {
            prop_assert_eq!(enriched.program_runs.count, Measured::Known(update_calls));
            prop_assert_eq!(
                enriched.program_runs.scope,
                ProgramRunScope::ProgramInstanceInProcess
            );
        } else {
            prop_assert_eq!(
                enriched.program_runs.count,
                Measured::Unavailable(UnavailableReason::ProgramRunsNotRecorded)
            );
            prop_assert_eq!(enriched.program_runs.scope, ProgramRunScope::None);
        }
    }

    #[test]
    fn check_schema_version_and_shortfall_suppression_boundaries(
        version in any::<u64>(),
        raw in prop::collection::vec((any::<u8>(), 0u8..3u8), 0..24),
        min_participants in 2usize..5usize,
    ) {
        let val = serde_json::json!({
            "schema_version": version,
            "future_optional_field": true,
        });
        if version == u64::from(OWNER_REPORT_SCHEMA_VERSION) {
            prop_assert_eq!(check_schema_version(&val), Ok(OWNER_REPORT_SCHEMA_VERSION));
        } else {
            prop_assert_eq!(check_schema_version(&val), Err(Some(version)));
        }

        let samples: Vec<PreflightShortfallSample> = raw
            .into_iter()
            .map(|(p, k)| PreflightShortfallSample {
                participant: [p; 16],
                kind: kind_from_idx(k),
            })
            .collect();

        if !samples.is_empty() {
            prop_assert_eq!(
                aggregate_preflight_shortfalls(&samples, min_participants, samples.len() - 1),
                Err(PreflightShortfallError::TooManySamples)
            );
        }

        let Ok(cells) = aggregate_preflight_shortfalls(&samples, min_participants, samples.len())
        else {
            return Err(TestCaseError::fail("expected Ok with sufficient budget"));
        };
        for cell in &cells {
            prop_assert!(cell.participants >= min_participants);
        }
        let Ok(encoded) = serde_json::to_value(&cells) else {
            return Err(TestCaseError::fail("shortfall cells failed to serialize"));
        };
        prop_assert!(encoded.is_array());
    }
}
