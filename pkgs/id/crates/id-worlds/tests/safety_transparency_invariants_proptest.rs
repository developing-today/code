//! Property-based invariants for `id_worlds::safety_transparency`.
//!
//! Additive integration suite covering deterministic `action_hash` stability,
//! `ReadAuthority` denial, `ViewLimits` truncation bounds, and journal
//! validation errors without modifying production code.
//!
//! Refs #20785

use std::io::Cursor;

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ACTION_HASH_DOMAIN, ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction,
    TransparencyError, ViewLimits, ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct AllowOnly(&'static str);

impl ReadAuthority for AllowOnly {
    fn may_read(&self, reader: &str) -> bool {
        reader == self.0
    }
}

fn header_bytes(world_id: &str, version: u32) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = serde_json::to_vec(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    })?;
    out.push(b'\n');
    Ok(out)
}

fn revoked_line(
    participant_id: u64,
    by: Option<u64>,
    at: Option<u64>,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = serde_json::to_vec(&JournalEntry::Revoked {
        participant_id,
        by,
        revoked_at: at,
    })?;
    out.push(b'\n');
    Ok(out)
}

proptest! {
    #[test]
    fn action_hash_is_deterministic_64_hex_and_distinguishes_actor(
        journal_line in 1_u64..10_000,
        participant_id in 1_u64..10_000,
        mod_id in 1_u64..10_000,
        at_ms in proptest::option::of(0_u64..10_000_000),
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
            by: WorldActor::Moderator { participant_id: mod_id },
            at_ms,
        };
        let h1 = action_hash(&admin_action);
        let h2 = action_hash(&admin_action);
        let h3 = action_hash(&mod_action);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_ne!(h1, h3);
        prop_assert!(!ACTION_HASH_DOMAIN.is_empty());
    }

    #[test]
    fn unauthorized_reader_always_refused(
        world_id in "[a-z0-9_-]{1,16}",
        reader in "[a-z0-9_-]{1,16}",
    ) {
        prop_assume!(reader != "owner");
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: &reader,
            limits: ViewLimits::default(),
        };
        let result = replay(Cursor::new(Vec::<u8>::new()), &closures, &req, &AllowOnly("owner"));
        prop_assert!(matches!(result, Err(TransparencyError::NotAuthorized)));
    }

    #[test]
    fn view_limits_bound_entries_and_preserve_total_count(
        count in 0_usize..24,
        max_entries in 0_usize..12,
        world_id in "[a-z0-9_-]{1,12}",
    ) {
        let mut bytes = match header_bytes(&world_id, MAX_JOURNAL_VERSION) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "header serialization failed: {err}");
                return Ok(());
            }
        };
        for idx in 0..count {
            let pid = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
            let line = match revoked_line(pid, None, Some(pid.saturating_mul(10))) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "revoked serialization failed: {err}");
                    return Ok(());
                }
            };
            bytes.extend(line);
        }
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };
        let view = match replay(Cursor::new(bytes), &closures, &req, &AllowOnly("owner")) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "replay failed: {err}");
                return Ok(());
            }
        };
        let expected_total = u64::try_from(count).unwrap_or(u64::MAX);
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(&view.world_id, &world_id);
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, expected_total);
        prop_assert_eq!(view.world_actions.entries.len(), count.min(max_entries));
        let expect_truncated = count > max_entries || (max_entries == 0 && count > 0);
        prop_assert_eq!(view.world_actions.truncated, expect_truncated);
        for entry in view.entries() {
            prop_assert!(view.find(entry.action_hash()).is_some());
        }
    }

    #[test]
    fn wrong_world_header_is_rejected(
        expected_world in "[a-z]{2,10}",
        actual_world in "[a-z]{2,10}",
    ) {
        prop_assume!(expected_world != actual_world);
        let bytes = match header_bytes(&actual_world, MAX_JOURNAL_VERSION) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "header serialization failed: {err}");
                return Ok(());
            }
        };
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &expected_world,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let result = replay(Cursor::new(bytes), &closures, &req, &AllowOnly("owner"));
        prop_assert!(matches!(result, Err(TransparencyError::WrongWorld { found }) if found == actual_world), "assertion failed");
    }

    #[test]
    fn unsupported_journal_version_is_rejected(
        extra in 1_u32..100,
    ) {
        let bad_version = MAX_JOURNAL_VERSION.saturating_add(extra);
        let bytes = match header_bytes("world-a", bad_version) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "header serialization failed: {err}");
                return Ok(());
            }
        };
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: "world-a",
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let result = replay(Cursor::new(bytes), &closures, &req, &AllowOnly("owner"));
        prop_assert!(matches!(result, Err(TransparencyError::UnsupportedJournalVersion { version }) if version == bad_version), "assertion failed");
    }
}
