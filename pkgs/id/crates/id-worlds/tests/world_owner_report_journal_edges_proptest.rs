//! Complementary property-based tests for `id_worlds::world_owner_report` (Refs #20785).
//!
//! Covers blank-line skipping and `Forked` inheritance count (`inherited_from_fork`),
//! `available_since` reset after untimed joins and `[from_unix_ms, to_unix_ms)` half-open
//! window boundaries, header/version/duplicate-`Created`/oversized-line rejection, and
//! `PreflightShortfallSample` `Debug` redaction + `check_schema_version` non-integer rejection.

use std::io::Cursor;

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Participant};
use id_worlds::world_owner_report::{
    Measured, OWNER_REPORT_SCHEMA_VERSION, OwnerReportError, PreflightShortfallAccumulator,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample, ReportLimits,
    ReportRequest, ReportWindow, UnavailableReason, check_schema_version, project,
};
use proptest::prelude::*;

const WORLD_ID: &str = "world-prop-edges";

fn encode_line(entry: &JournalEntry) -> Result<Vec<u8>, serde_json::Error> {
    let mut line = serde_json::to_vec(entry)?;
    line.push(b'\n');
    Ok(line)
}

fn issued_entry(id: u64, issued_at: Option<u64>) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("p-{id}"),
        },
        digest: format!("{id:064x}"),
        scopes: 1,
        parent: None,
        expires_at: None,
        uses: None,
        used: 0,
        subject: Some(format!("subj-{id}")),
        issued_at,
    }
}

fn base_request(from_unix_ms: u64, to_unix_ms: u64, max_line_bytes: usize) -> ReportRequest {
    ReportRequest {
        world_id: WORLD_ID.to_owned(),
        generated_at_unix_ms: to_unix_ms.max(from_unix_ms),
        window: ReportWindow {
            from_unix_ms,
            to_unix_ms,
        },
        limits: ReportLimits {
            max_line_bytes,
            max_participants: 1_000,
            sample_limit: 20,
        },
    }
}

proptest! {
    #[test]
    fn prop_project_skips_blank_lines_and_counts_inherited_from_fork_accurately(
        pre_fork_ids in prop::collection::vec(1u64..30u64, 0..12),
        post_fork_ids in prop::collection::vec(1u64..30u64, 0..12),
        blank_lines in 0usize..5usize,
        parent_world in "[a-z0-9_-]{3,16}",
    ) {
        let mut raw = Vec::new();
        for _ in 0..blank_lines {
            raw.push(b'\n');
        }
        let header = JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        };
        raw.extend_from_slice(
            &encode_line(&header).map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );

        let mut distinct_before = std::collections::BTreeSet::new();
        let mut distinct_all = std::collections::BTreeSet::new();
        let mut entry_count = 1u64;

        for id in &pre_fork_ids {
            distinct_before.insert(*id);
            distinct_all.insert(*id);
            raw.extend_from_slice(
                &encode_line(&issued_entry(*id, Some(10_000)))
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?,
            );
            entry_count = entry_count.saturating_add(1);
            if blank_lines > 0 {
                raw.push(b'\n');
            }
        }

        let fork = JournalEntry::Forked {
            from_world_id: parent_world.clone(),
            from_module_hash: "0".repeat(64),
            template: false,
            at_sequence: 1,
        };
        raw.extend_from_slice(
            &encode_line(&fork).map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );
        entry_count = entry_count.saturating_add(1);

        for id in &post_fork_ids {
            distinct_all.insert(*id);
            raw.extend_from_slice(
                &encode_line(&issued_entry(*id, Some(20_000)))
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?,
            );
            entry_count = entry_count.saturating_add(1);
        }

        let req = base_request(0, 30_000, 64 * 1024);
        let report = project(Cursor::new(&raw), &req, None)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        prop_assert_eq!(report.journal.entries, entry_count);
        prop_assert_eq!(report.journal.forked_from.as_deref(), Some(parent_world.as_str()));
        prop_assert_eq!(
            report.joins.inherited_from_fork,
            Some(u64::try_from(distinct_before.len()).unwrap_or(u64::MAX))
        );
        prop_assert_eq!(
            report.joins.count,
            u64::try_from(distinct_all.len()).unwrap_or(u64::MAX)
        );
        prop_assert!(report.joins.complete);
    }

    #[test]
    fn prop_project_available_since_resets_after_untimed_and_enforces_half_open_window(
        window_from in 10_000u64..20_000u64,
        window_span in 1u64..10_000u64,
        timed_before in prop::collection::vec(5_000u64..35_000u64, 1..5),
        timed_after in prop::collection::vec(5_000u64..35_000u64, 0..5),
    ) {
        let window_to = window_from.saturating_add(window_span);
        let mut raw = Vec::new();
        raw.extend_from_slice(
            &encode_line(&JournalEntry::Created {
                world_id: WORLD_ID.to_owned(),
                version: MAX_JOURNAL_VERSION,
            })
            .map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );

        let mut next_id = 1u64;
        for ts in &timed_before {
            raw.extend_from_slice(
                &encode_line(&issued_entry(next_id, Some(*ts)))
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?,
            );
            next_id = next_id.saturating_add(1);
        }
        // Insert an untimed join: resets `timed_since` to None until a later timed join appears.
        raw.extend_from_slice(
            &encode_line(&issued_entry(next_id, None))
                .map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );
        next_id = next_id.saturating_add(1);

        for ts in &timed_after {
            raw.extend_from_slice(
                &encode_line(&issued_entry(next_id, Some(*ts)))
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?,
            );
            next_id = next_id.saturating_add(1);
        }

        // Add exact boundary joins at `window_from` (included) and `window_to` (excluded) when `timed_after` is non-empty.
        let mut all_timed = timed_before.clone();
        all_timed.extend(timed_after.iter().copied());
        let expected_in_window = u64::try_from(
            all_timed
                .iter()
                .filter(|&&t| t >= window_from && t < window_to)
                .count(),
        )
        .unwrap_or(u64::MAX);

        let req = base_request(window_from, window_to, 64 * 1024);
        let report = project(Cursor::new(&raw), &req, None)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        prop_assert_eq!(report.joins.untimed, 1);
        if let Some(min_after) = timed_after.iter().copied().min() {
            prop_assert_eq!(report.joins.available_since, Measured::Known(min_after));
            prop_assert_eq!(report.joins.in_window, Measured::Known(expected_in_window));
            prop_assert_eq!(report.joins.in_window_complete, window_from >= min_after);
        } else {
            prop_assert_eq!(
                report.joins.available_since,
                Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
            );
            prop_assert_eq!(
                report.joins.in_window,
                Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
            );
            prop_assert!(!report.joins.in_window_complete);
        }
    }

    #[test]
    fn prop_project_rejects_bad_headers_versions_duplicate_created_and_oversized_lines(
        bad_version in prop_oneof![Just(0u32), (MAX_JOURNAL_VERSION.saturating_add(1))..=(MAX_JOURNAL_VERSION.saturating_add(50))],
    ) {
        let req = base_request(0, 10_000, 64 * 1024);

        // Missing header (first entry is Issued instead of Created).
        let no_hdr = encode_line(&issued_entry(1, Some(100)))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(
            project(Cursor::new(&no_hdr), &req, None),
            Err(OwnerReportError::MissingHeader)
        ));

        // Unsupported journal version (0 or > MAX_JOURNAL_VERSION).
        let bad_ver = encode_line(&JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: bad_version,
        })
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(
            project(Cursor::new(&bad_ver), &req, None),
            Err(OwnerReportError::UnsupportedJournalVersion { version }) if version == bad_version
        ), "expected UnsupportedJournalVersion");

        // Duplicate Created header on line 2 is rejected as Malformed { line: 2 }.
        let valid_hdr = encode_line(&JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        })
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mut dup_hdr = valid_hdr.clone();
        dup_hdr.extend_from_slice(&valid_hdr);
        prop_assert!(matches!(
            project(Cursor::new(&dup_hdr), &req, None),
            Err(OwnerReportError::Malformed { line: 2 })
        ), "expected Malformed line 2");

        // OversizedLine: max_line_bytes == valid_hdr.len() succeeds; valid_hdr.len() - 1 fails on line 1.
        let exact_req = base_request(0, 10_000, valid_hdr.len());
        prop_assert!(project(Cursor::new(&valid_hdr), &exact_req, None).is_ok());

        let tight_req = base_request(0, 10_000, valid_hdr.len().saturating_sub(1));
        prop_assert!(matches!(
            project(Cursor::new(&valid_hdr), &tight_req, None),
            Err(OwnerReportError::OversizedLine { line: 1 })
        ), "expected OversizedLine line 1");
    }

    #[test]
    fn prop_preflight_shortfall_debug_redacts_participant_and_schema_gate_rejects_non_int(
        participant in any::<[u8; 16]>(),
        kind_idx in 0u8..3u8,
        budget in 0usize..8usize,
        bad_str in "[a-zA-Z]{1,12}",
    ) {
        let kind = match kind_idx {
            0 => PreflightShortfallKind::MissingCapability,
            1 => PreflightShortfallKind::IncompatibleProvider,
            _ => PreflightShortfallKind::InsufficientBudget,
        };
        let sample = PreflightShortfallSample { participant, kind };
        let dbg_text = format!("{sample:?}");
        prop_assert!(dbg_text.contains("PreflightShortfallSample"));
        prop_assert!(!dbg_text.contains("participant"));

        // Exhausting sample_budget permanently refuses finish() with TooManySamples.
        let mut acc = PreflightShortfallAccumulator::new(2, budget)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        for _ in 0..budget {
            acc.observe(sample)
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        }
        prop_assert_eq!(acc.observe(sample), Err(PreflightShortfallError::TooManySamples));
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));

        // Non-integer or missing schema_version returns Err(None); valid returns Ok(OWNER_REPORT_SCHEMA_VERSION).
        let str_val = serde_json::json!({ "schema_version": bad_str });
        prop_assert_eq!(check_schema_version(&str_val), Err(None));
        let missing_val = serde_json::json!({ "world_id": WORLD_ID });
        prop_assert_eq!(check_schema_version(&missing_val), Err(None));
        let ok_val = serde_json::json!({ "schema_version": OWNER_REPORT_SCHEMA_VERSION, "extra": true });
        prop_assert_eq!(check_schema_version(&ok_val), Ok(OWNER_REPORT_SCHEMA_VERSION));
    }
}
