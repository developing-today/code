#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::shell_contract::{
    SHELL_SUITE_JSON, SessionSource, ShellContract, ShellSuite, SuiteEntry, check_suite,
    check_transcript,
};

#[test]
fn embedded_shell_suite_parses_and_evaluates_unrecorded_entries() {
    assert!(!SHELL_SUITE_JSON.is_empty());
    let contract = ShellContract::embedded().unwrap();
    let suite = ShellSuite::embedded().unwrap();
    let reparsed = ShellSuite::parse(SHELL_SUITE_JSON).unwrap();
    assert_eq!(suite.shells.len(), reparsed.shells.len());

    let entries: Vec<SuiteEntry> = suite
        .shells
        .iter()
        .map(|s| SuiteEntry {
            name: &s.name,
            statement: s.statement.as_ref(),
            session: SessionSource::Unrecorded,
        })
        .collect();
    let verdicts = check_suite(contract, &entries);
    assert!(
        verdicts
            .iter()
            .all(|verdict| verdict.passed() && !verdict.recorded)
    );
}

#[test]
fn check_transcript_flags_invalid_json_line() {
    let contract = ShellContract::embedded().unwrap();
    assert!(check_transcript(contract, "not-valid-json\n").is_err());
}
