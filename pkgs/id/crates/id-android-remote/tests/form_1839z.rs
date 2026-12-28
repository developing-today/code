#![allow(missing_docs)]

use anyhow::{Context, Result};
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_1: &str = "11111111111111111111111111111111";
const TOKEN_2: &str = "22222222222222222222222222222222";
const TOKEN_3: &str = "33333333333333333333333333333333";

fn sample_surface(token: &str) -> Value {
    json!({
        "kind": "form",
        "version": 1,
        "form_id": "checkin",
        "presentation_token": token,
        "title": "Daily Check-In",
        "fields": [
            {
                "kind": "choice",
                "id": "status",
                "label": "Status",
                "required": true,
                "options": ["green", "blocked"],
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
            {"field_id": "severity", "depends_on": "status", "equals": "blocked"},
        ],
        "actions": [
            {"id": "submit", "label": "Submit"},
            {"id": "dismiss", "label": "Dismiss", "kind": "cancel"},
        ],
    })
}

fn obj(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .context("expected JSON object for form values")
}

#[test]
fn presented_form_requires_valid_form_and_token() -> Result<()> {
    let surface = sample_surface(TOKEN_1);
    let form = presented_form(&surface).context("expected valid presented form")?;
    assert_eq!(form.form_id, "checkin");
    assert_eq!(form.presentation_token.as_deref(), Some(TOKEN_1));

    let mut without_token = sample_surface(TOKEN_1);
    if let Some(map) = without_token.as_object_mut() {
        map.remove("presentation_token");
    }
    assert!(presented_form(&without_token).is_none());

    // Non-form surface is ignored.
    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hello"})).is_none());

    // Invalid form (empty actions) is rejected.
    let mut bad_form = sample_surface(TOKEN_1);
    if let Some(map) = bad_form.as_object_mut() {
        map.insert("actions".to_owned(), json!([]));
    }
    assert!(presented_form(&bad_form).is_none());
    Ok(())
}

#[test]
fn form_result_frame_enforces_schema_branches_cancel_and_token() -> Result<()> {
    let form = presented_form(&sample_surface(TOKEN_1)).context("valid form")?;

    // Valid submit when branch is active.
    let ok_frame = form_result_frame(
        &form,
        "submit",
        obj(json!({"status": "blocked", "severity": 3, "notify": true}))?,
    )?;
    assert_eq!(ok_frame["type"], "form_result");
    assert_eq!(ok_frame["form_id"], "checkin");
    assert_eq!(ok_frame["presentation_token"], TOKEN_1);
    assert_eq!(ok_frame["action"], "submit");
    assert_eq!(ok_frame["values"]["severity"], 3);

    // Valid submit when branch is hidden.
    let hidden_ok = form_result_frame(&form, "submit", obj(json!({"status": "green"}))?)?;
    assert_eq!(hidden_ok["values"], json!({"status": "green"}));

    // Cancel action always clears collected values.
    let cancelled = form_result_frame(
        &form,
        "dismiss",
        obj(json!({"status": "blocked", "severity": 5}))?,
    )?;
    assert_eq!(cancelled["action"], "dismiss");
    assert_eq!(cancelled["values"], json!({}));

    // Hidden field supplied -> rejected.
    assert!(
        form_result_frame(
            &form,
            "submit",
            obj(json!({"status": "green", "severity": 2}))?
        )
        .is_err()
    );
    // Out of bounds / wrong type / missing required / unknown action -> rejected.
    assert!(
        form_result_frame(
            &form,
            "submit",
            obj(json!({"status": "blocked", "severity": 9}))?
        )
        .is_err()
    );
    assert!(
        form_result_frame(
            &form,
            "submit",
            obj(json!({"status": "blocked", "severity": "3"}))?
        )
        .is_err()
    );
    assert!(form_result_frame(&form, "submit", obj(json!({"status": "blocked"}))?).is_err());
    assert!(form_result_frame(&form, "unknown", Map::new()).is_err());

    // Form without presentation_token -> rejected.
    let mut tokenless = form;
    tokenless.presentation_token = None;
    assert!(form_result_frame(&tokenless, "dismiss", Map::new()).is_err());
    Ok(())
}

#[test]
fn form_status_parsing_and_all_notice_variants() -> Result<()> {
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
        "reason": "stale token",
        "presentation_token": TOKEN_2,
    }))?;
    assert_eq!(
        retry_reason.notice(),
        "form not accepted: stale token; try again"
    );

    let retry_plain = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "presentation_token": TOKEN_2,
    }))?;
    assert_eq!(retry_plain.notice(), "form not accepted; try again");

    let closed_error = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
        "error": "expired",
    }))?;
    assert_eq!(closed_error.reason.as_deref(), Some("expired"));
    assert_eq!(closed_error.notice(), "form closed: expired");

    let closed_plain = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "checkin",
        "ok": false,
    }))?;
    assert_eq!(closed_plain.notice(), "form closed by the host");

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "checkin"})).is_err());
    Ok(())
}

#[test]
fn form_tracker_reissue_accept_and_ignore_rules() -> Result<()> {
    let view1 = sample_surface(TOKEN_1);
    let mut tracker = FormTracker::default();
    assert!(tracker.active(None).is_none());

    // Unsolicited settlement before any answer is ignored.
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    let initial = tracker
        .active(Some(&view1))
        .context("initial active form")?;
    assert!(!initial.pending);

    // Malformed answered frame is ignored.
    tracker.answered(&json!({"form_id": "checkin"}), Some(&view1));
    assert!(!tracker.active(Some(&view1)).context("still idle")?.pending);

    // Send first answer -> pending.
    let first = form_result_frame(&initial.form, "submit", obj(json!({"status": "green"}))?)?;
    tracker.answered(&first, Some(&view1));
    let pending = tracker.active(Some(&view1)).context("pending form")?;
    assert!(pending.pending);

    // ActiveForm flattens FormSurface alongside pending flag.
    let serialized = serde_json::to_value(&pending)?;
    assert_eq!(serialized["form_id"], "checkin");
    assert_eq!(serialized["pending"], true);

    // Settlement for a different form_id is ignored.
    tracker.settle(&FormStatus {
        form_id: "other-form".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(
        tracker
            .active(Some(&view1))
            .context("still pending")?
            .pending
    );

    // Rejection with fresh token reissues under TOKEN_2.
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("retry".to_owned()),
        presentation_token: Some(TOKEN_2.to_owned()),
    });
    let reissued = tracker.active(Some(&view1)).context("reissued form")?;
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_2));

    // Answer under TOKEN_2 then close via rejection without token.
    let second = form_result_frame(&reissued.form, "dismiss", Map::new())?;
    assert_eq!(second["presentation_token"], TOKEN_2);
    tracker.answered(&second, Some(&view1));
    assert!(
        tracker
            .active(Some(&view1))
            .context("pending second")?
            .pending
    );

    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view1)).is_none());

    // New view presentation with TOKEN_3 starts afresh.
    let view3 = sample_surface(TOKEN_3);
    let fresh = tracker.active(Some(&view3)).context("fresh presentation")?;
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_3));
    Ok(())
}
