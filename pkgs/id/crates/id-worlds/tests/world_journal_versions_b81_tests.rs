#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    JOURNAL_VERSION, JOURNAL_VERSION_CONSTITUTION, JOURNAL_VERSION_GOVERNANCE_GRANTS,
    JournalAckMode, JournalAdminHistory, JournalEntry, MAX_JOURNAL_VERSION,
    journal_version_required_by,
};

#[test]
fn journal_version_constants_and_required_version_are_consistent() {
    assert_eq!(JOURNAL_VERSION, 1);
    assert_eq!(MAX_JOURNAL_VERSION, JOURNAL_VERSION_CONSTITUTION);
    assert!(MAX_JOURNAL_VERSION >= JOURNAL_VERSION_GOVERNANCE_GRANTS);
    assert!(MAX_JOURNAL_VERSION >= JOURNAL_VERSION);

    let created = JournalEntry::Created {
        version: 1,
        world_id: "w-ver".to_owned(),
    };
    assert_eq!(journal_version_required_by(&created), JOURNAL_VERSION);
}

#[test]
fn journal_ack_mode_defaults_to_sync_and_admin_history_round_trips() {
    assert_eq!(JournalAckMode::default(), JournalAckMode::Sync);

    let history = JournalAdminHistory::new(Vec::new(), true);
    assert!(history.is_complete());
    assert!(history.events().is_empty());
    assert!(history.into_events().is_empty());
}
