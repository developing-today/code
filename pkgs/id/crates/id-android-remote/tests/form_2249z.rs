//! Integration regression tests for `id_android_remote::form` (Refs #29878).

use anyhow::{Context, Result};
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_1: &str = "11111111111111111111111111111111";
const TOKEN_2: &str = "22222222222222222222222222222222";
const TOKEN_3: &str = "33333333333333333333333333333333";

fn sample_form_surface(token: &str) -> Value {
    json!({
        "kind": "form",
        "version": 1,
        "form_id": "checkin",
        "presentation_token": token,
        "title": "Daily Check-in",
        "fields": [
            {
                "kind": "choice",
                "id": "status",
                "label": "Status",
                "required": true,
                "options": ["ready", "blocked"]
            },
            {
                "kind": "number",
                "id": "eta_hours",
                "label": "ETA (hours)",
                "required": true,
                "min": 1,
                "max": 24
            },
            {
                "kind": "confirm",
                "id": "notify_team",
                "label": "Notify team",
                "required": false
            }
        ],
        "branches": [
            {
                "field_id": "eta_hours",
                "depends_on": "status",
                "equals": "blocked"
            }
        ],
        "actions": [
            {"id": "submit", "label": "Submit"},
            {"id": "cancel", "label": "Cancel", "kind": "cancel"}
        ]
    })
}

fn as_map(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .context("expected JSON object for form values")
}

#[test]
fn presented_form_requires_valid_form_and_presentation_token() {
    let valid = sample_form_surface(TOKEN_1);
    assert!(presented_form(&valid).is_some());

    let mut without_token = valid;
    if let Some(obj) = without_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&without_token).is_none());

    let non_form = json!({"kind": "text", "version": 1, "text": "hello"});
    assert!(presented_form(&non_form).is_none());
}

#[test]
fn form_result_frame_validates_answers_and_strips_values_on_cancel() -> Result<()> {
    let form = presented_form(&sample_form_surface(TOKEN_1))
        .context("sample form should parse and validate")?;

    // Valid submit with branch active.
    let frame = form_result_frame(
        &form,
        "submit",
        as_map(json!({"status": "blocked", "eta_hours": 4, "notify_team": true}))?,
    )?;
    assert_eq!(frame["type"], "form_result");
    assert_eq!(frame["form_id"], "checkin");
    assert_eq!(frame["presentation_token"], TOKEN_1);
    assert_eq!(frame["action"], "submit");
    assert_eq!(frame["values"]["eta_hours"], 4);

    // Branch hidden field provided on submit must fail locally.
    assert!(
        form_result_frame(
            &form,
            "submit",
            as_map(json!({"status": "ready", "eta_hours": 4}))?,
        )
        .is_err()
    );

    // Out-of-bounds number and unknown action fail locally.
    assert!(
        form_result_frame(
            &form,
            "submit",
            as_map(json!({"status": "blocked", "eta_hours": 99}))?,
        )
        .is_err()
    );
    assert!(form_result_frame(&form, "nonexistent", as_map(json!({"status": "ready"}))?).is_err());

    // Cancel action clears all collected values.
    let cancel_frame = form_result_frame(
        &form,
        "cancel",
        as_map(json!({"status": "blocked", "eta_hours": 99}))?,
    )?;
    assert_eq!(cancel_frame["action"], "cancel");
    assert_eq!(cancel_frame["values"], json!({}));
    Ok(())
}

#[test]
fn form_tracker_handles_pending_reissue_and_closure() -> Result<()> {
    let surface_1 = sample_form_surface(TOKEN_1);
    let form_1 = presented_form(&surface_1).context("form_1 should be valid")?;
    let mut tracker = FormTracker::default();

    let initial = tracker
        .active(Some(&surface_1))
        .context("initial form should be active")?;
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_1));

    // Sending an answer marks the form pending.
    let answer_1 = form_result_frame(&form_1, "submit", as_map(json!({"status": "ready"}))?)?;
    tracker.answered(&answer_1, Some(&surface_1));
    let pending = tracker
        .active(Some(&surface_1))
        .context("answered form should remain active while pending")?;
    assert!(pending.pending);

    // Host rejection with a fresh token reissues under TOKEN_2.
    let reissue = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "reason": "stale selection",
        "presentation_token": TOKEN_2
    }))?;
    assert_eq!(
        reissue.notice(),
        "form not accepted: stale selection; try again"
    );
    tracker.settle(&reissue);

    let reissued = tracker
        .active(Some(&surface_1))
        .context("reissued form should be active again")?;
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_2));

    // Re-answering under TOKEN_2 and receiving acceptance closes the form.
    let answer_2 = form_result_frame(
        &reissued.form,
        "submit",
        as_map(json!({"status": "ready"}))?,
    )?;
    tracker.answered(&answer_2, Some(&surface_1));
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": true
    }))?;
    assert_eq!(accepted.notice(), "form accepted");
    tracker.settle(&accepted);
    assert!(tracker.active(Some(&surface_1)).is_none());

    // A brand-new view token starts afresh.
    let surface_3 = sample_form_surface(TOKEN_3);
    let fresh = tracker
        .active(Some(&surface_3))
        .context("new presentation token should open afresh")?;
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_3));
    Ok(())
}
