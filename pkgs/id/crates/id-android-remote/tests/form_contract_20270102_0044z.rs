//! Contract tests for `id_android_remote::form` (#29878).

use anyhow::{Context, Result};
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "11111111111111111111111111111111";
const TOKEN_B: &str = "22222222222222222222222222222222";
const TOKEN_C: &str = "33333333333333333333333333333333";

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
                "options": ["ready", "blocked"],
            },
            {
                "kind": "number",
                "id": "eta_mins",
                "label": "ETA (mins)",
                "required": true,
                "min": 1,
                "max": 120,
            },
            {
                "kind": "confirm",
                "id": "notify",
                "label": "Notify team",
                "required": false,
            },
        ],
        "branches": [
            {
                "field_id": "eta_mins",
                "depends_on": "status",
                "equals": "blocked",
            }
        ],
        "actions": [
            { "id": "submit", "label": "Submit" },
            { "id": "cancel", "label": "Cancel", "kind": "cancel" },
        ],
    })
}

fn object_map(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .context("expected JSON object for form values")
}

#[test]
fn presented_form_requires_valid_form_surface_with_token() {
    let valid = sample_form_surface(TOKEN_A);
    let form = presented_form(&valid);
    assert!(form.is_some());
    assert_eq!(form.as_ref().map(|f| f.form_id.as_str()), Some("checkin"));

    let mut missing_token = sample_form_surface(TOKEN_A);
    if let Some(obj) = missing_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&missing_token).is_none());

    assert!(presented_form(&json!({ "kind": "text", "version": 1, "text": "hello" })).is_none());
    assert!(presented_form(&json!({ "kind": "form", "version": 99 })).is_none());
}

#[test]
fn form_result_frame_enforces_branches_bounds_and_cancel_clearing() -> Result<()> {
    let form =
        presented_form(&sample_form_surface(TOKEN_A)).context("sample form must validate")?;

    let ready = form_result_frame(&form, "submit", object_map(json!({ "status": "ready" }))?)?;
    assert_eq!(ready["type"], "form_result");
    assert_eq!(ready["form_id"], "checkin");
    assert_eq!(ready["presentation_token"], TOKEN_A);
    assert_eq!(ready["action"], "submit");
    assert_eq!(ready["values"], json!({ "status": "ready" }));

    let blocked = form_result_frame(
        &form,
        "submit",
        object_map(json!({ "status": "blocked", "eta_mins": 15, "notify": true }))?,
    )?;
    assert_eq!(blocked["values"]["eta_mins"], 15);
    assert_eq!(blocked["values"]["notify"], true);

    // Hidden branch field submitted when status == ready is rejected.
    assert!(
        form_result_frame(
            &form,
            "submit",
            object_map(json!({ "status": "ready", "eta_mins": 10 }))?,
        )
        .is_err()
    );
    // Out-of-bounds number is rejected.
    assert!(
        form_result_frame(
            &form,
            "submit",
            object_map(json!({ "status": "blocked", "eta_mins": 0 }))?,
        )
        .is_err()
    );
    // Unknown action is rejected.
    assert!(form_result_frame(&form, "unknown_action", Map::new()).is_err());

    // Cancel clears any collected values.
    let cancelled = form_result_frame(
        &form,
        "cancel",
        object_map(json!({ "status": "blocked", "eta_mins": 10 }))?,
    )?;
    assert_eq!(cancelled["action"], "cancel");
    assert_eq!(cancelled["values"], json!({}));
    Ok(())
}

#[test]
fn form_status_notices_cover_all_five_reply_shapes() -> Result<()> {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");

    let retry_with_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "reason": "stale",
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(
        retry_with_reason.notice(),
        "form not accepted: stale; try again"
    );

    let retry_no_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(retry_no_reason.notice(), "form not accepted; try again");

    let closed_with_error = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "error": "expired",
    }))?;
    assert_eq!(closed_with_error.notice(), "form closed: expired");

    let closed_no_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
    }))?;
    assert_eq!(closed_no_reason.notice(), "form closed by the host");

    assert!(FormStatus::from_frame(&json!({ "type": "form_result_status", "ok": true })).is_err());
    assert!(
        FormStatus::from_frame(&json!({ "type": "form_result_status", "form_id": "x" })).is_err()
    );
    Ok(())
}

#[test]
fn form_tracker_handles_reissue_close_and_new_presentation_tokens() -> Result<()> {
    let view_a = sample_form_surface(TOKEN_A);
    let mut tracker = FormTracker::default();

    let initial = tracker
        .active(Some(&view_a))
        .context("initial form must be active")?;
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_A));

    let first_answer = form_result_frame(
        &initial.form,
        "submit",
        object_map(json!({ "status": "ready" }))?,
    )?;
    tracker.answered(&first_answer, Some(&view_a));
    assert_eq!(tracker.active(Some(&view_a)).map(|a| a.pending), Some(true));

    // Unrelated form status is ignored while pending.
    tracker.settle(&FormStatus {
        form_id: "other-form".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert_eq!(tracker.active(Some(&view_a)).map(|a| a.pending), Some(true));

    // Rejection with fresh token reissues under TOKEN_B.
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("stale".to_owned()),
        presentation_token: Some(TOKEN_B.to_owned()),
    });
    let reissued = tracker
        .active(Some(&view_a))
        .context("reissued form must remain active")?;
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_B));

    // Submitting with TOKEN_B transitions back to pending, then ok closes it.
    let second_answer = form_result_frame(
        &reissued.form,
        "submit",
        object_map(json!({ "status": "ready" }))?,
    )?;
    tracker.answered(&second_answer, Some(&view_a));
    assert_eq!(tracker.active(Some(&view_a)).map(|a| a.pending), Some(true));

    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view_a)).is_none());

    // A brand-new presentation token starts afresh.
    let view_c = sample_form_surface(TOKEN_C);
    let fresh = tracker
        .active(Some(&view_c))
        .context("new presentation token must activate")?;
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_C));
    Ok(())
}
