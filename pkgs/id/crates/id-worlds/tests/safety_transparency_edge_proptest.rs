//! Property-based edge-case tests for [`id_worlds::safety_transparency`].
//!
//! Exercises `action_hash` determinism and domain separation, `ReadAuthority`
//! gating before journal parsing, journal header/version/oversized/malformed
//! error classification, `WorldActor` Admin vs. Moderator mapping, `ViewLimits`
//! sliding-window truncation (including `max_entries == 0`), torn-tail handling,
//! and `TransparencyView::{entries, find}`.

use id_worlds::safety_review_queue::{ClosureDecision, ClosureLog};
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct AllowOnly(String);

impl ReadAuthority for AllowOnly {
    fn may_read(&self, reader: &str) -> bool {
        self.0 == reader
    }
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry)
            .map_err(|err| TestCaseError::fail(format!("encode JournalEntry failed: {err}")))?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn action_hash_is_deterministic_64_hex_and_sensitive_to_fields(
        line1 in 1u64..=10_000,
        line2 in 1u64..=10_000,
        pid in 1u64..=10_000,
        mod_id in prop::option::of(1u64..=10_000),
        at_ms in prop::option::of(any::<u64>()),
    ) {
        prop_assert_eq!(ACTION_HASH_DOMAIN, b"developing-today/id-safety-action/v1\0");
        let by = mod_id.map_or(WorldActor::Admin, |participant_id| WorldActor::Moderator {
            participant_id,
        });
        let a1 = TransparencyAction::ParticipantRevoked {
            journal_line: line1,
            participant_id: pid,
            by,
            at_ms,
        };
        let a2 = TransparencyAction::ParticipantRevoked {
            journal_line: line2,
            participant_id: pid,
            by,
            at_ms,
        };

        let h1 = action_hash(&a1);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        let h1_again = action_hash(&a1);
        prop_assert_eq!(h1.as_str(), h1_again.as_str());

        if line1 != line2 {
            prop_assert_ne!(&h1, &action_hash(&a2));
        }

        let rc = TransparencyAction::ReportClosed {
            sequence: 1,
            report_id: "r1".to_owned(),
            moderator: "0".repeat(64),
            decision: ClosureDecision::Actioned,
            at_ms: 100,
        };
        prop_assert_ne!(&h1, &action_hash(&rc));
    }

    #[test]
    fn unauthorized_reader_is_refused_before_inspecting_journal(
        allowed in "[a-z]{3,12}",
        caller in "[a-z]{3,12}",
        garbage in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assume!(allowed != caller);
        let auth = AllowOnly(allowed);
        let req = ViewRequest {
            world_id: "w1",
            reader: &caller,
            limits: ViewLimits::default(),
        };
        let res = replay(garbage.as_slice(), &ClosureLog::new(), &req, &auth);
        prop_assert!(matches!(res, Err(TransparencyError::NotAuthorized)));
    }

    #[test]
    fn journal_validation_rejects_missing_wrong_unsupported_duplicate_and_oversized(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        other_world in "[a-z][a-z0-9_-]{1,16}",
        bad_version in prop_oneof![Just(0u32), (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 10)],
    ) {
        prop_assume!(world_id != other_world);
        let auth = AllowOnly("owner".to_owned());
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits::default(),
        };

        // Empty journal -> MissingHeader.
        prop_assert!(matches!(
            replay(&b""[..], &closures, &req, &auth),
            Err(TransparencyError::MissingHeader)
        ));

        // Wrong world -> WrongWorld.
        let wrong = encode_journal(&[JournalEntry::Created {
            world_id: other_world.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        let matches_check_1 = matches!(
            replay(wrong.as_slice(), &closures, &req, &auth),
            Err(TransparencyError::WrongWorld { ref found }) if found == &other_world
        );
        prop_assert!(matches_check_1);

        // Unsupported version -> UnsupportedJournalVersion.
        let unsup = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: bad_version,
        }])?;
        let matches_check_2 = matches!(
            replay(unsup.as_slice(), &closures, &req, &auth),
            Err(TransparencyError::UnsupportedJournalVersion { version }) if version == bad_version
        );
        prop_assert!(matches_check_2);

        // Duplicate Created header -> Malformed at line 2.
        let dup = encode_journal(&[
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        ])?;
        let matches_check_3 = matches!(
            replay(dup.as_slice(), &closures, &req, &auth),
            Err(TransparencyError::Malformed { line: 2 })
        );
        prop_assert!(matches_check_3);

        // Oversized line -> OversizedLine at line 1.
        let tiny_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes: 8,
            },
        };
        let valid = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        let matches_check_4 = matches!(
            replay(valid.as_slice(), &closures, &tiny_req, &auth),
            Err(TransparencyError::OversizedLine { line: 1 })
        );
        prop_assert!(matches_check_4);
    }

    #[test]
    fn sliding_window_keeps_newest_revocations_and_find_matches_entries(
        world_id in "[a-z][a-z0-9_-]{1,12}",
        revocations in proptest::collection::vec(
            (1u64..=1000, prop::option::of(1u64..=100), prop::option::of(0u64..=10_000)),
            1..=12,
        ),
        max_entries in 0usize..=14,
    ) {
        let mut entries = vec![JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }];
        for &(pid, by, revoked_at) in &revocations {
            entries.push(JournalEntry::Revoked {
                participant_id: pid,
                by,
                revoked_at,
            });
        }
        let bytes = encode_journal(&entries)?;
        let auth = AllowOnly("owner".to_owned());
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 1024 * 1024,
            },
        };

        let view = replay(bytes.as_slice(), &ClosureLog::new(), &req, &auth)
            .map_err(|err| TestCaseError::fail(format!("replay failed: {err}")))?;

        let total_expected = u64::try_from(revocations.len()).unwrap_or(0);
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_id.as_str(), world_id.as_str());
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, total_expected);
        prop_assert_eq!(view.world_actions.truncated, revocations.len() > max_entries);
        prop_assert_eq!(view.world_actions.entries.len(), revocations.len().min(max_entries));

        // Retained entries are the newest `max_entries`, oldest-first.
        let kept_start = revocations.len().saturating_sub(max_entries);
        for (offset, entry) in view.world_actions.entries.iter().enumerate() {
            let orig_idx = kept_start + offset;
            let (pid, by, revoked_at) = revocations[orig_idx];
            let expected_actor = by.map_or(WorldActor::Admin, |participant_id| {
                WorldActor::Moderator { participant_id }
            });
            let expected_action = TransparencyAction::ParticipantRevoked {
                journal_line: u64::try_from(orig_idx + 2).unwrap_or(2),
                participant_id: pid,
                by: expected_actor,
                at_ms: revoked_at,
            };
            prop_assert_eq!(&entry.action, &expected_action);
            let expected_hash = action_hash(&expected_action);
            prop_assert_eq!(entry.action_hash(), expected_hash.as_str());
            prop_assert_eq!(view.find(entry.action_hash()), Some(entry));
        }
        prop_assert!(view.find("nonexistent-hash").is_none());
    }

    #[test]
    fn torn_tail_after_header_sets_flag_and_preserves_prior_actions(
        world_id in "[a-z][a-z0-9_-]{1,12}",
        pid in 1u64..=500,
        tail in "[a-z0-9{}\": ]{1,24}",
    ) {
        let mut bytes = encode_journal(&[
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id: pid,
                by: None,
                revoked_at: Some(1234),
            },
        ])?;
        bytes.extend_from_slice(tail.as_bytes());

        let auth = AllowOnly("owner".to_owned());
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let view = replay(bytes.as_slice(), &ClosureLog::new(), &req, &auth)
            .map_err(|err| TestCaseError::fail(format!("replay failed: {err}")))?;

        prop_assert!(view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, 1);
        prop_assert_eq!(view.entries().count(), 1);
    }
}
