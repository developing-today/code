#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::tag_suggestions::{MAX_FILE_BYTES, MAX_SUGGESTIONS, ollama_command};

#[test]
fn tag_suggestion_limits_and_ollama_command_are_well_formed() {
    assert!(MAX_FILE_BYTES > 0);
    assert!(MAX_SUGGESTIONS > 0);

    let cmd = ollama_command(11434);
    assert!(!cmd.get_program().is_empty());
    let has_port_env = cmd.get_envs().any(|(_, v)| {
        v.and_then(|val| val.to_str())
            .is_some_and(|s| s.contains("11434"))
    });
    assert!(has_port_env);
}
