//! Property-based audit tests for `id_worlds::safety_transparency`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/safety_transparency.rs`.
//! Run: `gemini-id-worlds-audit-20261227-184830` (Refs #20785).

use std::io::Cursor;

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction, TransparencyError, ViewLimits,
    ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::{JOURNAL_VERSION, JournalEntry};
use proptest::prelude::*;

struct ExactReader(String);

impl ReadAuthority for ExactReader {
    fn may_read(&self, reader: &str) -> bool {
        self.0 == reader
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,16}"
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_string(entry)
            .map_err(|err| TestCaseError::fail(format!("journal encode failed: {err}")))?;
        out.extend_from_slice(line.as_bytes());
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_action_hash_is_deterministic_64_hex_and_sensitive_to_fields(
        journal_line in 1u64..10_000u64,
        participant_a in 1u64..10_000u64,
        participant_b in 1u64..10_000u64,
        mod_id in 1u64..10_000u64,
        at_ms in prop::option::of(1u64..1_000_000u64),
    ) {
        let a = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id: participant_a,
            by: WorldActor::Moderator { participant_id: mod_id },
            at_ms,
        };
        let h1 = action_hash(&a);
        let h2 = action_hash(&a);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        if participant_a != participant_b {
            let b = TransparencyAction::ParticipantRevoked {
                journal_line,
                participant_id: participant_b,
                by: WorldActor::Moderator { participant_id: mod_id },
                at_ms,
            };
            prop_assert_ne!(&h1, &action_hash(&b));
        }

        // Admin vs Moderator actor yields distinct action hash.
        let as_admin = TransparencyAction::ParticipantRevoked {
            journal_line,
            participant_id: participant_a,
            by: WorldActor::Admin,
            at_ms,
        };
        prop_assert_ne!(&h1, &action_hash(&as_admin));
    }

    #[test]
    fn prop_replay_enforces_read_authority_header_world_match_and_torn_tail(
        world_id in ident_strategy(),
        other_world in ident_strategy(),
        owner in ident_strategy(),
        outsider in ident_strategy(),
    ) {
        prop_assume!(world_id != other_world);
        prop_assume!(owner != outsider);

        let closures = ClosureLog::new();
        let authority = ExactReader(owner.clone());
        let header_only = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: JOURNAL_VERSION,
        }])?;

        // Unauthorized reader fails closed with NotAuthorized.
        let denied_req = ViewRequest {
            world_id: &world_id,
            reader: &outsider,
            limits: ViewLimits::default(),
        };
        let denied = replay(Cursor::new(&header_only), &closures, &denied_req, &authority);
        prop_assert!(matches!(denied, Err(TransparencyError::NotAuthorized)));

        // Foreign world journal is refused whole.
        let foreign_req = ViewRequest {
            world_id: &other_world,
            reader: &owner,
            limits: ViewLimits::default(),
        };
        let foreign = replay(Cursor::new(&header_only), &closures, &foreign_req, &authority);
        prop_assert!(matches!(foreign, Err(TransparencyError::WrongWorld { .. })), "expected Err");

        // Authorized reader on valid header yields empty clean view with schema version 1.
        let ok_req = ViewRequest {
            world_id: &world_id,
            reader: &owner,
            limits: ViewLimits::default(),
        };
        let view = match replay(Cursor::new(&header_only), &closures, &ok_req, &authority) {
            Ok(view) => view,
            Err(err) => return Err(TestCaseError::fail(format!("valid replay failed: {err}"))),
        };
        prop_assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert_eq!(view.world_id, world_id.clone());
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.total, 0);
        prop_assert!(!view.world_actions.truncated);

        // Appending an unterminated trailing fragment sets journal_torn_tail without failing replay.
        let mut torn = header_only;
        torn.extend_from_slice(b"{\"partial_truncated_json\":");
        let torn_view = match replay(Cursor::new(&torn), &closures, &ok_req, &authority) {
            Ok(view) => view,
            Err(err) => return Err(TestCaseError::fail(format!("torn tail replay failed: {err}"))),
        };
        prop_assert!(torn_view.journal_torn_tail);
        prop_assert_eq!(torn_view.world_actions.total, 0);
    }

    #[test]
    fn prop_replay_rejects_malformed_json_and_oversized_lines(
        world_id in ident_strategy(),
        owner in ident_strategy(),
        max_line_bytes in 16usize..64usize,
    ) {
        let closures = ClosureLog::new();
        let authority = ExactReader(owner.clone());
        let header = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: JOURNAL_VERSION,
        }])?;

        // Malformed terminated line after header fails with Malformed { line: 2 }.
        let mut malformed = header.clone();
        malformed.extend_from_slice(b"{not-valid-json}\n");
        let req_default = ViewRequest {
            world_id: &world_id,
            reader: &owner,
            limits: ViewLimits::default(),
        };
        let malformed_res = replay(Cursor::new(&malformed), &closures, &req_default, &authority);
        prop_assert!(matches!(malformed_res, Err(TransparencyError::Malformed { line: 2 })), "expected Err");

        // Line exceeding max_line_bytes fails closed with LineTooLong.
        let mut oversized = header;
        oversized.extend(std::iter::repeat_n(b'a', max_line_bytes.saturating_add(16)));
        oversized.push(b'\n');
        let req_tight = ViewRequest {
            world_id: &world_id,
            reader: &owner,
            limits: ViewLimits {
                max_entries: 10,
                max_line_bytes,
            },
        };
        let too_long = replay(Cursor::new(&oversized), &closures, &req_tight, &authority);
        prop_assert!(matches!(too_long, Err(TransparencyError::OversizedLine { .. })), "expected Err");
    }
}
