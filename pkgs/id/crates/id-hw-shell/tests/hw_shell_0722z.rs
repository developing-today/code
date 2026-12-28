//! Hardware shell parity and contract-conformance integration tests for
//! `id-hw-shell` (F13.1 wake-on-journal-head presence, divergence recovery,
//! confirm/act choice validation, and explicit free-text exclusion).
//!
//! Refs #10929.

use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwError, HwShell, HwUpdate, capability_statement};
use serde_json::{Map, Value, json};

fn selections(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn system_event(sequence: u64, what: &str, name: &str) -> Value {
    let payload = json!({
        "event": what,
        "participant": { "name": name },
    })
    .to_string();
    json!({
        "type": "event",
        "sequence": sequence,
        "event": {
            "sequence": sequence,
            "kind": {
                "kind": "system",
                "data": { "event": payload },
            },
        },
    })
}

fn choice_view(sequence: u64, token: &str) -> Value {
    json!({
        "type": "view",
        "sequence": sequence,
        "data": "Deploy firmware?",
        "view_revision": sequence,
        "surface": {
            "kind": "form",
            "version": 1,
            "form_id": "fw-confirm",
            "presentation_token": token,
            "title": "Deploy firmware?",
            "fields": [
                {
                    "kind": "choice",
                    "id": "slot",
                    "label": "Slot",
                    "required": true,
                    "options": ["a", "b"],
                },
                {
                    "kind": "confirm",
                    "id": "reboot",
                    "label": "Reboot now",
                    "required": false,
                }
            ],
            "actions": [
                { "id": "apply", "label": "Apply" },
                { "id": "cancel", "label": "Cancel", "kind": "cancel" },
            ],
        },
    })
}

#[test]
fn capability_statement_declares_minimal_frames_and_exclusions() {
    let stmt = capability_statement();
    assert_eq!(stmt["shell"], "id-hw-shell");
    assert_eq!(stmt["contract"]["name"], CONTRACT_NAME);
    assert_eq!(stmt["contract"]["version"], CONTRACT_VERSION);
    assert_eq!(stmt["frames_sent"], json!(["join", "form_result"]));
    assert_eq!(stmt["providers_declared"], json!([]));

    let exclusion_names: Vec<&str> = stmt["exclusions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(exclusion_names.contains(&"rich_rendering"));
    assert!(exclusion_names.contains(&"free_text_entry"));
    assert!(exclusion_names.contains(&"world_hosting"));
    assert!(exclusion_names.contains(&"provider_offers"));
}

#[test]
fn wake_join_contiguous_fold_and_gap_divergence_recovery() -> Result<(), HwError> {
    let mut shell = HwShell::new();
    assert_eq!(shell.head(), 0);
    assert_eq!(shell.presence_count(), 0);
    assert!(!shell.diverged());
    assert!(!shell.needs_fresh_snapshot());

    let join = shell.join_frame("cap-read-write")?;
    assert_eq!(join["type"], "join");

    let snap = json!({
        "type": "snapshot",
        "sequence": 10,
        "data": "ready",
        "participants": [
            { "name": "alice" },
            { "name": "bob" },
        ],
    });
    assert_eq!(shell.apply_server_frame(&snap)?, HwUpdate::Snapshot);
    assert_eq!(shell.head(), 10);
    assert_eq!(shell.presence_count(), 2);
    assert!(shell.is_present("alice"));
    assert!(shell.is_present("bob"));

    let resume = shell.resume_frame("cap-read-write")?;
    assert_eq!(resume["type"], "join");
    assert_eq!(resume["after"], 10);

    assert_eq!(
        shell.apply_server_frame(&system_event(11, "joined", "carol"))?,
        HwUpdate::Event
    );
    assert_eq!(shell.head(), 11);
    assert!(shell.is_present("carol"));
    assert!(!shell.diverged());

    assert_eq!(
        shell.apply_server_frame(&system_event(12, "left", "bob"))?,
        HwUpdate::Event
    );
    assert_eq!(shell.head(), 12);
    assert!(!shell.is_present("bob"));
    assert_eq!(shell.presence_count(), 2);

    // A non-contiguous resume replay (skipping sequence 13) marks divergence and clears presence.
    let _ = shell.resume_frame("cap-read-write")?;
    assert_eq!(
        shell.apply_server_frame(&system_event(14, "joined", "dave"))?,
        HwUpdate::Event
    );
    assert!(shell.diverged());
    assert!(shell.needs_fresh_snapshot());
    assert_eq!(shell.presence_count(), 0);

    // A fresh snapshot clears divergence and restores presence.
    let recovery = json!({
        "type": "snapshot",
        "sequence": 15,
        "data": "recovered",
        "participants": [{ "name": "alice" }],
    });
    assert_eq!(shell.apply_server_frame(&recovery)?, HwUpdate::Snapshot);
    assert!(!shell.diverged());
    assert!(!shell.needs_fresh_snapshot());
    assert_eq!(shell.head(), 15);
    assert!(shell.is_present("alice"));
    Ok(())
}

#[test]
fn confirm_act_validates_selections_settles_status_and_excludes_free_text() -> Result<(), HwError> {
    let mut shell = HwShell::new();
    assert_eq!(
        shell.confirm("apply", &Map::new()),
        Err(HwError::NoChoicePresented)
    );

    assert_eq!(
        shell.apply_server_frame(&choice_view(20, "tok-20"))?,
        HwUpdate::View
    );
    assert!(shell.has_choice());
    let presented = shell.choice();
    assert!(presented.as_ref().is_some_and(|c| c.has_action("apply")));
    assert_eq!(
        presented.as_ref().map(|c| c.required_field_count()),
        Some(1)
    );

    assert_eq!(
        shell.confirm("unknown", &Map::new()),
        Err(HwError::UnknownAction("unknown".to_owned()))
    );
    assert_eq!(
        shell.confirm("apply", &Map::new()),
        Err(HwError::MissingSelection {
            field: "slot".to_owned(),
        })
    );
    assert_eq!(
        shell.confirm("apply", &selections(&[("slot", json!("z"))])),
        Err(HwError::BadSelection {
            field: "slot".to_owned(),
        })
    );
    assert_eq!(
        shell.confirm(
            "apply",
            &selections(&[("slot", json!("a")), ("ghost", json!(true))])
        ),
        Err(HwError::UnknownField("ghost".to_owned()))
    );

    let submit = shell.confirm(
        "apply",
        &selections(&[("slot", json!("a")), ("reboot", json!(true))]),
    )?;
    assert_eq!(submit["type"], "form_result");
    assert_eq!(submit["form_id"], "fw-confirm");
    assert_eq!(submit["presentation_token"], "tok-20");
    assert_eq!(submit["action"], "apply");
    assert_eq!(submit["values"]["slot"], "a");
    assert_eq!(submit["values"]["reboot"], true);

    let cancel = shell.confirm("cancel", &Map::new())?;
    assert_eq!(cancel["action"], "cancel");
    assert_eq!(cancel["values"], json!({}));

    let status = json!({
        "type": "form_result_status",
        "form_id": "fw-confirm",
        "presentation_token": "tok-20",
        "ok": true,
    });
    assert_eq!(
        shell.apply_server_frame(&status)?,
        HwUpdate::FormResultStatus
    );
    assert!(!shell.has_choice());
    assert_eq!(shell.last_status(), Some((true, None)));

    // Forms with free-text fields are explicitly excluded by name.
    let free_text_view = json!({
        "type": "view",
        "sequence": 21,
        "data": "Enter note",
        "view_revision": 21,
        "surface": {
            "kind": "form",
            "version": 1,
            "form_id": "note-form",
            "presentation_token": "tok-21",
            "title": "Enter note",
            "fields": [{
                "kind": "text",
                "id": "body",
                "label": "Body",
                "required": true,
            }],
            "actions": [{ "id": "save", "label": "Save" }],
        },
    });
    assert_eq!(
        shell.apply_server_frame(&free_text_view)?,
        HwUpdate::View
    );
    let excluded = shell.confirm("save", &Map::new());
    assert_eq!(
        excluded,
        Err(HwError::FreeTextExcluded {
            field: "body".to_owned(),
        })
    );
    assert!(excluded.err().is_some_and(|e| e.is_exclusion()));
    Ok(())
}
