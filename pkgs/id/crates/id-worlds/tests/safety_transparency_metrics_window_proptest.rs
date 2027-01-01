//! Property-based tests for `id_worlds::safety_transparency`:
//! `action_hash` determinism and sensitivity, `ReadAuthority` fail-closed
//! gating, `ViewLimits` sliding-window truncation and total preservation,
//! and distinct journal error classification (`Refs #20785`).

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct SingleReader(&'static str);

impl ReadAuthority for SingleReader {
    fn may_read(&self, reader: &str) -> bool {
        reader == self.0
    }
}

const OWNER_ONLY: SingleReader = SingleReader("owner");

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    for entry in entries {
        let Ok(line) = serde_json::to_vec(entry) else {
            return Err(TestCaseError::fail("failed to serialize JournalEntry"));
        };
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

#[test]
fn transparency_constants_and_defaults_match_contract() {
    assert_eq!(
        ACTION_HASH_DOMAIN,
        b"developing-today/id-safety-action/v1\0"
    );
    assert_eq!(TRANSPARENCY_SCHEMA_VERSION, 1);
    let defaults = ViewLimits::default();
    assert_eq!(defaults.max_entries, 200);
    assert_eq!(defaults.max_line_bytes, 1024 * 1024);
}

proptest! {
    #[test]
    fn action_hash_is_deterministic_64_hex_and_sensitive_to_actor(
        journal_line in 2_u64..10_000_u64,
        participant_id in 1_u64..10_000_u64,
        moderator_id in 1_u64..10_000_u64,
        at_ms in proptest::option::of(1_u64..1_000_000_u64),
    ) {
        let admin_action = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Admin,
            at_ms,
        };
        let mod_action = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Moderator {
                participant_id: moderator_id,
            },
            at_ms,
        };

        let h1 = action_hash(&admin_action);
        let h2 = action_hash(&admin_action);
        let h_mod = action_hash(&mod_action);

        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_ne!(h1, h_mod);
    }

    #[test]
    fn replay_enforces_window_limits_and_preserves_newest_entries(
        world_id in world_id_strategy(),
        revocations in proptest::collection::vec(
            (1_u64..5_000_u64, proptest::option::of(1_u64..500_u64), proptest::option::of(1_u64..1_000_000_u64)),
            0..24,
        ),
        max_entries in 0_usize..20_usize,
    ) {
        let mut entries = Vec::with_capacity(revocations.len().saturating_add(1));
        entries.push(JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        });
        for &(participant_id, by, revoked_at) in &revocations {
            entries.push(JournalEntry::Revoked {
                participant_id,
                by,
                revoked_at,
            });
        }
        let bytes = encode_journal(&entries)?;
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 1024 * 1024,
            },
        };

        let Ok(view) = replay(bytes.as_slice(), &closures, &req, &OWNER_ONLY) else {
            return Err(TestCaseError::fail("replay of valid journal failed"));
        };

        let total_expected = u64::try_from(revocations.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_id.as_str(), world_id.as_str());
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, total_expected);
        prop_assert_eq!(
            view.world_actions.entries.len(),
            revocations.len().min(max_entries)
        );
        prop_assert_eq!(
            view.world_actions.truncated,
            revocations.len() > max_entries
        );

        // Kept entries must correspond to the newest tail in original journal order.
        let skip = revocations.len().saturating_sub(max_entries);
        for (offset, entry) in view.world_actions.entries.iter().enumerate() {
            let expected_idx = skip.saturating_add(offset);
            let expected_line = u64::try_from(expected_idx)
                .unwrap_or(u64::MAX)
                .saturating_add(2);
            if let Some(&(pid, by, at_ms)) = revocations.get(expected_idx) {
                let expected_actor = by.map_or(WorldActor::Admin, |m| WorldActor::Moderator {
                    participant_id: m,
                });
                prop_assert_eq!(
                    &entry.action,
                    &TransparencyAction::ParticipantRevoked {
                        journal_line: expected_line,
                        participant_id: pid,
                        by: expected_actor,
                        at_ms,
                    }
                );
            }
            prop_assert_eq!(view.find(entry.action_hash()), Some(entry));
        }
    }

    #[test]
    fn unauthorized_reader_always_refused_before_reading_journal(
        world_id in world_id_strategy(),
        bad_reader in "[a-z]{3,12}",
        garbage in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(bad_reader != "owner");
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: &bad_reader,
            limits: ViewLimits::default(),
        };
        let res = replay(garbage.as_slice(), &closures, &req, &OWNER_ONLY);
        prop_assert!(matches!(res, Err(TransparencyError::NotAuthorized)));
        if let Err(err) = res {
            prop_assert!(err.to_string().contains("not authorized"));
        }
    }

    #[test]
    fn journal_errors_and_torn_tail_are_distinguished(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        pid in 1_u64..10_000_u64,
        bad_version in prop_oneof![Just(0_u32), (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 100)],
    ) {
        prop_assume!(world_a != world_b);
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_a,
            reader: "owner",
            limits: ViewLimits::default(),
        };

        // Empty journal -> MissingHeader
        prop_assert!(matches!(
            replay(&[][..], &closures, &req, &OWNER_ONLY),
            Err(TransparencyError::MissingHeader)
        ));

        // Wrong world -> WrongWorld { found: world_b }
        let wrong_world_bytes = encode_journal(&[JournalEntry::Created {
            world_id: world_b.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        prop_assert!(matches!(
            replay(wrong_world_bytes.as_slice(), &closures, &req, &OWNER_ONLY),
            Err(TransparencyError::WrongWorld { ref found }) if found == &world_b
        ), "expected the asserted condition to hold");

        // Unsupported version -> UnsupportedJournalVersion
        let bad_ver_bytes = encode_journal(&[JournalEntry::Created {
            world_id: world_a.clone(),
            version: bad_version,
        }])?;
        prop_assert!(matches!(
            replay(bad_ver_bytes.as_slice(), &closures, &req, &OWNER_ONLY),
            Err(TransparencyError::UnsupportedJournalVersion { version }) if version == bad_version
        ), "expected the asserted condition to hold");

        // Duplicate header on line 2 -> Malformed { line: 2 }
        let dup_header = encode_journal(&[
            JournalEntry::Created {
                world_id: world_a.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Created {
                world_id: world_a.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        ])?;
        prop_assert!(matches!(
            replay(dup_header.as_slice(), &closures, &req, &OWNER_ONLY),
            Err(TransparencyError::Malformed { line: 2 })
        ), "expected the asserted condition to hold");

        // Oversized line -> OversizedLine { line: 1 }
        let tiny_req = ViewRequest {
            world_id: &world_a,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes: 8,
            },
        };
        prop_assert!(matches!(
            replay(dup_header.as_slice(), &closures, &tiny_req, &OWNER_ONLY),
            Err(TransparencyError::OversizedLine { line: 1 })
        ), "expected the asserted condition to hold");

        // Torn trailing line preserves preceding entries and flags journal_torn_tail
        let mut torn = encode_journal(&[
            JournalEntry::Created {
                world_id: world_a.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id: pid,
                by: None,
                revoked_at: Some(42),
            },
        ])?;
        torn.extend_from_slice(b"{\"partial_torn_json\":");
        let Ok(view) = replay(torn.as_slice(), &closures, &req, &OWNER_ONLY) else {
            return Err(TestCaseError::fail("torn-tail replay should succeed with flag"));
        };
        prop_assert!(view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, 1);
        prop_assert_eq!(view.world_actions.entries.len(), 1);
    }
}
