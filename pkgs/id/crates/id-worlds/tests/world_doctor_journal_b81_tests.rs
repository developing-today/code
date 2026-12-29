#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{JournalEntry, journal_entry_line};
use id_worlds::world_doctor::{
    DoctorInputs, Severity, check_journal, journal_facts, validate_journal_file,
};

#[test]
fn doctor_validates_clean_journal_and_detects_torn_tail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.jsonl");
    let created = JournalEntry::Created {
        version: 1,
        world_id: "doc-world".to_owned(),
    };
    let line = journal_entry_line(&created);
    std::fs::write(&path, &line).unwrap();

    let (count, version) = validate_journal_file(&path).unwrap();
    assert_eq!(count, 1);
    assert_eq!(version, 1);

    let facts = journal_facts(&path).unwrap();
    assert_eq!(facts.entries, 1);
    assert_eq!(facts.version, 1);
    assert!(!facts.torn_tail);

    let mut inputs = DoctorInputs::default();
    inputs.journal = Some(path.clone());
    assert_eq!(check_journal(&inputs).severity, Severity::Ok);

    // Append an incomplete torn tail without newline.
    let mut torn_bytes = line.clone();
    torn_bytes.extend_from_slice(b"{\"kind\":\"truncated\"");
    std::fs::write(&path, torn_bytes).unwrap();
    let torn = journal_facts(&path).unwrap();
    assert!(torn.torn_tail);
    assert_eq!(check_journal(&inputs).severity, Severity::Warn);
}
