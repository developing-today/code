//! Property-based and boundary audit tests for `id_worlds::world_owner_report`.
//!
//! Exercises journal projection (`project`) join/delegation/revocation/window
//! invariants, `max_participants` and `sample_limit` bounds, `OwnerReport::with_live`
//! durable-section preservation, `check_schema_version`, torn-tail handling,
//! untimed-join `available_since` semantics, and refusal error modes.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Participant};
use id_worlds::world_owner_report::{
    LiveSnapshot, Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError, ProgramCallCounts,
    ProgramRunScope, ReportLimits, ReportRequest, ReportWindow, UnavailableReason,
    check_schema_version, project,
};
use proptest::prelude::*;

fn push_entry(buf: &mut Vec<u8>, entry: &JournalEntry) -> Result<(), String> {
    let mut line =
        serde_json::to_vec(entry).map_err(|err| format!("serialize JournalEntry failed: {err}"))?;
    line.push(b'\n');
    buf.extend_from_slice(&line);
    Ok(())
}

fn issued_entry(
    id: u64,
    delegated: bool,
    subject: Option<String>,
    issued_at: Option<u64>,
) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("p-{id}"),
        },
        digest: "0".repeat(64),
        scopes: 1,
        parent: delegated.then_some(0),
        expires_at: None,
        uses: None,
        used: 0,
        subject,
        issued_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_project_join_counts_window_and_revocation_invariants(
        events in prop::collection::vec(
            (1_u64..=30_u64, any::<bool>(), 0_u8..5_u8, 1_000_u64..5_000_u64, any::<bool>(), 1_000_u64..5_000_u64),
            1..=12,
        ),
        win_start in 1_000_u64..4_000_u64,
        win_len in 0_u64..2_000_u64,
        sample_limit in 0_usize..=8_usize,
    ) {
        let world_id = "world-owner-prop".to_owned();
        let win_end = win_start.saturating_add(win_len);
        let mut bytes = Vec::new();
        push_entry(
            &mut bytes,
            &JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        )
        .map_err(TestCaseError::fail)?;

        let mut seen_ids = BTreeSet::new();
        let mut expected_delegated = 0_u64;
        let mut expected_revoked = BTreeSet::new();
        let mut expected_subjects = BTreeSet::new();

        for (pid, delegated, subj_idx, issued_at, do_revoke, revoked_at) in &events {
            let subj = (*subj_idx > 0).then(|| format!("acct-{subj_idx}"));
            push_entry(
                &mut bytes,
                &issued_entry(*pid, *delegated, subj.clone(), Some(*issued_at)),
            )
            .map_err(TestCaseError::fail)?;

            if seen_ids.insert(*pid) {
                if *delegated {
                    expected_delegated = expected_delegated.saturating_add(1);
                }
                if let Some(s) = subj {
                    expected_subjects.insert(s);
                }
            }
            if *do_revoke {
                push_entry(
                    &mut bytes,
                    &JournalEntry::Revoked {
                        participant_id: *pid,
                        by: None,
                        revoked_at: Some(*revoked_at),
                    },
                )
                .map_err(TestCaseError::fail)?;
                if seen_ids.contains(pid) {
                    expected_revoked.insert(*pid);
                }
            }
        }

        let req = ReportRequest {
            world_id: world_id.clone(),
            generated_at_unix_ms: win_end,
            window: ReportWindow {
                from_unix_ms: win_start,
                to_unix_ms: win_end,
            },
            limits: ReportLimits {
                sample_limit,
                ..ReportLimits::default()
            },
        };

        let report = project(Cursor::new(&bytes), &req, None)
            .map_err(|err| TestCaseError::fail(format!("project failed: {err}")))?;

        prop_assert_eq!(report.schema_version, OWNER_REPORT_SCHEMA_VERSION);
        let json_val = serde_json::to_value(&report)
            .map_err(|err| TestCaseError::fail(format!("serialize OwnerReport failed: {err}")))?;
        prop_assert_eq!(
            check_schema_version(&json_val),
            Ok(OWNER_REPORT_SCHEMA_VERSION)
        );

        let expected_count = u64::try_from(seen_ids.len())
            .map_err(|err| TestCaseError::fail(format!("count conversion failed: {err}")))?;
        let expected_revoked_count = u64::try_from(expected_revoked.len())
            .map_err(|err| TestCaseError::fail(format!("revoked conversion failed: {err}")))?;
        let expected_subj_count = u64::try_from(expected_subjects.len())
            .map_err(|err| TestCaseError::fail(format!("subjects conversion failed: {err}")))?;

        prop_assert_eq!(report.joins.count, expected_count);
        prop_assert_eq!(report.joins.delegated, expected_delegated);
        prop_assert_eq!(
            report.joins.host_issued.saturating_add(report.joins.delegated),
            report.joins.count
        );
        prop_assert_eq!(report.joins.revoked, expected_revoked_count);
        prop_assert_eq!(report.joins.distinct_subjects, expected_subj_count);
        prop_assert_eq!(report.joins.untimed, 0);
        prop_assert_eq!(report.joins.revoked_untimed, 0);
        prop_assert!(report.joins.complete);
        prop_assert!(!report.journal.torn_tail);
        prop_assert!(report.joins.recent.len() <= sample_limit);
        prop_assert_eq!(
            report.members.active_count,
            Measured::Unavailable(UnavailableReason::LiveStateNotProvided)
        );
        prop_assert_eq!(
            report.program_runs.count,
            Measured::Unavailable(UnavailableReason::ProgramRunsNotRecorded)
        );
        prop_assert_eq!(
            report.storage,
            Measured::Unavailable(UnavailableReason::StorageNotMeasured)
        );
    }

    #[test]
    fn prop_project_max_participants_and_sample_limit_bounds(
        total in 1_u64..=18_u64,
        max_participants in 1_usize..=10_usize,
        sample_limit in 0_usize..=8_usize,
    ) {
        let world_id = "world-bounds".to_owned();
        let mut bytes = Vec::new();
        push_entry(
            &mut bytes,
            &JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        )
        .map_err(TestCaseError::fail)?;

        for pid in 1..=total {
            push_entry(&mut bytes, &issued_entry(pid, false, None, Some(10_000 + pid)))
                .map_err(TestCaseError::fail)?;
        }

        let req = ReportRequest {
            world_id,
            generated_at_unix_ms: 20_000,
            window: ReportWindow {
                from_unix_ms: 10_000,
                to_unix_ms: 20_000,
            },
            limits: ReportLimits {
                max_participants,
                sample_limit,
                ..ReportLimits::default()
            },
        };

        let report = project(Cursor::new(&bytes), &req, None)
            .map_err(|err| TestCaseError::fail(format!("project failed: {err}")))?;

        let max_p_u64 = u64::try_from(max_participants)
            .map_err(|err| TestCaseError::fail(format!("u64 conversion failed: {err}")))?;
        let expected_admitted = total.min(max_p_u64);
        prop_assert_eq!(report.joins.count, expected_admitted);
        prop_assert_eq!(report.joins.complete, total <= max_p_u64);

        let expected_recent_len = usize::try_from(expected_admitted)
            .map_or(sample_limit, |admitted| admitted.min(sample_limit));
        prop_assert_eq!(report.joins.recent.len(), expected_recent_len);
        // Newest admitted participant comes first in `recent`.
        if let Some(first) = report.joins.recent.first() {
            prop_assert_eq!(first.participant_id, expected_admitted);
        }
    }

    #[test]
    fn prop_with_live_preserves_durable_sections(
        connected in any::<u64>(),
        sessions in any::<u64>(),
        update_calls in any::<u64>(),
        as_of in any::<u64>(),
    ) {
        let world_id = "world-live".to_owned();
        let mut bytes = Vec::new();
        push_entry(
            &mut bytes,
            &JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        )
        .map_err(TestCaseError::fail)?;

        let req = ReportRequest {
            world_id,
            generated_at_unix_ms: 50_000,
            window: ReportWindow {
                from_unix_ms: 0,
                to_unix_ms: 50_000,
            },
            limits: ReportLimits::default(),
        };

        let base = project(Cursor::new(&bytes), &req, None)
            .map_err(|err| TestCaseError::fail(format!("project failed: {err}")))?;

        let mut by_call = BTreeMap::new();
        by_call.insert("update", update_calls);
        let live = LiveSnapshot {
            as_of_unix_ms: as_of,
            connected_participants: connected,
            sessions,
            program_calls: Some(ProgramCallCounts {
                by_call,
                since_unix_ms: Some(1_000),
            }),
        };

        let enriched = base.clone().with_live(Some(&live));
        prop_assert_eq!(&enriched.joins, &base.joins);
        prop_assert_eq!(&enriched.journal, &base.journal);
        prop_assert_eq!(&enriched.storage, &base.storage);
        prop_assert_eq!(enriched.members.active_count, Measured::Known(connected));
        prop_assert_eq!(enriched.members.sessions, Measured::Known(sessions));
        prop_assert_eq!(enriched.members.as_of_unix_ms, Some(as_of));
        prop_assert_eq!(enriched.program_runs.count, Measured::Known(update_calls));
        prop_assert_eq!(enriched.program_runs.scope, ProgramRunScope::ProgramInstanceInProcess);
        prop_assert!(!enriched.program_runs.complete);

        let cleared = enriched.with_live(None);
        prop_assert_eq!(cleared, base);
    }
}

#[test]
fn test_project_error_modes_and_torn_tail_handling() -> Result<(), String> {
    let req = ReportRequest {
        world_id: "world-alpha".to_owned(),
        generated_at_unix_ms: 10_000,
        window: ReportWindow {
            from_unix_ms: 0,
            to_unix_ms: 10_000,
        },
        limits: ReportLimits::default(),
    };

    // 1. Missing header (Issued on line 1).
    let mut no_header = Vec::new();
    push_entry(&mut no_header, &issued_entry(1, false, None, Some(100)))?;
    assert!(matches!(
        project(Cursor::new(&no_header), &req, None),
        Err(OwnerReportError::MissingHeader)
    ));

    // 2. Wrong world id.
    let mut wrong_world = Vec::new();
    push_entry(
        &mut wrong_world,
        &JournalEntry::Created {
            world_id: "world-other".to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
    )?;
    assert!(matches!(
        project(Cursor::new(&wrong_world), &req, None),
        Err(OwnerReportError::WrongWorld { ref found }) if found == "world-other"
    ));

    // 3. Unsupported journal versions (0 and MAX_JOURNAL_VERSION + 1).
    for bad_ver in [0_u32, MAX_JOURNAL_VERSION.saturating_add(1)] {
        let mut bad_ver_buf = Vec::new();
        push_entry(
            &mut bad_ver_buf,
            &JournalEntry::Created {
                world_id: "world-alpha".to_owned(),
                version: bad_ver,
            },
        )?;
        assert!(matches!(
            project(Cursor::new(&bad_ver_buf), &req, None),
            Err(OwnerReportError::UnsupportedJournalVersion { version }) if version == bad_ver
        ));
    }

    // 4. Duplicate Created header on line 2.
    let mut dup_header = Vec::new();
    let hdr = JournalEntry::Created {
        world_id: "world-alpha".to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    push_entry(&mut dup_header, &hdr)?;
    push_entry(&mut dup_header, &hdr)?;
    assert!(matches!(
        project(Cursor::new(&dup_header), &req, None),
        Err(OwnerReportError::Malformed { line: 2 })
    ));

    // 5. Oversized line exceeding max_line_bytes.
    let tiny_req = ReportRequest {
        limits: ReportLimits {
            max_line_bytes: 8,
            ..ReportLimits::default()
        },
        ..req.clone()
    };
    assert!(matches!(
        project(Cursor::new(&wrong_world), &tiny_req, None),
        Err(OwnerReportError::OversizedLine { line: 1 })
    ));

    // 6. Torn tail marks torn_tail = true and joins.complete = false.
    let mut torn = Vec::new();
    push_entry(&mut torn, &hdr)?;
    torn.extend_from_slice(b"{\"partial_unterminated_line\":true");
    let report = project(Cursor::new(&torn), &req, None)
        .map_err(|err| format!("torn tail should succeed as incomplete: {err}"))?;
    assert!(report.journal.torn_tail);
    assert!(!report.joins.complete);

    Ok(())
}

#[test]
fn test_untimed_join_after_timed_join_resets_available_since() -> Result<(), String> {
    let mut bytes = Vec::new();
    push_entry(
        &mut bytes,
        &JournalEntry::Created {
            world_id: "world-timed".to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
    )?;
    push_entry(&mut bytes, &issued_entry(1, false, None, Some(5_000)))?;
    push_entry(&mut bytes, &issued_entry(2, false, None, None))?;

    let req = ReportRequest {
        world_id: "world-timed".to_owned(),
        generated_at_unix_ms: 10_000,
        window: ReportWindow {
            from_unix_ms: 0,
            to_unix_ms: 10_000,
        },
        limits: ReportLimits::default(),
    };

    let report = project(Cursor::new(&bytes), &req, None)
        .map_err(|err| format!("project failed: {err}"))?;
    assert_eq!(report.joins.count, 2);
    assert_eq!(report.joins.untimed, 1);
    assert_eq!(
        report.joins.available_since,
        Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
    );
    assert_eq!(
        report.joins.in_window,
        Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
    );
    assert!(!report.joins.in_window_complete);

    Ok(())
}
