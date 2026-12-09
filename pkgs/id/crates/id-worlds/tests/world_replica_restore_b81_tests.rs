#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_worlds::directory::Directory;
use id_worlds::world::{
    JournalEntry, WorldLimits, journal_entry_line, parse_replica_journal, restore_replica_journal,
};

#[test]
fn parse_and_restore_replica_journal_from_created_entry() {
    let created = JournalEntry::Created {
        version: 1,
        world_id: "world-rep".to_owned(),
    };
    let line = journal_entry_line(&created).unwrap();
    let bytes = format!("{line}\n").into_bytes();

    let entries = parse_replica_journal(&bytes, "world-rep").unwrap();
    assert_eq!(entries.len(), 1);

    let dir = Directory::default();
    let subjects = BTreeSet::new();
    let restored = restore_replica_journal(
        "world-rep",
        WorldLimits::default(),
        &bytes,
        &dir,
        &subjects,
    )
    .unwrap();
    assert_eq!(restored.cursor.entries, 1);
    assert_eq!(restored.cursor.sequence, 0);
    assert_eq!(restored.cursor.header_version, 1);
    assert!(restored.program.is_none());
    assert!(restored.replay.is_empty());
}

#[test]
fn parse_replica_journal_rejects_wrong_world_id() {
    let created = JournalEntry::Created {
        version: 1,
        world_id: "world-a".to_owned(),
    };
    let bytes = format!("{}\n", journal_entry_line(&created).unwrap()).into_bytes();
    assert!(parse_replica_journal(&bytes, "world-b").is_err());
}
