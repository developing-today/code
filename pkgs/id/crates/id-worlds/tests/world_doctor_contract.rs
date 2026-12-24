#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, Severity, check_clock, check_toolchain, journal_facts, run,
};

#[test]
fn doctor_checks_clock_toolchain_and_valid_journal() {
    let bad_clock = DoctorInputs {
        now_ms: Some(ABSURD_FUTURE_NOW_MS + 1),
        ..DoctorInputs::default()
    };
    assert_ne!(check_clock(&bad_clock).severity, Severity::Ok);

    let dir = tempfile::tempdir().unwrap();
    let jpath = dir.path().join("journal.jsonl");
    let header = JournalEntry::Created {
        world_id: "doc-world".to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut bytes = serde_json::to_vec(&header).unwrap();
    bytes.push(b'\n');
    std::fs::write(&jpath, &bytes).unwrap();

    let facts = journal_facts(&jpath).unwrap();
    assert_eq!(facts.entries, 1);
    assert!(!facts.torn_tail);

    let inputs = DoctorInputs {
        roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
        journal: Some(jpath),
        now_ms: Some(1_795_000_000_000),
        ..DoctorInputs::default()
    };
    assert_eq!(check_toolchain(&inputs).severity, Severity::Ok);

    let report = run(&inputs);
    assert!(!report.findings.is_empty());
    assert!(!report.render_text().is_empty());
}
