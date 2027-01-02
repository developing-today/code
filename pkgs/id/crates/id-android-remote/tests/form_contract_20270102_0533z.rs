//! Contract tests for `id_android_remote::form` (#29878).

use anyhow::{Context, Result, ensure};
use id_android_remote::check_client_frame;
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";
const TOKEN_D: &str = "dddddddddddddddddddddddddddddddd";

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
                "options": ["ok", "blocked"],
            },
            {
                "kind": "number",
                "id": "severity",
                "label": "Severity",
                "required": true,
                "min": 1,
                "max": 5,
            },
            {
                "kind": "confirm",
                "id": "notify",
                "label": "Notify team",
                "required": false,
            },
        ],
        "branches": [
            { "field_id": "severity", "depends_on": "status", "equals": "blocked" },
        ],
        "actions": [
            { "id": "submit", "label": "Submit" },
            { "id": "dismiss", "label": "Dismiss", "kind": "cancel" },
        ],
    })
}

fn as_map(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .context("expected JSON object for form values")
}

#[test]
fn form_status_covers_all_notice_variants_and_minimal_serialization() -> Result<()> {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");
    assert_eq!(
        serde_json::to_value(&accepted)?,
        json!({ "form_id": "checkin", "ok": true })
    );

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

    // `error` acts as fallback when `reason` is absent.
    let closed_with_error = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "error": "expired",
    }))?;
    assert_eq!(closed_with_error.notice(), "form closed: expired");

    let closed_plain = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
    }))?;
    assert_eq!(closed_plain.notice(), "form closed by the host");

    ensure!(FormStatus::from_frame(&json!({ "ok": true })).is_err());
    ensure!(FormStatus::from_frame(&json!({ "form_id": "checkin" })).is_err());
    Ok(())
}

#[test]
fn form_tracker_handles_multi_reissue_chain_idle_settle_and_fresh_presentation() -> Result<()> {
    let view_a = sample_form_surface(TOKEN_A);
    let mut tracker = FormTracker::default();

    // Settling while idle (no pending answer) is a no-op.
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    let initial = tracker
        .active(Some(&view_a))
        .context("expected active form on initial view")?;
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_A));

    // Answer 1 -> Pending -> Reissued with TOKEN_B.
    let ans_1 = form_result_frame(&initial.form, "submit", as_map(json!({ "status": "ok" }))?)?;
    assert_eq!(check_client_frame(&ans_1)?, "form_result");
    tracker.answered(&ans_1, Some(&view_a));
    assert!(
        tracker
            .active(Some(&view_a))
            .context("expected pending form")?
            .pending
    );

    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("retry_1".to_owned()),
        presentation_token: Some(TOKEN_B.to_owned()),
    });
    let reissued_b = tracker
        .active(Some(&view_a))
        .context("expected reissued form B")?;
    assert!(!reissued_b.pending);
    assert_eq!(reissued_b.form.presentation_token.as_deref(), Some(TOKEN_B));

    // Answer 2 -> Pending -> Reissued with TOKEN_C.
    let ans_2 = form_result_frame(
        &reissued_b.form,
        "submit",
        as_map(json!({ "status": "blocked", "severity": 3 }))?,
    )?;
    tracker.answered(&ans_2, Some(&view_a));
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("retry_2".to_owned()),
        presentation_token: Some(TOKEN_C.to_owned()),
    });
    let reissued_c = tracker
        .active(Some(&view_a))
        .context("expected reissued form C")?;
    assert_eq!(reissued_c.form.presentation_token.as_deref(), Some(TOKEN_C));

    // Answer 3 -> Accepted -> Closed for view_a.
    let ans_3 = form_result_frame(
        &reissued_c.form,
        "submit",
        as_map(json!({ "status": "ok" }))?,
    )?;
    tracker.answered(&ans_3, Some(&view_a));
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view_a)).is_none());

    // A brand-new presentation token D starts afresh.
    let view_d = sample_form_surface(TOKEN_D);
    let fresh = tracker
        .active(Some(&view_d))
        .context("expected fresh form for new token D")?;
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_D));
    Ok(())
}

#[test]
fn cancel_strips_invalid_values_and_tokenless_form_is_rejected() -> Result<()> {
    let mut form =
        presented_form(&sample_form_surface(TOKEN_A)).context("expected valid presented form")?;

    // Cancel must ignore collected values even if they violate branch/range rules.
    let cancel_frame = form_result_frame(
        &form,
        "dismiss",
        as_map(json!({ "status": "ok", "severity": 999 }))?,
    )?;
    assert_eq!(cancel_frame["action"], "dismiss");
    assert_eq!(cancel_frame["values"], json!({}));

    // Clearing presentation_token causes form_result_frame to fail locally.
    form.presentation_token = None;
    ensure!(
        form_result_frame(&form, "submit", as_map(json!({ "status": "ok" }))?).is_err(),
        "expected tokenless form to fail locally"
    );
    Ok(())
}
