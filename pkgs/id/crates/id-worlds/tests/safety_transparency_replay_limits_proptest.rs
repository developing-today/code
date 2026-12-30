//! Property-based integration tests for `id_worlds::safety_transparency`
//! covering authorization refusal, deterministic replay under `ViewLimits`
//! truncation bounds, `action_hash` stability and `TransparencyView::find`,
//! wrong-world/unsupported-version rejection, and torn-tail reporting.

use std::io::Cursor;

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyError, ViewLimits, ViewRequest,
    action_hash, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct FixedAuthority {
    allowed: bool,
}

impl ReadAuthority for FixedAuthority {
    fn may_read(&self, _reader: &str) -> bool {
        self.allowed
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = Vec::new();
    for entry in entries {
        let bytes = serde_json::to_vec(entry)?;
        out.extend_from_slice(&bytes);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn prop_unauthorized_reader_always_refused(
        world_id in world_id_strategy(),
        reader in world_id_strategy(),
        raw_bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let closures = ClosureLog::new();
        let auth = FixedAuthority { allowed: false };
        let req = ViewRequest {
            world_id: &world_id,
            reader: &reader,
            limits: ViewLimits::default(),
        };
        let res = replay(Cursor::new(raw_bytes), &closures, &req, &auth);
        prop_assert!(matches!(res, Err(TransparencyError::NotAuthorized)));
    }

    #[test]
    fn prop_replay_deterministic_bounded_and_hash_indexed(
        world_id in world_id_strategy(),
        max_entries in 0usize..=8usize,
        revocations in prop::collection::vec((1u64..10_000u64, prop::option::of(1u64..500u64), prop::option::of(1u64..1_000_000u64)), 0..15),
    ) {
        let mut entries = Vec::with_capacity(revocations.len().saturating_add(1));
        entries.push(JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        });
        for (participant_id, by, revoked_at) in &revocations {
            entries.push(JournalEntry::Revoked {
                participant_id: *participant_id,
                by: *by,
                revoked_at: *revoked_at,
            });
        }
        let encoded = encode_journal(&entries);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let closures = ClosureLog::new();
            let auth = FixedAuthority { allowed: true };
            let req = ViewRequest {
                world_id: &world_id,
                reader: "owner",
                limits: ViewLimits {
                    max_entries,
                    max_line_bytes: 64 * 1024,
                },
            };
            let first = replay(Cursor::new(&bytes), &closures, &req, &auth);
            let second = replay(Cursor::new(&bytes), &closures, &req, &auth);
            prop_assert!(first.is_ok());
            prop_assert!(second.is_ok());
            if let (Ok(v1), Ok(v2)) = (first, second) {
                prop_assert_eq!(&v1, &v2);
                prop_assert_eq!(v1.schema_version, TRANSPARENCY_SCHEMA_VERSION);
                prop_assert_eq!(&v1.world_id, &world_id);
                prop_assert!(!v1.journal_torn_tail);
                let expected_total = u64::try_from(revocations.len()).unwrap_or(0);
                prop_assert_eq!(v1.world_actions.total, expected_total);
                prop_assert_eq!(v1.world_actions.entries.len(), revocations.len().min(max_entries));
                prop_assert_eq!(v1.world_actions.truncated, revocations.len() > max_entries);

                for entry in v1.entries() {
                    let recomputed = action_hash(&entry.action);
                    prop_assert_eq!(entry.action_hash(), recomputed.as_str());
                    prop_assert_eq!(entry.action_hash().len(), 64);
                    prop_assert_eq!(v1.find(entry.action_hash()), Some(entry));
                }
            }
        }
    }

    #[test]
    fn prop_wrong_world_and_unsupported_version_refused(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        extra_ver in 1u32..=100u32,
    ) {
        prop_assume!(world_a != world_b);
        let closures = ClosureLog::new();
        let auth = FixedAuthority { allowed: true };
        let req = ViewRequest {
            world_id: &world_a,
            reader: "owner",
            limits: ViewLimits::default(),
        };

        let wrong_world_entries = [JournalEntry::Created {
            world_id: world_b.clone(),
            version: MAX_JOURNAL_VERSION,
        }];
        if let Ok(bytes) = encode_journal(&wrong_world_entries) {
            let res = replay(Cursor::new(bytes), &closures, &req, &auth);
            prop_assert!(matches!(res, Err(TransparencyError::WrongWorld { found }) if found == world_b), "expected WrongWorld for mismatched journal header");
        }

        let future_ver = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
        let bad_ver_entries = [JournalEntry::Created {
            world_id: world_a.clone(),
            version: future_ver,
        }];
        if let Ok(bytes) = encode_journal(&bad_ver_entries) {
            let res = replay(Cursor::new(bytes), &closures, &req, &auth);
            prop_assert!(matches!(
                res,
                Err(TransparencyError::UnsupportedJournalVersion { version }) if version == future_ver
            ), "expected UnsupportedJournalVersion for future journal version");
        }
    }

    #[test]
    fn prop_torn_tail_flagged_while_preserving_valid_prefix(
        world_id in world_id_strategy(),
        participant_id in 1u64..10_000u64,
    ) {
        let entries = [
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id,
                by: None,
                revoked_at: Some(42),
            },
        ];
        if let Ok(mut bytes) = encode_journal(&entries) {
            bytes.extend_from_slice(br#"{"Revoked":{"participant_id":99"#);
            let closures = ClosureLog::new();
            let auth = FixedAuthority { allowed: true };
            let req = ViewRequest {
                world_id: &world_id,
                reader: "owner",
                limits: ViewLimits::default(),
            };
            let res = replay(Cursor::new(bytes), &closures, &req, &auth);
            prop_assert!(res.is_ok());
            if let Ok(view) = res {
                prop_assert!(view.journal_torn_tail);
                prop_assert_eq!(view.world_actions.total, 1);
                prop_assert_eq!(view.world_actions.entries.len(), 1);
            }
        }
    }
}
