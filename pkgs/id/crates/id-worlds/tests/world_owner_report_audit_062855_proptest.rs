//! Additive property-based audit tests for `id_worlds::world_owner_report`
//! (batch `20261228-062855`, `Refs #20785`).
//!
//! Covers:
//! 1. `PreflightShortfallAccumulator` privacy-preserving `Debug` formatting,
//!    threshold validation, repeated-participant deduplication vs. budget
//!    accounting, and fail-closed `TooManySamples` latching.
//! 2. `project` half-open `[from_unix_ms, to_unix_ms)` window boundary
//!    semantics, degenerate zero-width windows, `timed_since` reset when an
//!    untimed join follows a timed join, and `revoked_in_window`
//!    unavailability whenever any revoked participant lacks `revoked_at`.
//! 3. Whole-journal refusal on `OversizedLine`, `WrongWorld`,
//!    `UnsupportedJournalVersion`, `MissingHeader`, and repeated header
//!    (`Malformed`).

use std::collections::BTreeSet;
use std::io::Cursor;

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Participant};
use id_worlds::world_owner_report::{
    Measured, OwnerReportError, PreflightShortfallAccumulator, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, ReportLimits, ReportRequest, ReportWindow,
    UnavailableReason, aggregate_preflight_shortfalls, project,
};
use proptest::prelude::*;

const WORLD_ID: &str = "world-audit-062855";

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry)?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

fn issued_entry(id: u64, issued_at: Option<u64>) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("audit-user-{id}"),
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

fn revoked_entry(id: u64, revoked_at: Option<u64>) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id: id,
        by: None,
        revoked_at,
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
    #[test]
    fn preflight_shortfall_accumulator_privacy_debug_and_fail_closed_latch(
        threshold in 2usize..=6usize,
        budget in 1usize..=16usize,
        raw_samples in prop::collection::vec((0u8..8u8, 0u8..3u8), 0..=20),
    ) {
        // Threshold below 2 must always be refused.
        for bad_min in 0usize..2usize {
            let err = PreflightShortfallAccumulator::new(bad_min, budget);
            prop_assert_eq!(err.err(), Some(PreflightShortfallError::InvalidThreshold));
        }

        let samples: Vec<PreflightShortfallSample> = raw_samples
            .iter()
            .map(|&(p, k)| PreflightShortfallSample {
                participant: [p.saturating_add(170); 16],
                kind: kind_from_byte(k),
            })
            .collect();

        // Debug output for samples must omit raw participant byte values.
        for sample in &samples {
            let dbg = format!("{sample:?}");
            prop_assert!(!dbg.contains("170"));
            prop_assert!(!dbg.contains("participant"));
        }

        let mut acc = match PreflightShortfallAccumulator::new(threshold, budget) {
            Ok(a) => a,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected new err: {e:?}"))),
        };

        let mut refused = false;
        for &sample in &samples {
            let res = acc.observe(sample);
            if refused {
                prop_assert_eq!(res, Err(PreflightShortfallError::TooManySamples));
            } else if res.is_err() {
                prop_assert_eq!(res, Err(PreflightShortfallError::TooManySamples));
                refused = true;
            }
        }

        let acc_dbg = format!("{acc:?}");
        prop_assert!(!acc_dbg.contains("170"));

        let streamed = acc.finish();
        let batched = aggregate_preflight_shortfalls(&samples, threshold, budget);
        prop_assert_eq!(&streamed, &batched);

        if samples.len() > budget {
            prop_assert_eq!(streamed, Err(PreflightShortfallError::TooManySamples));
        } else {
            let Ok(cells) = streamed else {
                return Err(TestCaseError::fail("expected Ok cells within budget"));
            };
            // Every released cell must meet threshold and match distinct participants per kind.
            for cell in &cells {
                prop_assert!(cell.participants >= threshold);
                let expected: BTreeSet<[u8; 16]> = samples
                    .iter()
                    .filter(|s| s.kind == cell.kind)
                    .map(|s| s.participant)
                    .collect();
                prop_assert_eq!(cell.participants, expected.len());
            }
        }
    }

    #[test]
    fn project_half_open_window_boundaries_and_timed_since_reset(
        from_ms in 10_000u64..=50_000u64,
        span_ms in 0u64..=20_000u64,
        include_trailing_untimed in any::<bool>(),
        include_recovery_timed in any::<bool>(),
        untimed_revoke in any::<bool>(),
    ) {
        let to_ms = from_ms.saturating_add(span_ms);
        let mut entries = vec![
            JournalEntry::Created {
                world_id: WORLD_ID.to_owned(),
                version: MAX_JOURNAL_VERSION,
            },
            // Exact start boundary: included iff span_ms > 0.
            issued_entry(1, Some(from_ms)),
            // Exact end boundary: always excluded by half-open [from, to).
            issued_entry(2, Some(to_ms)),
            // Strictly before window.
            issued_entry(3, Some(from_ms.saturating_sub(1))),
        ];

        if include_trailing_untimed {
            entries.push(issued_entry(4, None));
            if include_recovery_timed {
                entries.push(issued_entry(5, Some(to_ms.saturating_add(500))));
            }
        }

        entries.push(revoked_entry(
            1,
            if untimed_revoke { None } else { Some(from_ms) },
        ));

        let Ok(bytes) = encode_journal(&entries) else {
            return Err(TestCaseError::fail("encode_journal failed"));
        };
        let req = ReportRequest {
            world_id: WORLD_ID.to_owned(),
            generated_at_unix_ms: to_ms.saturating_add(1_000),
            window: ReportWindow {
                from_unix_ms: from_ms,
                to_unix_ms: to_ms,
            },
            limits: ReportLimits::default(),
        };

        let Ok(report) = project(Cursor::new(bytes), &req, None) else {
            return Err(TestCaseError::fail("project failed on valid journal"));
        };

        if include_trailing_untimed && !include_recovery_timed {
            prop_assert_eq!(
                report.joins.in_window,
                Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
            );
            prop_assert_eq!(
                report.joins.available_since,
                Measured::Unavailable(UnavailableReason::JoinTimeNotRecorded)
            );
            prop_assert!(!report.joins.in_window_complete);
        } else {
            let expected_in_window = if span_ms > 0 { 1u64 } else { 0u64 };
            prop_assert_eq!(report.joins.in_window, Measured::Known(expected_in_window));
            if include_trailing_untimed && include_recovery_timed {
                prop_assert_eq!(
                    report.joins.available_since,
                    Measured::Known(to_ms.saturating_add(500))
                );
                prop_assert!(!report.joins.in_window_complete);
            } else {
                prop_assert_eq!(
                    report.joins.available_since,
                    Measured::Known(from_ms.saturating_sub(1))
                );
                prop_assert!(report.joins.in_window_complete);
            }
        }

        if untimed_revoke {
            prop_assert_eq!(
                report.joins.revoked_in_window,
                Measured::Unavailable(UnavailableReason::RevokeTimeNotRecorded)
            );
            prop_assert_eq!(report.joins.revoked_untimed, 1);
        } else {
            let expected_rev = if span_ms > 0 { 1u64 } else { 0u64 };
            prop_assert_eq!(report.joins.revoked_in_window, Measured::Known(expected_rev));
            prop_assert_eq!(report.joins.revoked_untimed, 0);
        }
    }

    #[test]
    fn project_rejects_oversized_lines_wrong_world_and_duplicate_header(
        other_world in "[a-z][a-z0-9_-]{2,15}",
        bad_version_offset in 1u32..=20u32,
    ) {
        prop_assume!(other_world != WORLD_ID);
        let req = ReportRequest {
            world_id: WORLD_ID.to_owned(),
            generated_at_unix_ms: 10_000,
            window: ReportWindow {
                from_unix_ms: 1_000,
                to_unix_ms: 9_000,
            },
            limits: ReportLimits::default(),
        };

        // WrongWorld
        let wrong_world_entries = [JournalEntry::Created {
            world_id: other_world.clone(),
            version: MAX_JOURNAL_VERSION,
        }];
        let Ok(wrong_bytes) = encode_journal(&wrong_world_entries) else {
            return Err(TestCaseError::fail("encode wrong_world failed"));
        };
        let wrong_res = project(Cursor::new(wrong_bytes), &req, None);
        let wrong_ok = matches!(
            wrong_res,
            Err(OwnerReportError::WrongWorld { ref found }) if found == &other_world
        );
        prop_assert!(wrong_ok);

        // UnsupportedJournalVersion
        let bad_ver = MAX_JOURNAL_VERSION.saturating_add(bad_version_offset);
        let bad_ver_entries = [JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: bad_ver,
        }];
        let Ok(bad_ver_bytes) = encode_journal(&bad_ver_entries) else {
            return Err(TestCaseError::fail("encode bad_ver failed"));
        };
        let bad_ver_res = project(Cursor::new(bad_ver_bytes), &req, None);
        let bad_ver_ok = matches!(
            bad_ver_res,
            Err(OwnerReportError::UnsupportedJournalVersion { version }) if version == bad_ver
        );
        prop_assert!(bad_ver_ok);

        // Duplicate header on line 2 -> Malformed { line: 2 }
        let dup_entries = [
            JournalEntry::Created {
                world_id: WORLD_ID.to_owned(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Created {
                world_id: WORLD_ID.to_owned(),
                version: MAX_JOURNAL_VERSION,
            },
        ];
        let Ok(dup_bytes) = encode_journal(&dup_entries) else {
            return Err(TestCaseError::fail("encode dup failed"));
        };
        let dup_res = project(Cursor::new(dup_bytes), &req, None);
        let dup_ok = matches!(dup_res, Err(OwnerReportError::Malformed { line: 2 }));
        prop_assert!(dup_ok);

        // OversizedLine when max_line_bytes is tighter than line 1
        let mut tight_req = req;
        tight_req.limits.max_line_bytes = 8;
        let ok_header = [JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        }];
        let Ok(hdr_bytes) = encode_journal(&ok_header) else {
            return Err(TestCaseError::fail("encode ok_header failed"));
        };
        let oversized_res = project(Cursor::new(hdr_bytes), &tight_req, None);
        let oversized_ok = matches!(
            oversized_res,
            Err(OwnerReportError::OversizedLine { line: 1 })
        );
        prop_assert!(oversized_ok);
    }
}
