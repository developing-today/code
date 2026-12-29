//! ESP32-class hardware shell wake/join/fold lifecycle, divergence detection,
//! and explicit free-text exclusion tests for `id_hw_shell` (Refs #10929).

use id_hw_shell::{
    CONTRACT_NAME, CONTRACT_VERSION, HwError, HwShell, HwUpdate, capability_statement,
};
use serde_json::{Map, json};

#[test]
fn hw_shell_capability_statement_and_initial_wake_state() -> Result<(), String> {
    if CONTRACT_NAME != "shell" || CONTRACT_VERSION != 1 {
        return Err(format!(
            "unexpected HW contract identity {CONTRACT_NAME} v{CONTRACT_VERSION}"
        ));
    }
    let stmt = capability_statement();
    if !stmt.is_object() {
        return Err("capability_statement must return a JSON object".to_owned());
    }

    let mut shell = HwShell::new();
    if shell.head() != 0
        || shell.presence_count() != 0
        || shell.diverged()
        || shell.has_choice()
        || !shell.needs_fresh_snapshot()
        || shell.last_status().is_some()
    {
        return Err("fresh HwShell initial state mismatch".to_owned());
    }

    let join = shell
        .join_frame("cap-hw-1245z")
        .map_err(|err| format!("join_frame failed: {err}"))?;
    if join["type"] != "join" || join["capability"] != "cap-hw-1245z" {
        return Err(format!("unexpected join_frame: {join}"));
    }

    // Snapshot frames carry a nested `snapshot` object on current main
    // (F13.1 contract; see the lib.rs unit fixtures): current_sequence,
    // participants as {display_name, id} objects, and events.
    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "current_sequence": 10,
            "participants": [
                {"display_name": "alice", "id": 1},
                {"display_name": "bob", "id": 2}
            ],
            "events": []
        }
    });
    let upd = shell
        .apply_server_frame(&snapshot)
        .map_err(|err| format!("apply snapshot failed: {err}"))?;
    if upd != HwUpdate::Snapshot {
        return Err(format!("expected HwUpdate::Snapshot, got {upd:?}"));
    }
    if shell.head() != 10
        || shell.presence_count() != 2
        || !shell.is_present("alice")
        || !shell.is_present("bob")
        || shell.needs_fresh_snapshot()
    {
        return Err("snapshot fold did not update head and presence".to_owned());
    }

    let resume = shell
        .resume_frame("cap-hw-1245z")
        .map_err(|err| format!("resume_frame failed: {err}"))?;
    if resume["type"] != "join" || resume["after"] != 10 {
        return Err(format!("expected resume join after=10, got {resume}"));
    }
    Ok(())
}

#[test]
fn hw_shell_refuses_confirm_without_choice_and_flags_exclusion_errors() -> Result<(), String> {
    let shell = HwShell::new();
    let no_choice = shell.confirm("submit", &Map::new());
    if no_choice != Err(HwError::NoChoicePresented) {
        return Err(format!("expected NoChoicePresented, got {no_choice:?}"));
    }

    let excl = HwError::FreeTextExcluded {
        field: "notes".to_owned(),
    };
    if !excl.is_exclusion() || HwError::NoChoicePresented.is_exclusion() {
        return Err("HwError::is_exclusion() classification mismatch".to_owned());
    }
    Ok(())
}
