//! Contract tests for `id_android_remote::form` (Refs #29878).
//!
//! Covers `presented_form` token/schema gating, `form_result_frame` local
//! validation and cancel value-stripping, `FormStatus::from_frame` + `notice`
//! across all 5 reply shapes, and `FormTracker` pending/reissue/close transitions.

use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_1: &str = "11111111111111111111111111111111";
const TOKEN_2: &str = "22222222222222222222222222222222";
const TOKEN_3: &str = "33333333333333333333333333333333";

fn sample_surface(token: &str) -> Value {
    json!({
        "kind": "form",
        "version": 1,
        "form_id": "deploy-confirm",
        "presentation_token": token,
        "title": "Confirm rollout",
        "fields": [
            {"kind": "choice", "id": "mode", "label": "Mode", "required": true,
             "options": ["canary", "skip"]},
            {"kind": "number", "id": "percent", "label": "Percent", "required": true,
             "min": 1, "max": 100},
            {"kind": "confirm", "id": "notify", "label": "Notify", "required": false},
        ],
        "branches": [{"field_id": "percent", "depends_on": "mode", "equals": "canary"}],
        "actions": [
            {"id": "submit", "label": "Deploy"},
            {"id": "cancel", "label": "Cancel", "kind": "cancel"},
        ],
    })
}

fn map_from(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[test]
fn presented_form_requires_valid_form_surface_with_presentation_token() {
    let valid = sample_surface(TOKEN_1);
    let parsed = presented_form(&valid);
    assert!(parsed.is_some());
    if let Some(form) = parsed {
        assert_eq!(form.form_id, "deploy-confirm");
        assert_eq!(form.presentation_token.as_deref(), Some(TOKEN_1));
    }

    let mut without_token = sample_surface(TOKEN_1);
    if let Some(obj) = without_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&without_token).is_none());
    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hello"})).is_none());
    assert!(presented_form(&json!({"kind": "form", "version": 99})).is_none());
}

#[test]
fn form_result_frame_validates_locally_and_strips_values_on_cancel() {
    let parsed = presented_form(&sample_surface(TOKEN_1));
    assert!(parsed.is_some());
    let Some(form) = parsed else {
        return;
    };

    let ok_submit = form_result_frame(
        &form,
        "submit",
        map_from(json!({"mode": "canary", "percent": 25, "notify": true})),
    );
    assert!(ok_submit.is_ok());
    if let Ok(frame) = ok_submit {
        assert_eq!(frame["type"], "form_result");
        assert_eq!(frame["form_id"], "deploy-confirm");
        assert_eq!(frame["presentation_token"], TOKEN_1);
        assert_eq!(frame["action"], "submit");
        assert_eq!(frame["values"]["percent"], 25);
    }

    // Cancel clears collected values regardless of what the caller passed.
    let ok_cancel = form_result_frame(
        &form,
        "cancel",
        map_from(json!({"mode": "canary", "percent": 50})),
    );
    assert!(ok_cancel.is_ok());
    if let Ok(frame) = ok_cancel {
        assert_eq!(frame["action"], "cancel");
        assert_eq!(frame["values"], json!({}));
    }

    // Invalid action, hidden branch field, out-of-range number, and missing required field stay local.
    assert!(form_result_frame(&form, "nonexistent", Map::new()).is_err());
    assert!(
        form_result_frame(
            &form,
            "submit",
            map_from(json!({"mode": "skip", "percent": 10}))
        )
        .is_err()
    );
    assert!(
        form_result_frame(
            &form,
            "submit",
            map_from(json!({"mode": "canary", "percent": 101}))
        )
        .is_err()
    );
    assert!(form_result_frame(&form, "submit", map_from(json!({"mode": "canary"}))).is_err());
}

#[test]
fn form_status_from_frame_and_notice_cover_all_five_outcomes() {
    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "deploy-confirm"})).is_err());

    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "deploy-confirm",
        "ok": true,
    }));
    assert!(accepted.is_ok());
    if let Ok(s) = accepted {
        assert_eq!(s.notice(), "form accepted");
    }

    let retry_with_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "deploy-confirm",
        "ok": false,
        "reason": "stale token",
        "presentation_token": TOKEN_2,
    }));
    assert!(retry_with_reason.is_ok());
    if let Ok(s) = retry_with_reason {
        assert_eq!(s.notice(), "form not accepted: stale token; try again");
    }

    let retry_without_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "deploy-confirm",
        "ok": false,
        "presentation_token": TOKEN_2,
    }));
    assert!(retry_without_reason.is_ok());
    if let Ok(s) = retry_without_reason {
        assert_eq!(s.notice(), "form not accepted; try again");
    }

    let closed_with_error_fallback = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "deploy-confirm",
        "ok": false,
        "error": "expired",
    }));
    assert!(closed_with_error_fallback.is_ok());
    if let Ok(s) = closed_with_error_fallback {
        assert_eq!(s.notice(), "form closed: expired");
    }

    let closed_plain = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "deploy-confirm",
        "ok": false,
    }));
    assert!(closed_plain.is_ok());
    if let Ok(s) = closed_plain {
        assert_eq!(s.notice(), "form closed by the host");
    }
}

#[test]
fn form_tracker_handles_pending_reissue_accept_and_fresh_presentation() {
    let view = sample_surface(TOKEN_1);
    let mut tracker = FormTracker::default();
    assert!(tracker.active(None).is_none());

    // Idle settle is a no-op.
    tracker.settle(&FormStatus {
        form_id: "deploy-confirm".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });

    let initial = tracker.active(Some(&view));
    assert!(initial.is_some());
    let Some(first_active) = initial else {
        return;
    };
    assert!(!first_active.pending);

    let first_frame = form_result_frame(
        &first_active.form,
        "submit",
        map_from(json!({"mode": "skip"})),
    );
    assert!(first_frame.is_ok());
    let Ok(frame1) = first_frame else {
        return;
    };
    tracker.answered(&frame1, Some(&view));
    assert!(matches!(tracker.active(Some(&view)), Some(a) if a.pending));

    // Unrelated form status does not disturb pending state.
    tracker.settle(&FormStatus {
        form_id: "other-form".to_owned(),
        ok: false,
        reason: Some("ignored".to_owned()),
        presentation_token: None,
    });
    assert!(matches!(tracker.active(Some(&view)), Some(a) if a.pending));

    // Rejection with fresh token reissues under TOKEN_2.
    tracker.settle(&FormStatus {
        form_id: "deploy-confirm".to_owned(),
        ok: false,
        reason: Some("retry".to_owned()),
        presentation_token: Some(TOKEN_2.to_owned()),
    });
    let reissued = tracker.active(Some(&view));
    assert!(reissued.is_some());
    let Some(second_active) = reissued else {
        return;
    };
    assert!(!second_active.pending);
    assert_eq!(
        second_active.form.presentation_token.as_deref(),
        Some(TOKEN_2)
    );

    let second_frame = form_result_frame(
        &second_active.form,
        "submit",
        map_from(json!({"mode": "skip"})),
    );
    assert!(second_frame.is_ok());
    let Ok(frame2) = second_frame else {
        return;
    };
    tracker.answered(&frame2, Some(&view));
    assert!(matches!(tracker.active(Some(&view)), Some(a) if a.pending));

    // Acceptance closes this presentation.
    tracker.settle(&FormStatus {
        form_id: "deploy-confirm".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view)).is_none());

    // A new view presentation token starts afresh.
    let fresh_view = sample_surface(TOKEN_3);
    assert!(matches!(
        tracker.active(Some(&fresh_view)),
        Some(a) if !a.pending && a.form.presentation_token.as_deref() == Some(TOKEN_3)
    ));
}
