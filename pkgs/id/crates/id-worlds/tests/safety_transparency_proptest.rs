//! Property-based tests for `id_worlds::safety_transparency`.
//!
//! Covers `action_hash` determinism and distinctness, `ReadAuthority`
//! enforcement, replay determinism and `ViewLimits::max_entries` sliding-window
//! invariants, header/version validation, and torn-tail vs. oversized-line
//! handling.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::safety_appeal::AppealLog;
use id_worlds::safety_review_queue::{ClosureDecision, ClosureLog};
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction, TransparencyError, ViewLimits,
    ViewRequest, WorldActor, action_hash, replay, replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct StaticAuth(bool);

impl ReadAuthority for StaticAuth {
    fn may_read(&self, _reader: &str) -> bool {
        self.0
    }
}

fn encode_journal(entries: &[JournalEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in entries {
        out.extend(serde_json::to_vec(entry).unwrap());
        out.push(b'\n');
    }
    out
}

fn header(world_id: &str) -> JournalEntry {
    JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    }
}

proptest! {
    #[test]
    fn action_hash_is_deterministic_64_hex_and_distinguishes_fields(
        line1 in 1u64..10_000,
        pid1 in 1u64..10_000,
        pid2 in 1u64..10_000,
        mod_id in prop::option::of(1u64..10_000),
        at_ms in prop::option::of(1u64..1_000_000_000),
    ) {
        let actor = mod_id.map_or(WorldActor::Admin, |participant_id| {
            WorldActor::Moderator { participant_id }
        });
        let a1 = TransparencyAction::ParticipantRevoked {
            journal_line: line1,
            participant_id: pid1,
            by: actor,
            at_ms,
        };
        let h1 = action_hash(&a1);
        let h1_again = action_hash(&a1);
        prop_assert_eq!(&h1, &h1_again);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let a2 = TransparencyAction::ParticipantRevoked {
            journal_line: line1,
            participant_id: pid2,
            by: actor,
            at_ms,
        };
        let h2 = action_hash(&a2);
        if pid1 != pid2 {
            prop_assert_ne!(&h1, &h2);
        } else {
            prop_assert_eq!(&h1, &h2);
        }

        // Different variant produces distinct hash
        let a3 = TransparencyAction::ReportClosed {
            sequence: line1,
            report_id: format!("rep-{pid1}"),
            moderator: "00".repeat(32),
            decision: ClosureDecision::Actioned,
            at_ms: at_ms.unwrap_or(0),
        };
        prop_assert_ne!(h1, action_hash(&a3));
    }

    #[test]
    fn unauthorized_reader_always_refused_before_parsing(
        raw in prop::collection::vec(any::<u8>(), 0..128),
        world_id in "[a-z0-9-]{1,12}",
        reader in "[a-z0-9-]{1,12}",
    ) {
        let req = ViewRequest {
            world_id: &world_id,
            reader: &reader,
            limits: ViewLimits::default(),
        };
        let err = replay(raw.as_slice(), &ClosureLog::new(), &req, &StaticAuth(false)).unwrap_err();
        prop_assert!(matches!(err, TransparencyError::NotAuthorized));
    }

    #[test]
    fn replay_window_determinism_counts_and_find_roundtrip(
        world_id in "[a-z][a-z0-9-]{1,10}",
        revocations in prop::collection::vec(
            (1u64..100_000, prop::option::of(1u64..1000), prop::option::of(1u64..1_000_000)),
            0..32
        ),
        max_entries in 0usize..=20,
    ) {
        let mut entries = Vec::with_capacity(1 + revocations.len());
        entries.push(header(&world_id));
        for &(participant_id, by, revoked_at) in &revocations {
            entries.push(JournalEntry::Revoked {
                participant_id,
                by,
                revoked_at,
            });
        }
        let bytes = encode_journal(&entries);
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };
        let closures = ClosureLog::new();
        let appeals = AppealLog::new();
        let view1 = replay_with_appeals(bytes.as_slice(), &closures, &appeals, &req, &StaticAuth(true))
            .unwrap();
        let view2 = replay(bytes.as_slice(), &closures, &req, &StaticAuth(true)).unwrap();

        prop_assert_eq!(&view1, &view2);
        prop_assert_eq!(view1.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(&view1.world_id, &world_id);
        prop_assert!(!view1.journal_torn_tail);

        let n = revocations.len();
        prop_assert_eq!(view1.world_actions.total, n as u64);
        prop_assert_eq!(view1.world_actions.entries.len(), n.min(max_entries));
        prop_assert_eq!(view1.world_actions.truncated, n > max_entries);

        // Kept entries must be the newest `min(n, max_entries)` in journal order.
        let start = n.saturating_sub(max_entries);
        for (offset, entry) in view1.world_actions.entries.iter().enumerate() {
            let idx = start + offset;
            let (pid, by, at_ms) = revocations[idx];
            let expected_line = (idx as u64) + 2;
            let expected_actor = by.map_or(WorldActor::Admin, |participant_id| {
                WorldActor::Moderator { participant_id }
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
            prop_assert_eq!(view1.find(entry.action_hash()), Some(entry));
        }
        prop_assert_eq!(view1.find("nonexistent-hash"), None);
    }

    #[test]
    fn header_validation_rejects_wrong_world_and_bad_versions(
        expected_world in "[a-z]{3,8}",
        actual_world in "[a-z]{3,8}",
        extra_version in 1u32..100,
    ) {
        let req = ViewRequest {
            world_id: &expected_world,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let closures = ClosureLog::new();

        // Empty journal -> MissingHeader
        prop_assert!(matches!(
            replay(&[][..], &closures, &req, &StaticAuth(true)),
            Err(TransparencyError::MissingHeader)
        ));

        // Wrong world -> WrongWorld
        if expected_world != actual_world {
            let bytes = encode_journal(&[header(&actual_world)]);
            let err = replay(bytes.as_slice(), &closures, &req, &StaticAuth(true)).unwrap_err();
            prop_assert!(matches!(err, TransparencyError::WrongWorld { found } if found == actual_world), "expected TransparencyError::WrongWorld");
        }

        // Version 0 -> UnsupportedJournalVersion
        let v0 = encode_journal(&[JournalEntry::Created {
            world_id: expected_world.clone(),
            version: 0,
        }]);
        prop_assert!(matches!(
            replay(v0.as_slice(), &closures, &req, &StaticAuth(true)),
            Err(TransparencyError::UnsupportedJournalVersion { version: 0 })
        ), "expected the asserted condition to hold");

        // Version > MAX_JOURNAL_VERSION -> UnsupportedJournalVersion
        let future_ver = MAX_JOURNAL_VERSION.saturating_add(extra_version);
        let vf = encode_journal(&[JournalEntry::Created {
            world_id: expected_world.clone(),
            version: future_ver,
        }]);
        prop_assert!(matches!(
            replay(vf.as_slice(), &closures, &req, &StaticAuth(true)),
            Err(TransparencyError::UnsupportedJournalVersion { version }) if version == future_ver
        ), "expected the asserted condition to hold");

        // Duplicate header on line 2 -> Malformed { line: 2 }
        let dup = encode_journal(&[header(&expected_world), header(&expected_world)]);
        prop_assert!(matches!(
            replay(dup.as_slice(), &closures, &req, &StaticAuth(true)),
            Err(TransparencyError::Malformed { line: 2 })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn torn_tail_preserved_and_oversized_line_rejected(
        pid in 1u64..10_000,
        tail in "[a-z0-9{:, \"]{1,32}",
    ) {
        let world_id = "test-world";
        let mut bytes = encode_journal(&[
            header(world_id),
            JournalEntry::Revoked {
                participant_id: pid,
                by: None,
                revoked_at: Some(42),
            },
        ]);
        bytes.extend_from_slice(tail.as_bytes()); // no trailing newline -> torn tail

        let req = ViewRequest {
            world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes: 4096,
            },
        };
        let view = replay(bytes.as_slice(), &ClosureLog::new(), &req, &StaticAuth(true)).unwrap();
        prop_assert!(view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, 1);

        // Now force max_line_bytes smaller than header line -> OversizedLine { line: 1 }
        let tight_req = ViewRequest {
            world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes: 8,
            },
        };
        prop_assert!(matches!(
            replay(bytes.as_slice(), &ClosureLog::new(), &tight_req, &StaticAuth(true)),
            Err(TransparencyError::OversizedLine { line: 1 })
        ), "expected the asserted condition to hold");
    }
}
