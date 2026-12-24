#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_cli::repl::input::{
    ReplInput, SHELL_CAPTURE_DEADLINE, SHELL_CAPTURE_MAX_OUTPUT_BYTES,
    SHELL_CAPTURE_MAX_STDERR_BYTES, preprocess_repl_line,
};

#[test]
fn shell_capture_limit_constants_match_contract() {
    assert_eq!(SHELL_CAPTURE_MAX_OUTPUT_BYTES, 1024 * 1024);
    assert_eq!(SHELL_CAPTURE_MAX_STDERR_BYTES, 64 * 1024);
    assert_eq!(SHELL_CAPTURE_DEADLINE.as_secs(), 30);
}

#[test]
fn preprocess_repl_line_handles_blank_lines() {
    assert!(matches!(
        preprocess_repl_line("").unwrap(),
        ReplInput::Empty
    ));
    assert!(matches!(
        preprocess_repl_line("   \t  ").unwrap(),
        ReplInput::Empty
    ));
}

#[test]
fn preprocess_repl_line_returns_ready_for_plain_command() {
    match preprocess_repl_line("list --all").unwrap() {
        ReplInput::Ready(line) => assert_eq!(line, "list --all"),
        other => assert!(matches!(other, ReplInput::Ready(_))),
    }
}
