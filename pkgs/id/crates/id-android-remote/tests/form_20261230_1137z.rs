//! Integration tests for `id_android_remote::form` presentation parsing,
//! submit/cancel frame validation, `FormStatus` notices, and `FormTracker`
//! state transitions (Refs #29878).

use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn sample_form_surface(token: &str) -> Value {
    json!({
        "kind": "form",
        "version": 1,
        "form_id": "rsvp",
        "presentation_token": token,
        "title": "Coming Saturday?",
        "fields": [
            {
                "kind": "choice",
                "id": "answer",
                "label": "Answer",
                "required": true,
                "options": ["yes", "no"],
            },
            {
                "kind": "number",
                "id": "guests",
                "label": "Guests",
                "required": true,
                "min": 0,
                "max": 4,
            },
            {
                "kind": "confirm",
                "id": "remind",
                "label": "Remind me",
                "required": false,
            },
        ],
        "branches": [{"field_id": "guests", "depends_on": "answer", "equals": "yes"}],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"},
        ],
    })
}

fn json_map(val: Value) -> Result<Map<String, Value>, Box<dyn std::error::Error>> {
    val.as_object()
        .cloned()
        .ok_or_else(|| "expected JSON object".into())
}

#[test]
fn presented_form_requires_valid_form_surface_and_presentation_token() {
    let valid = sample_form_surface(TOKEN_A);
    let Some(form) = presented_form(&valid) else {
        assert!(presented_form(&valid).is_some());
        return;
    };
    assert_eq!(form.form_id, "rsvp");
    assert_eq!(form.fields.len(), 3);

    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hello"})).is_none());

    let mut without_token = valid;
    if let Some(obj) = without_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&without_token).is_none());
}

#[test]
fn form_result_frame_validates_submit_and_strips_values_on_cancel()
-> Result<(), Box<dyn std::error::Error>> {
    let surface = sample_form_surface(TOKEN_A);
    let form = presented_form(&surface).ok_or("expected presented form")?;

    let submit = form_result_frame(
        &form,
        "send",
        json_map(json!({"answer": "yes", "guests": 2, "remind": true}))?,
    )?;
    assert_eq!(submit["type"], "form_result");
    assert_eq!(submit["form_id"], "rsvp");
    assert_eq!(submit["presentation_token"], TOKEN_A);
    assert_eq!(submit["action"], "send");
    assert_eq!(submit["values"]["guests"], 2);

    // Unknown action and out-of-bounds number fail locally.
    assert!(form_result_frame(&form, "unknown", Map::new()).is_err());
    assert!(
        form_result_frame(
            &form,
            "send",
            json_map(json!({"answer": "yes", "guests": 99}))?,
        )
        .is_err()
    );

    // Cancel strips any collected values.
    let cancel = form_result_frame(
        &form,
        "skip",
        json_map(json!({"answer": "yes", "guests": 2}))?,
    )?;
    assert_eq!(cancel["action"], "skip");
    assert_eq!(cancel["values"], json!({}));
    Ok(())
}

#[test]
fn form_status_and_tracker_handle_pending_reissue_and_close_transitions()
-> Result<(), Box<dyn std::error::Error>> {
    let surface = sample_form_surface(TOKEN_A);
    let form = presented_form(&surface).ok_or("expected presented form")?;
    let submit = form_result_frame(
        &form,
        "send",
        json_map(json!({"answer": "yes", "guests": 1}))?,
    )?;

    let mut tracker = FormTracker::default();
    let initial = tracker
        .active(Some(&surface))
        .ok_or("expected initial form")?;
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_A));

    tracker.answered(&submit, Some(&surface));
    let pending = tracker
        .active(Some(&surface))
        .ok_or("expected pending form")?;
    assert!(pending.pending);

    // Rejection with a fresh token reissues the form under TOKEN_B.
    let reissue_status = FormStatus::from_frame(&json!({
        "form_id": "rsvp",
        "ok": false,
        "reason": "room full",
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(
        reissue_status.notice(),
        "form not accepted: room full; try again"
    );
    tracker.settle(&reissue_status);
    let reissued = tracker
        .active(Some(&surface))
        .ok_or("expected reissued form")?;
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_B));

    // Re-answering with TOKEN_B and receiving ok: true closes the presentation.
    let retry_submit =
        form_result_frame(&reissued.form, "send", json_map(json!({"answer": "no"}))?)?;
    tracker.answered(&retry_submit, Some(&surface));
    let accepted = FormStatus::from_frame(&json!({
        "form_id": "rsvp",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");
    tracker.settle(&accepted);
    assert!(tracker.active(Some(&surface)).is_none());
    Ok(())
}
