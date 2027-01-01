//! Additive property-based and boundary audit tests for
//! `id_worlds::safety_transparency` (`Run 20261230-045139`, `Refs #20785`).
//!
//! Focuses on contracts not pinned by earlier suites:
//! - Blank-line skipping and exact 1-based `journal_line` numbering before and
//!   between `Revoked` entries.
//! - Duplicate `JournalEntry::Created` header rejection with exact line reporting.
//! - Exact `max_line_bytes` boundary behavior for both newline-terminated lines
//!   (where the trailing `\n` counts toward `max_line_bytes`) and unterminated
//!   torn tails.
//! - `action_hash` sensitivity across `at_ms: None` vs `Some(0)` and across
//!   `ReportClosed` vs `AppealDecided` variants with shared fields.
//! - Empty/blank-only `MissingHeader` vs headerless torn-first-line behavior, and
//!   `max_entries == 0` truncation invariants.

use std::error::Error as _;

use id_worlds::safety_appeal::AppealLog;
use id_worlds::safety_review_queue::{ClosureDecision, ClosureLog};
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
    replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct AllowAll;

impl ReadAuthority for AllowAll {
    fn may_read(&self, _reader: &str) -> bool {
        true
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,20}"
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn serialize_entry(entry: &JournalEntry) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(entry)
}

fn is_lower_hex_64(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

proptest! {
    #[test]
    fn prop_blank_lines_shift_journal_line_numbers_and_preserve_order(
        world_id in world_id_strategy(),
        leading_blanks in 0_usize..=4,
        specs in prop::collection::vec(
            (0_usize..=3, 1_u64..10_000, prop::option::of(1_u64..10_000), prop::option::of(0_u64..1_000_000)),
            1..=12,
        ),
        max_entries in 0_usize..=15,
    ) {
        let mut bytes = Vec::new();
        let mut current_line = 0_u64;

        for _ in 0..leading_blanks {
            bytes.push(b'\n');
            current_line = current_line.saturating_add(1);
        }

        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let header_bytes = serialize_entry(&header)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        bytes.extend_from_slice(&header_bytes);
        bytes.push(b'\n');
        current_line = current_line.saturating_add(1);

        let mut expected_lines = Vec::with_capacity(specs.len());
        for (blanks_before, participant_id, by, revoked_at) in &specs {
            for _ in 0..*blanks_before {
                bytes.push(b'\n');
                current_line = current_line.saturating_add(1);
            }
            let entry = JournalEntry::Revoked {
                participant_id: *participant_id,
                by: *by,
                revoked_at: *revoked_at,
            };
            let line_bytes = serialize_entry(&entry)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            bytes.extend_from_slice(&line_bytes);
            bytes.push(b'\n');
            current_line = current_line.saturating_add(1);
            expected_lines.push((current_line, *participant_id, *by, *revoked_at));
        }

        let request = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                ..ViewLimits::default()
            },
        };
        let closures = ClosureLog::new();
        let view = replay(bytes.as_slice(), &closures, &request, &AllowAll)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let total_expected = u64::try_from(expected_lines.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(view.world_actions.total, total_expected);
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.truncated, expected_lines.len() > max_entries);

        let keep_start = expected_lines.len().saturating_sub(max_entries);
        let retained_expected = &expected_lines[keep_start..];
        prop_assert_eq!(view.world_actions.entries.len(), retained_expected.len());

        for (entry, (exp_line, exp_pid, exp_by, exp_at)) in
            view.world_actions.entries.iter().zip(retained_expected.iter())
        {
            let expected_actor = exp_by.map_or(WorldActor::Admin, |participant_id| {
                WorldActor::Moderator { participant_id }
            });
            let expected_action = TransparencyAction::ParticipantRevoked {
                journal_line: *exp_line,
                participant_id: *exp_pid,
                by: expected_actor,
                at_ms: *exp_at,
            };
            prop_assert_eq!(&entry.action, &expected_action);
            let expected_hash = action_hash(&expected_action);
            prop_assert_eq!(entry.action_hash(), expected_hash.as_str());
            prop_assert_eq!(view.find(entry.action_hash()), Some(entry));
        }
    }

    #[test]
    fn prop_duplicate_created_header_rejected_with_exact_line(
        world_id in world_id_strategy(),
        prefix_revocations in prop::collection::vec((any::<bool>(), 1_u64..1_000), 0..=6),
    ) {
        let mut bytes = Vec::new();
        let mut line = 0_u64;

        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let header_bytes = serialize_entry(&header)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        bytes.extend_from_slice(&header_bytes);
        bytes.push(b'\n');
        line = line.saturating_add(1);

        for (with_blank, participant_id) in prefix_revocations {
            if with_blank {
                bytes.push(b'\n');
                line = line.saturating_add(1);
            }
            let revoked = JournalEntry::Revoked {
                participant_id,
                by: None,
                revoked_at: None,
            };
            let line_bytes = serialize_entry(&revoked)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            bytes.extend_from_slice(&line_bytes);
            bytes.push(b'\n');
            line = line.saturating_add(1);
        }

        // Append a second Created header and verify Malformed reports its exact line.
        bytes.extend_from_slice(&header_bytes);
        bytes.push(b'\n');
        let duplicate_line = line.saturating_add(1);

        let request = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let closures = ClosureLog::new();
        let result = replay(bytes.as_slice(), &closures, &request, &AllowAll);
        match result {
            Err(err @ TransparencyError::Malformed { line: reported }) => {
                prop_assert_eq!(reported, duplicate_line);
                prop_assert!(err.source().is_none());
                prop_assert!(err.to_string().contains(&duplicate_line.to_string()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Malformed {{ line: {duplicate_line} }}, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_exact_max_line_bytes_boundary_for_terminated_and_torn_lines(
        world_id in world_id_strategy(),
        participant_id in 1_u64..100_000,
        moderator_id in 1_u64..100_000,
        revoked_at in 1_000_u64..9_000_000_000,
        torn_extra in 1_usize..=24,
    ) {
        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        };
        let revoked = JournalEntry::Revoked {
            participant_id,
            by: Some(moderator_id),
            revoked_at: Some(revoked_at),
        };
        let header_bytes = serialize_entry(&header)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let revoked_bytes = serialize_entry(&revoked)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let header_line_len = header_bytes.len().saturating_add(1);
        let revoked_line_len = revoked_bytes.len().saturating_add(1);

        let mut terminated_journal = Vec::with_capacity(header_line_len + revoked_line_len);
        terminated_journal.extend_from_slice(&header_bytes);
        terminated_journal.push(b'\n');
        terminated_journal.extend_from_slice(&revoked_bytes);
        terminated_journal.push(b'\n');

        let closures = ClosureLog::new();
        let fit_limit = header_line_len.max(revoked_line_len);
        let fit_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 16,
                max_line_bytes: fit_limit,
            },
        };
        let fit_view = replay(terminated_journal.as_slice(), &closures, &fit_req, &AllowAll)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(fit_view.world_actions.total, 1);
        prop_assert!(!fit_view.journal_torn_tail);

        // One byte shorter than the longest line must fail with OversizedLine on that line.
        let tight_limit = fit_limit.saturating_sub(1);
        let tight_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 16,
                max_line_bytes: tight_limit,
            },
        };
        let expected_line = if header_line_len > tight_limit { 1_u64 } else { 2_u64 };
        match replay(terminated_journal.as_slice(), &closures, &tight_req, &AllowAll) {
            Err(TransparencyError::OversizedLine { line }) => {
                prop_assert_eq!(line, expected_line);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OversizedLine {{ line: {expected_line} }}, got {other:?}"
                )));
            }
        }

        // Unterminated torn tail: accepted at exact length, rejected at length - 1.
        let torn_len = header_line_len.saturating_add(torn_extra);
        let mut torn_journal = Vec::with_capacity(header_line_len + torn_len);
        torn_journal.extend_from_slice(&header_bytes);
        torn_journal.push(b'\n');
        torn_journal.extend(vec![b'x'; torn_len]);

        let torn_fit_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 16,
                max_line_bytes: torn_len,
            },
        };
        let torn_view = replay(torn_journal.as_slice(), &closures, &torn_fit_req, &AllowAll)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(torn_view.journal_torn_tail);
        prop_assert_eq!(torn_view.world_actions.total, 0);

        let torn_over_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 16,
                max_line_bytes: torn_len.saturating_sub(1),
            },
        };
        match replay(torn_journal.as_slice(), &closures, &torn_over_req, &AllowAll) {
            Err(TransparencyError::OversizedLine { line }) => prop_assert_eq!(line, 2_u64),
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OversizedLine {{ line: 2 }} for oversized torn tail, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_action_hash_domain_separation_and_optional_timestamp_sensitivity(
        journal_line in 1_u64..10_000,
        participant_id in 1_u64..10_000,
        sequence in 1_u64..10_000,
        at_ms in 0_u64..10_000_000,
        shared_id in "[a-z0-9_-]{1,24}",
        contested in "[0-9a-f]{64}",
        moderator in "[0-9a-f]{64}",
        decision in decision_strategy(),
    ) {
        prop_assert!(!ACTION_HASH_DOMAIN.is_empty());

        let without_ts = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Admin,
            at_ms: None,
        };
        let with_zero_ts = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Admin,
            at_ms: Some(0),
        };
        let hash_none = action_hash(&without_ts);
        let hash_zero = action_hash(&with_zero_ts);
        prop_assert!(is_lower_hex_64(&hash_none));
        prop_assert!(is_lower_hex_64(&hash_zero));
        prop_assert_ne!(hash_none, hash_zero);

        let report_closed = TransparencyAction::ReportClosed {
            sequence,
            report_id: shared_id.clone(),
            moderator: moderator.clone(),
            decision,
            at_ms,
        };
        let appeal_decided = TransparencyAction::AppealDecided {
            sequence,
            appeal_id: shared_id,
            contested,
            moderator,
            decision,
            at_ms,
        };
        let hash_report = action_hash(&report_closed);
        let hash_appeal = action_hash(&appeal_decided);
        prop_assert!(is_lower_hex_64(&hash_report));
        prop_assert!(is_lower_hex_64(&hash_appeal));
        prop_assert_ne!(&hash_report, &hash_appeal);
        prop_assert_eq!(&hash_report, &action_hash(&report_closed));
        prop_assert_eq!(&hash_appeal, &action_hash(&appeal_decided));
    }
}

#[test]
fn empty_and_blank_only_journals_return_missing_header_while_torn_first_line_flags_torn_tail()
-> Result<(), Box<dyn std::error::Error>> {
    let closures = ClosureLog::new();
    let request = ViewRequest {
        world_id: "w-boundary",
        reader: "owner",
        limits: ViewLimits::default(),
    };

    assert!(matches!(
        replay(b"".as_slice(), &closures, &request, &AllowAll),
        Err(TransparencyError::MissingHeader)
    ));
    assert!(matches!(
        replay(b"\n\n\n".as_slice(), &closures, &request, &AllowAll),
        Err(TransparencyError::MissingHeader)
    ));

    // An unterminated first line sets journal_torn_tail and returns an empty view.
    let torn_header = br#"{"kind":"created","world_id":"w-boundary""#;
    let view = replay(torn_header.as_slice(), &closures, &request, &AllowAll)?;
    assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
    assert_eq!(view.world_id, "w-boundary");
    assert!(view.journal_torn_tail);
    assert_eq!(view.world_actions.total, 0);
    assert!(view.world_actions.entries.is_empty());
    assert!(!view.world_actions.truncated);
    Ok(())
}

#[test]
fn max_entries_zero_counts_all_revocations_and_matches_replay_with_appeals()
-> Result<(), Box<dyn std::error::Error>> {
    let world_id = "w-zero-cap";
    let header = JournalEntry::Created {
        world_id: String::from(world_id),
        version: MAX_JOURNAL_VERSION,
    };
    let mut header_only = serialize_entry(&header)?;
    header_only.push(b'\n');

    let closures = ClosureLog::new();
    let request = ViewRequest {
        world_id,
        reader: "owner",
        limits: ViewLimits {
            max_entries: 0,
            ..ViewLimits::default()
        },
    };

    let empty_view = replay(header_only.as_slice(), &closures, &request, &AllowAll)?;
    assert_eq!(empty_view.world_actions.total, 0);
    assert!(empty_view.world_actions.entries.is_empty());
    assert!(!empty_view.world_actions.truncated);

    let mut with_revocations = header_only;
    for participant_id in 1_u64..=3 {
        let entry = JournalEntry::Revoked {
            participant_id,
            by: None,
            revoked_at: Some(participant_id.saturating_mul(100)),
        };
        with_revocations.extend_from_slice(&serialize_entry(&entry)?);
        with_revocations.push(b'\n');
    }

    let view_replay = replay(with_revocations.as_slice(), &closures, &request, &AllowAll)?;
    let view_with_appeals = replay_with_appeals(
        with_revocations.as_slice(),
        &closures,
        &AppealLog::new(),
        &request,
        &AllowAll,
    )?;
    assert_eq!(view_replay, view_with_appeals);
    assert_eq!(view_replay.world_actions.total, 3);
    assert!(view_replay.world_actions.entries.is_empty());
    assert!(view_replay.world_actions.truncated);
    assert_eq!(view_replay.entries().count(), 0);
    Ok(())
}
