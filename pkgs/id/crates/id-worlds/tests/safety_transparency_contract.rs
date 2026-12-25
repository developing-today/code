#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyError, ViewLimits, ViewRequest, replay,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};

struct AllowList(&'static [&'static str]);

impl ReadAuthority for AllowList {
    fn may_read(&self, reader: &str) -> bool {
        self.0.contains(&reader)
    }
}

#[test]
fn transparency_replay_enforces_reader_authority_and_indexes_revocations() {
    let entries = [
        JournalEntry::Created {
            world_id: "arena".to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
        JournalEntry::Revoked {
            participant_id: 42,
            by: None,
            revoked_at: Some(1_795_000_000_000),
        },
    ];
    let mut journal = Vec::new();
    for e in &entries {
        journal.extend(serde_json::to_vec(e).unwrap());
        journal.push(b'\n');
    }

    let auth = AllowList(&["owner"]);
    let closures = ClosureLog::new();

    let denied_req = ViewRequest {
        world_id: "arena",
        reader: "stranger",
        limits: ViewLimits::default(),
    };
    assert!(matches!(
        replay(journal.as_slice(), &closures, &denied_req, &auth),
        Err(TransparencyError::NotAuthorized)
    ));

    let ok_req = ViewRequest {
        world_id: "arena",
        reader: "owner",
        limits: ViewLimits::default(),
    };
    let view = replay(journal.as_slice(), &closures, &ok_req, &auth).unwrap();
    assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
    assert_eq!(view.world_actions.total, 1);
    let first_hash = view.world_actions.entries[0].action_hash().to_owned();
    assert!(view.find(&first_hash).is_some());
}
