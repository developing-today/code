#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyError, ViewLimits, ViewRequest, replay,
};
use id_worlds::world::MAX_JOURNAL_VERSION;

struct AllowNamed(&'static str);
impl ReadAuthority for AllowNamed {
    fn may_read(&self, reader: &str) -> bool {
        reader == self.0
    }
}

#[test]
fn replays_revocations_for_authorized_reader_and_refuses_unauthorized() {
    let journal = format!(
        "{}\n{}\n",
        serde_json::json!({"entry": "created", "world_id": "w-trans", "version": MAX_JOURNAL_VERSION}),
        serde_json::json!({"entry": "revoked", "participant_id": 7, "revoked_at": 1_795_000_005_000_u64})
    );
    let closures = ClosureLog::new();
    let auth = AllowNamed("auditor");

    let denied = replay(
        Cursor::new(journal.as_bytes()),
        &closures,
        &ViewRequest {
            world_id: "w-trans",
            reader: "stranger",
            limits: ViewLimits::default(),
        },
        &auth,
    );
    assert!(matches!(denied, Err(TransparencyError::NotAuthorized)));

    let view = replay(
        Cursor::new(journal.as_bytes()),
        &closures,
        &ViewRequest {
            world_id: "w-trans",
            reader: "auditor",
            limits: ViewLimits::default(),
        },
        &auth,
    )
    .unwrap();
    assert_eq!(view.schema_version, TRANSPARENCY_SCHEMA_VERSION);
    assert_eq!(view.world_actions.total, 1);
    let first = view.entries().next().unwrap();
    assert!(view.find(first.action_hash()).is_some());
}
