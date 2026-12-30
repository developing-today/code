//! Property-based tests for `id_worlds::safety_transparency` action hashing,
//! read-authority gating, journal header/version validation, view limits, and
//! torn-tail / oversized-line detection (`src/safety_transparency.rs`, Refs #20785).

use std::io::Cursor;

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct AllowList {
    allowed: String,
}

impl ReadAuthority for AllowList {
    fn may_read(&self, reader: &str) -> bool {
        reader == self.allowed
    }
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,24}".prop_map(String::from)
}

fn encode_journal_lines(entries: &[JournalEntry]) -> Result<String, TestCaseError> {
    let mut out = String::new();
    for entry in entries {
        let line = match serde_json::to_string(entry) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn action_hash_is_deterministic_64_hex_and_distinguishes_actors(
        journal_line in 1u64..10_000,
        participant_id in 1u64..10_000,
        mod_id in 1u64..10_000,
        at_ms in prop::option::of(any::<u64>()),
    ) {
        prop_assert!(!ACTION_HASH_DOMAIN.is_empty());
        prop_assert_eq!(TRANSPARENCY_SCHEMA_VERSION, 1);

        let admin_action = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Admin,
            at_ms,
        };
        let mod_action = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id,
            by: WorldActor::Moderator { participant_id: mod_id },
            at_ms,
        };

        let h1 = action_hash(&admin_action);
        let h2 = action_hash(&admin_action);
        let h_mod = action_hash(&mod_action);

        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_ne!(h1, h_mod);
    }

    #[test]
    fn replay_rejects_unauthorized_wrong_world_and_unsupported_version(
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        bad_version in (MAX_JOURNAL_VERSION.saturating_add(1))..(MAX_JOURNAL_VERSION.saturating_add(100)),
    ) {
        prop_assume!(world_a != world_b);
        let auth = AllowList { allowed: "owner".to_owned() };
        let closures = ClosureLog::new();

        let header_ok = encode_journal_lines(&[JournalEntry::Created {
            world_id: world_a.clone(),
            version: 1,
        }])?;

        // Unauthorized reader -> NotAuthorized.
        let unauth_req = ViewRequest {
            world_id: &world_a,
            reader: "stranger",
            limits: ViewLimits::default(),
        };
        prop_assert!(matches!(
            replay(Cursor::new(header_ok.as_bytes()), &closures, &unauth_req, &auth),
            Err(TransparencyError::NotAuthorized)
        ), "expected the asserted error variant");;

        // Empty journal -> MissingHeader.
        let auth_req = ViewRequest {
            world_id: &world_a,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        prop_assert!(matches!(
            replay(Cursor::new(b""), &closures, &auth_req, &auth),
            Err(TransparencyError::MissingHeader)
        ), "expected the asserted error variant");;

        // Header belonging to a different world -> WrongWorld.
        let wrong_world_req = ViewRequest {
            world_id: &world_b,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        prop_assert!(matches!(
            replay(Cursor::new(header_ok.as_bytes()), &closures, &wrong_world_req, &auth),
            Err(TransparencyError::WrongWorld { found }) if found == world_a
        ), "expected the asserted error variant");;

        // Unsupported header version -> UnsupportedJournalVersion.
        let bad_ver_journal = encode_journal_lines(&[JournalEntry::Created {
            world_id: world_a.clone(),
            version: bad_version,
        }])?;
        prop_assert!(matches!(
            replay(Cursor::new(bad_ver_journal.as_bytes()), &closures, &auth_req, &auth),
            Err(TransparencyError::UnsupportedJournalVersion { version }) if version == bad_version
        ), "expected the asserted error variant");;
    }

    #[test]
    fn replay_respects_view_limits_and_preserves_newest_revocations(
        world_id in arb_world_id(),
        revocations in prop::collection::vec((1u64..500, prop::option::of(1u64..500)), 0..10),
        max_entries in 0usize..6,
    ) {
        let auth = AllowList { allowed: "owner".to_owned() };
        let closures = ClosureLog::new();

        let mut entries = Vec::with_capacity(revocations.len().saturating_add(1));
        entries.push(JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        });
        for (idx, (pid, by)) in revocations.iter().copied().enumerate() {
            entries.push(JournalEntry::Revoked {
                participant_id: pid,
                by,
                revoked_at: Some(1_000u64.saturating_add(u64::try_from(idx).unwrap_or(0))),
            });
        }
        let text = encode_journal_lines(&entries)?;

        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };
        let view_a = match replay(Cursor::new(text.as_bytes()), &closures, &req, &auth) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("replay failed: {err}"))),
        };
        let view_b = match replay(Cursor::new(text.as_bytes()), &closures, &req, &auth) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("second replay failed: {err}"))),
        };

        // Determinism: identical inputs produce identical views.
        prop_assert_eq!(&view_a, &view_b);
        prop_assert_eq!(view_a.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(&view_a.world_id, &world_id);
        prop_assert!(!view_a.journal_torn_tail);

        let total = u64::try_from(revocations.len()).unwrap_or(0);
        prop_assert_eq!(view_a.world_actions.total, total);
        prop_assert_eq!(view_a.world_actions.entries.len(), revocations.len().min(max_entries));
        prop_assert_eq!(view_a.world_actions.truncated, revocations.len() > max_entries);

        // Every returned entry is findable by its own action_hash.
        for entry in view_a.entries() {
            prop_assert_eq!(view_a.find(entry.action_hash()), Some(entry));
        }
    }

    #[test]
    fn replay_marks_torn_tail_and_rejects_oversized_or_malformed_lines(
        world_id in arb_world_id(),
        tail_garbage in "[a-z0-9]{1,24}",
    ) {
        let auth = AllowList { allowed: "owner".to_owned() };
        let closures = ClosureLog::new();

        let header = encode_journal_lines(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: 1,
        }])?;

        // Unterminated trailing line sets journal_torn_tail without failing replay.
        let torn = format!("{header}{tail_garbage}");
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let view = match replay(Cursor::new(torn.as_bytes()), &closures, &req, &auth) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("torn replay failed: {err}"))),
        };
        prop_assert!(view.journal_torn_tail);

        // Terminated non-JSON line fails with Malformed at line 2.
        let malformed = format!("{header}not-json\n");
        prop_assert!(matches!(
            replay(Cursor::new(malformed.as_bytes()), &closures, &req, &auth),
            Err(TransparencyError::Malformed { line: 2 })
        ), "expected the asserted error variant");;

        // Tiny max_line_bytes rejects line 1 as OversizedLine.
        let tiny_req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes: 8,
            },
        };
        prop_assert!(matches!(
            replay(Cursor::new(header.as_bytes()), &closures, &tiny_req, &auth),
            Err(TransparencyError::OversizedLine { line: 1 })
        ), "expected the asserted error variant");;
    }
}
