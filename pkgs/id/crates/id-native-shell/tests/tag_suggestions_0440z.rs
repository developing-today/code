//! Additive integration tests for `id_native_shell::tag_suggestions` validation,
//! provenance-tag filtering, `Debug` path redaction, consent disclosures, and
//! loopback-only Ollama command configuration (`#788`).

use std::ffi::OsStr;

use anyhow::{Result, bail};
use id_native_shell::tag_suggestions::{
    MAX_FILE_BYTES, MAX_SUGGESTIONS, SelectedFile, Suggestion, ollama_command,
    validate_suggestions,
};

#[test]
fn validate_suggestions_enforces_count_uniqueness_and_field_bounds() -> Result<()> {
    let at_limit: Vec<Suggestion> = (0..MAX_SUGGESTIONS)
        .map(|idx| Suggestion {
            key: format!("tag-{idx}"),
            value: format!("value-{idx}"),
        })
        .collect();
    validate_suggestions(&at_limit)?;

    // One over MAX_SUGGESTIONS must fail.
    let mut over_limit = at_limit.clone();
    over_limit.push(Suggestion {
        key: "tag-overflow".to_owned(),
        value: "v".to_owned(),
    });
    if validate_suggestions(&over_limit).is_ok() {
        bail!("expected > MAX_SUGGESTIONS to be rejected");
    }

    // Duplicate keys must fail even when values differ.
    let dup = vec![
        Suggestion {
            key: "topic".to_owned(),
            value: "roc".to_owned(),
        },
        Suggestion {
            key: "topic".to_owned(),
            value: "android".to_owned(),
        },
    ];
    if validate_suggestions(&dup).is_ok() {
        bail!("expected duplicate suggestion keys to be rejected");
    }

    // Exact 64-byte key and 128-byte value succeed; +1 byte fails.
    let max_fields = vec![Suggestion {
        key: "k".repeat(64),
        value: "v".repeat(128),
    }];
    validate_suggestions(&max_fields)?;

    for bad in [
        Suggestion {
            key: "k".repeat(65),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: "v".repeat(129),
        },
        Suggestion {
            key: " \t ".to_owned(),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: " \n ".to_owned(),
        },
        Suggestion {
            key: "bad\0key".to_owned(),
            value: "ok".to_owned(),
        },
        Suggestion {
            key: "ok".to_owned(),
            value: "bad\x1bval".to_owned(),
        },
    ] {
        assert!(!bad.is_valid());
        if validate_suggestions(&[bad]).is_ok() {
            bail!("expected invalid suggestion to be rejected by validate_suggestions");
        }
    }

    Ok(())
}

#[test]
fn selected_file_filters_provenance_tags_redacts_debug_and_verifies_disclosure() -> Result<()> {
    let dir = std::env::temp_dir().join(format!(
        "id_native_tag_suggest_0440z_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)?;

    let first_path = dir.join("design-notes.md");
    let second_path = dir.join("other-notes.md");
    std::fs::write(&first_path, b"cross-platform super roc notes")?;
    std::fs::write(&second_path, b"secondary file")?;

    // Provenance and archive.* keys must be stripped from prompt-safe tag count.
    let mixed_tags = vec![
        ("name".to_owned(), "design-notes.md".to_owned()),
        ("file".to_owned(), "/abs/secret/path".to_owned()),
        ("path".to_owned(), "/home/user/notes".to_owned()),
        ("origin".to_owned(), "peer-1".to_owned()),
        ("created".to_owned(), "2026-12-29".to_owned()),
        ("hash".to_owned(), "deadbeef".to_owned()),
        ("blob".to_owned(), "bafy...".to_owned()),
        ("peer".to_owned(), "node-a".to_owned()),
        ("node".to_owned(), "node-b".to_owned()),
        ("archive.source".to_owned(), "tarball".to_owned()),
        ("project".to_owned(), "id".to_owned()),
        ("platform".to_owned(), "roc".to_owned()),
    ];

    let (selected, disclosure) = SelectedFile::prepare(&first_path, mixed_tags, "qwen2.5:3b")?;
    assert_eq!(selected.display_name(), "design-notes.md");
    assert_eq!(selected.current_tag_count(), 2);
    assert!(disclosure.matches_file(&selected));
    assert_eq!(
        disclosure.summary_line(),
        "design-notes.md (30 bytes) -> qwen2.5:3b"
    );

    // Debug output must expose display_name without leaking full parent path.
    let dbg_out = format!("{selected:?}");
    assert!(dbg_out.contains("design-notes.md"));
    assert!(!dbg_out.contains("id_native_tag_suggest_0440z_"));

    // Disclosure for one file must not match a different SelectedFile.
    let (other_selected, _) = SelectedFile::prepare(&second_path, Vec::new(), "qwen2.5:3b")?;
    assert!(!disclosure.matches_file(&other_selected));

    // Exact MAX_FILE_BYTES succeeds; MAX_FILE_BYTES + 1 is rejected.
    let exact_path = dir.join("exact.txt");
    let over_path = dir.join("over.txt");
    std::fs::write(&exact_path, vec![b'x'; MAX_FILE_BYTES])?;
    std::fs::write(&over_path, vec![b'x'; MAX_FILE_BYTES + 1])?;

    let (_, exact_disclosure) = SelectedFile::prepare(&exact_path, Vec::new(), "qwen2.5:3b")?;
    assert_eq!(exact_disclosure.byte_count, MAX_FILE_BYTES);
    if SelectedFile::prepare(&over_path, Vec::new(), "qwen2.5:3b").is_ok() {
        bail!("expected file over MAX_FILE_BYTES to be rejected");
    }

    // Over-length model name (> 128 bytes) is rejected.
    let long_model = "m".repeat(129);
    if SelectedFile::prepare(&first_path, Vec::new(), &long_model).is_ok() {
        bail!("expected >128-byte model name to be rejected");
    }

    let _ = std::fs::remove_file(&first_path);
    let _ = std::fs::remove_file(&second_path);
    let _ = std::fs::remove_file(&exact_path);
    let _ = std::fs::remove_file(&over_path);
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

#[test]
fn ollama_command_pins_custom_loopback_port_and_disables_cloud() {
    let cmd = ollama_command(18434);
    assert_eq!(cmd.get_program(), OsStr::new("ollama"));
    let args: Vec<&OsStr> = cmd.get_args().collect();
    assert_eq!(args, vec![OsStr::new("serve")]);

    let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
    assert!(envs.contains(&(OsStr::new("OLLAMA_NO_CLOUD"), Some(OsStr::new("1")))));
    assert!(envs.contains(&(
        OsStr::new("OLLAMA_HOST"),
        Some(OsStr::new("127.0.0.1:18434"))
    )));
}
