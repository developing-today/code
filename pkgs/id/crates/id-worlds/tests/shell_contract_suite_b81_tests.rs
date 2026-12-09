#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::shell_contract::{
    SHELL_SUITE_JSON, SessionSource, ShellContract, ShellSuite, SuiteEntry, check_suite,
    check_transcript,
};

#[test]
fn embedded_shell_suite_parses_and_evaluates_unrecorded_entries() {
    assert!(!SHELL_SUITE_JSON.is_empty());
    let contract = ShellContract::embedded();
    let suite = ShellSuite::embedded();
    let reparsed = ShellSuite::parse(SHELL_SUITE_JSON).unwrap();
    assert_eq!(suite.sessions.len(), reparsed.sessions.len());

    let entries: Vec<SuiteEntry> = suite
        .sessions
        .iter()
        .map(|s| SuiteEntry {
            name: s.name.clone(),
            source: SessionSource::Unrecorded,
        })
        .collect();
    let verdict = check_suite(contract, &entries);
    assert!(!verdict.passed());
}

#[test]
fn check_transcript_flags_invalid_json_line() {
    let contract = ShellContract::embedded();
    let violations = check_transcript(contract, "not-valid-json\n");
    assert!(!violations.is_empty());
}
