#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwShell, capability_statement};

#[test]
fn hw_shell_capability_and_initial_state_contract() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let cap = capability_statement();
    assert!(cap.is_object());

    let mut shell = HwShell::new();
    assert_eq!(shell.head(), 0);
    assert!(shell.presence().is_empty());
    assert!(!shell.diverged());
    assert!(shell.last_status().is_none());
    assert!(shell.choice().is_none());

    let join = shell.join_frame("cap-token-1").unwrap();
    assert_eq!(join.get("type").and_then(|v| v.as_str()), Some("join"));
    assert_eq!(
        join.get("capability").and_then(|v| v.as_str()),
        Some("cap-token-1")
    );

    // At head == 0, resume_frame falls back to a fresh join frame
    let resume = shell.resume_frame("cap-token-1").unwrap();
    assert_eq!(resume, join);
}
