//! Contract tests for native shell tag-suggestion disclosure and offline working sets.
//!
//! Exercises `id_native_shell::tag_suggestions` and
//! `id_native_shell::offline_working_set` without requiring Bevy windowing
//! or a local Ollama daemon.

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Request, SelectedOutcome, SelectedStatus, observations_from_selected_response,
};
use id_native_shell::tag_suggestions::{
    Disclosure, MAX_FILE_BYTES, MAX_SUGGESTIONS, SelectedFile, Suggestion,
};
use serde_json::{Value, json};

#[test]
fn suggestion_and_disclosure_enforce_length_and_control_character_bounds() {
    assert!(MAX_FILE_BYTES >= 32 * 1024);
    assert!(MAX_SUGGESTIONS >= 1);

    let valid = Suggestion {
        key: "topic".to_owned(),
        value: "roc-platform".to_owned(),
    };
    assert!(valid.is_valid());
    assert_eq!(valid.formatted(), "topic=roc-platform");

    let empty_key = Suggestion {
        key: "   ".to_owned(),
        value: "ok".to_owned(),
    };
    assert!(!empty_key.is_valid());

    let ctrl_val = Suggestion {
        key: "topic".to_owned(),
        value: "bad\nval".to_owned(),
    };
    assert!(!ctrl_val.is_valid());

    let overlong_key = Suggestion {
        key: "k".repeat(65),
        value: "ok".to_owned(),
    };
    assert!(!overlong_key.is_valid());

    let overlong_val = Suggestion {
        key: "k".to_owned(),
        value: "v".repeat(129),
    };
    assert!(!overlong_val.is_valid());

    let disclosure = Disclosure {
        model: "llama3.2".to_owned(),
        display_name: "notes.md".to_owned(),
        byte_count: 1024,
        recipient: "local Ollama",
    };
    assert_eq!(
        disclosure.summary_line(),
        "notes.md (1024 bytes) -> llama3.2"
    );
}

#[test]
fn selected_file_prepare_refuses_invalid_models_and_non_files() {
    assert!(SelectedFile::prepare("/nonexistent/file.md", vec![], "").is_err());
    assert!(SelectedFile::prepare("/nonexistent/file.md", vec![], "bad\nmodel").is_err());
    let long_model = "m".repeat(129);
    assert!(SelectedFile::prepare("/nonexistent/file.md", vec![], &long_model).is_err());
    assert!(SelectedFile::prepare(std::env::temp_dir(), vec![], "llama3.2").is_err());
}

#[test]
fn offline_working_set_observations_fail_closed_on_mismatches_and_measure_granted_bytes()
-> Result<(), String> {
    let request = Request {
        ids: vec!["rec-a".to_owned(), "rec-b".to_owned(), "rec-c".to_owned()],
        max_objects: 3,
        max_bytes: 1024,
    };
    let selection = vec![
        SelectedOutcome {
            id: "rec-a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-b".to_owned(),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: "rec-c".to_owned(),
            status: SelectedStatus::OverBudget,
        },
    ];

    let mut live: BTreeMap<String, Value> = BTreeMap::new();
    live.insert("rec-a".to_owned(), json!({"title": "hello"}));

    let mut local: BTreeMap<String, Value> = BTreeMap::new();
    local.insert("rec-a".to_owned(), json!({"title": "hello"}));

    let obs = observations_from_selected_response(&request, &selection, &live, &local)?;
    assert_eq!(obs.len(), 3);
    assert_eq!(obs[0].id, "rec-a");
    assert_eq!(obs[0].authorization, Authorization::Granted);
    assert!(obs[0].locally_available);
    assert_eq!(obs[0].bytes, r#"{"title":"hello"}"#.len());

    assert_eq!(obs[1].authorization, Authorization::Denied);
    assert!(!obs[1].locally_available);
    assert_eq!(obs[1].bytes, 0);

    assert_eq!(obs[2].authorization, Authorization::OverBudget);
    assert_eq!(obs[2].bytes, 0);

    // Fail-closed: live value attached to a Denied ID must be rejected.
    let mut bad_live = live.clone();
    bad_live.insert("rec-b".to_owned(), json!("leaked"));
    assert!(observations_from_selected_response(&request, &selection, &bad_live, &local).is_err());

    // Fail-closed: Granted ID missing its live value must be rejected.
    let empty_live: BTreeMap<String, Value> = BTreeMap::new();
    assert!(
        observations_from_selected_response(&request, &selection, &empty_live, &local).is_err()
    );

    // Fail-closed: unselected ID in locally_saved must be rejected.
    let mut bad_local = local;
    bad_local.insert("unselected".to_owned(), json!(1));
    assert!(observations_from_selected_response(&request, &selection, &live, &bad_local).is_err());
    Ok(())
}
