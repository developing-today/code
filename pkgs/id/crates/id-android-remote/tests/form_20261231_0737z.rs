#![forbid(unsafe_code)]
//! Integration contract tests for `id_android_remote::form` (#29878).
//!
//! Refs #29878

use id_android_remote::check_client_frame;
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const TOKEN_1: &str = "11111111111111111111111111111111";
const TOKEN_2: &str = "22222222222222222222222222222222";
const TOKEN_3: &str = "33333333333333333333333333333333";

fn sample_form_surface(token: Option<&str>) -> Value {
    let mut obj = json!({
        "kind": "form",
        "version": 1,
        "form_id": "checkin",
        "title": "Daily Check-in",
        "fields": [
            {
                "kind": "choice",
                "id": "mood",
                "label": "Mood",
                "required": true,
                "options": ["good", "tired"]
            },
            {
                "kind": "confirm",
                "id": "notify",
                "label": "Notify team",
                "required": false
            }
        ],
        "actions": [
            { "id": "submit", "label": "Submit" },
            { "id": "cancel", "label": "Cancel", "kind": "cancel" }
        ]
    });
    if let (Some(tok), Some(map)) = (token, obj.as_object_mut()) {
        map.insert(
            "presentation_token".to_owned(),
            Value::String(tok.to_owned()),
        );
    }
    obj
}

fn to_map(val: Value) -> Result<Map<String, Value>, Box<dyn std::error::Error>> {
    val.as_object()
        .cloned()
        .ok_or_else(|| "expected JSON object".into())
}

#[test]
fn presented_form_and_form_result_frame_validate_actions_and_cancel_stripping() -> TestResult {
    assert!(presented_form(&sample_form_surface(None)).is_none());
    assert!(presented_form(&json!({ "kind": "text", "text": "plain" })).is_none());

    let surface = sample_form_surface(Some(TOKEN_1));
    let form = presented_form(&surface).ok_or("expected valid form")?;
    assert_eq!(form.form_id, "checkin");
    assert_eq!(form.presentation_token.as_deref(), Some(TOKEN_1));

    let submit_frame = form_result_frame(
        &form,
        "submit",
        to_map(json!({ "mood": "good", "notify": true }))?,
    )?;
    assert_eq!(submit_frame["type"], "form_result");
    assert_eq!(submit_frame["action"], "submit");
    assert_eq!(submit_frame["presentation_token"], TOKEN_1);
    assert_eq!(check_client_frame(&submit_frame)?, "form_result");

    // Cancel action discards any collected values.
    let cancel_frame = form_result_frame(&form, "cancel", to_map(json!({ "mood": "good" }))?)?;
    assert_eq!(cancel_frame["action"], "cancel");
    assert_eq!(cancel_frame["values"], json!({}));

    // Undeclared action and invalid choice value are rejected locally.
    assert!(form_result_frame(&form, "unknown", Map::new()).is_err());
    assert!(form_result_frame(&form, "submit", to_map(json!({ "mood": "invalid" }))?).is_err());
    Ok(())
}

#[test]
fn form_status_parses_frames_and_formats_notices() -> TestResult {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");

    let retry_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "error": "expired",
        "presentation_token": TOKEN_2,
    }))?;
    assert_eq!(retry_reason.reason.as_deref(), Some("expired"));
    assert_eq!(
        retry_reason.notice(),
        "form not accepted: expired; try again"
    );

    let closed = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "reason": "already submitted",
    }))?;
    assert_eq!(closed.notice(), "form closed: already submitted");

    assert!(FormStatus::from_frame(&json!({ "ok": true })).is_err());
    assert!(FormStatus::from_frame(&json!({ "form_id": "checkin" })).is_err());
    Ok(())
}

#[test]
fn form_tracker_folds_pending_reissued_closed_and_new_presentation_states() -> TestResult {
    let surface_1 = sample_form_surface(Some(TOKEN_1));
    let mut tracker = FormTracker::default();

    let active_0 = tracker
        .active(Some(&surface_1))
        .ok_or("expected initial active form")?;
    assert!(!active_0.pending);
    assert_eq!(active_0.form.presentation_token.as_deref(), Some(TOKEN_1));

    let answer_1 = form_result_frame(&active_0.form, "submit", to_map(json!({ "mood": "good" }))?)?;
    tracker.answered(&answer_1, Some(&surface_1));

    let active_pending = tracker
        .active(Some(&surface_1))
        .ok_or("expected pending active form")?;
    assert!(active_pending.pending);

    // Unrelated form_id reply is ignored.
    tracker.settle(&FormStatus {
        form_id: "other".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(
        tracker
            .active(Some(&surface_1))
            .is_some_and(|active| active.pending)
    );

    // Rejection with fresh token reissues under TOKEN_2 and clears pending.
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("try again".to_owned()),
        presentation_token: Some(TOKEN_2.to_owned()),
    });
    let active_reissued = tracker
        .active(Some(&surface_1))
        .ok_or("expected reissued active form")?;
    assert!(!active_reissued.pending);
    assert_eq!(
        active_reissued.form.presentation_token.as_deref(),
        Some(TOKEN_2)
    );

    // Second answer under TOKEN_2, then acceptance closes the form.
    let answer_2 = form_result_frame(
        &active_reissued.form,
        "submit",
        to_map(json!({ "mood": "tired" }))?,
    )?;
    tracker.answered(&answer_2, Some(&surface_1));
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&surface_1)).is_none());

    // A brand-new presentation token starts afresh.
    let surface_3 = sample_form_surface(Some(TOKEN_3));
    let active_new = tracker
        .active(Some(&surface_3))
        .ok_or("expected fresh presentation")?;
    assert!(!active_new.pending);
    assert_eq!(active_new.form.presentation_token.as_deref(), Some(TOKEN_3));
    Ok(())
}
