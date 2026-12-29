//! Additive integration tests for `id_native_shell::tag_suggestions` consent
//! disclosures, suggestion validation, file size/type guards, and Ollama command config.

use std::ffi::OsStr;

use anyhow::Result;
use id_native_shell::tag_suggestions::{
    MAX_FILE_BYTES, MAX_SUGGESTIONS, SelectedFile, Suggestion, ollama_command,
};

#[test]
fn suggestion_validation_and_canonical_formatting() {
    assert_eq!(MAX_SUGGESTIONS, 12);

    let valid = Suggestion {
        key: "topic".to_owned(),
        value: "roc-parity".to_owned(),
    };
    assert!(valid.is_valid());
    assert_eq!(valid.formatted(), "topic=roc-parity");

    // Empty/whitespace, oversized, or control-character tags are rejected.
    for invalid in [
        Suggestion {
            key: "   ".to_owned(),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: "".to_owned(),
        },
        Suggestion {
            key: "k".repeat(65),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: "v".repeat(129),
        },
        Suggestion {
            key: "bad\nkey".to_owned(),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: "bad\x07val".to_owned(),
        },
    ] {
        assert!(
            !invalid.is_valid(),
            "expected invalid suggestion: {invalid:?}"
        );
    }
}

#[test]
fn selected_file_prepare_builds_disclosure_and_enforces_bounds() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("id_native_tags_1041z_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;

    let small_path = dir.join("note.md");
    std::fs::write(&small_path, b"hello native shell")?;

    let (selected, disclosure) = SelectedFile::prepare(
        &small_path,
        vec![("project".to_owned(), "id".to_owned())],
        "llama3.2",
    )?;
    assert_eq!(selected.display_name(), "note.md");
    assert!(disclosure.matches_file(&selected));
    assert_eq!(disclosure.byte_count, 18);
    assert_eq!(disclosure.summary_line(), "note.md (18 bytes) -> llama3.2");
    assert!(disclosure.recipient.contains("loopback"));

    // Invalid model names and directories must be rejected.
    assert!(SelectedFile::prepare(&small_path, Vec::new(), "   ").is_err());
    assert!(SelectedFile::prepare(&small_path, Vec::new(), "bad\nmodel").is_err());
    assert!(SelectedFile::prepare(&dir, Vec::new(), "llama3.2").is_err());

    // Oversized files exceeding MAX_FILE_BYTES are rejected before reading.
    let big_path = dir.join("oversized.txt");
    std::fs::write(&big_path, vec![b'a'; MAX_FILE_BYTES + 1])?;
    assert!(SelectedFile::prepare(&big_path, Vec::new(), "llama3.2").is_err());

    let _ = std::fs::remove_file(&small_path);
    let _ = std::fs::remove_file(&big_path);
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

#[test]
fn ollama_command_pins_loopback_and_disables_cloud() {
    let cmd = ollama_command(11435);
    assert_eq!(cmd.get_program(), OsStr::new("ollama"));
    let args: Vec<&OsStr> = cmd.get_args().collect();
    assert_eq!(args, vec![OsStr::new("serve")]);

    let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
    assert!(envs.contains(&(OsStr::new("OLLAMA_NO_CLOUD"), Some(OsStr::new("1")))));
    assert!(envs.contains(&(
        OsStr::new("OLLAMA_HOST"),
        Some(OsStr::new("127.0.0.1:11435"))
    )));
}
