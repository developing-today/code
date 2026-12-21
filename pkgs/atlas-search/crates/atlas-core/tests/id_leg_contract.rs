//! Contract tests for `atlas_core::id_leg`.

use atlas_core::id_leg::{ID_SOURCE_CLASS, IdFeed, event_ref};
use atlas_core::sweep::SourceClass;

#[test]
fn id_leg_constants_event_ref_and_empty_feed() {
    assert_eq!(ID_SOURCE_CLASS, SourceClass::SessionLogs);

    let r = event_ref("alice", 42);
    assert!(r.contains("alice"));
    assert!(r.contains("42"));

    assert!(IdFeed::from_jsonl("").is_ok());
    assert!(IdFeed::from_jsonl("{not-valid-json").is_err());
}
