//! Integration regression tests for `id_android_remote::form` (#29878).
//!
//! Exercises `presented_form`, `form_result_frame`, `FormStatus`, and
//! `FormTracker` across presentation token pinning, cancel value stripping,
//! host rejection token reissuance, out-of-band reply ignoring, and new
//! presentation resets.

use id_android_remote::form::{
    FormStatus, FormTracker, form_result_frame, presented_form,
};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";

fn rsvp_surface(token: &str) -> Value {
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
                "options": ["yes", "no"]
            },
            {
                "kind": "number",
                "id": "guests",
                "label": "Guests",
                "required": true,
                "min": 0,
                "max": 4
            },
            {
                "kind": "confirm",
                "id": "remind",
                "label": "Remind me",
                "required": false
            }
        ],
        "branches": [
            {
                "field_id": "guests",
                "depends_on": "answer",
                "equals": "yes"
            }
        ],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"}
        ]
    })
}

fn object_map(val: Value) -> Map<String, Value> {
    match val {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[test]
fn presented_form_requires_token_and_valid_form_surface() {
    let valid = rsvp_surface(TOKEN_A);
    let presented = presented_form(&valid);
    assert!(presented.is_some());
    if let Some(form) = presented {
        assert_eq!(form.form_id, "rsvp");
        assert_eq!(form.presentation_token.as_deref(), Some(TOKEN_A));
        assert_eq!(form.fields.len(), 3);
    }

    let mut missing_token = rsvp_surface(TOKEN_A);
    if let Some(obj) = missing_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&missing_token).is_none());
    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hello"})).is_none());
}

#[test]
fn form_result_frame_strips_values_on_cancel_and_rejects_invalid_inputs() {
    let Some(form) = presented_form(&rsvp_surface(TOKEN_A)) else {
        assert!(false, "expected valid form surface");
        return;
    };

    // Cancel action must strip any collected values so nothing leaks to host.
    let cancel = form_result_frame(
        &form,
        "skip",
        object_map(json!({"answer": "yes", "guests": 2, "remind": true})),
    );
    assert!(cancel.is_ok());
    if let Ok(frame) = cancel {
        assert_eq!(frame["type"], "form_result");
        assert_eq!(frame["action"], "skip");
        assert_eq!(frame["presentation_token"], TOKEN_A);
        assert_eq!(frame["values"], json!({}));
    }

    // Valid submit passes shell contract.
    let submit = form_result_frame(
        &form,
        "send",
        object_map(json!({"answer": "yes", "guests": 3, "remind": false})),
    );
    assert!(submit.is_ok());
    if let Ok(frame) = submit {
        assert_eq!(frame["type"], "form_result");
        assert_eq!(frame["form_id"], "rsvp");
        assert_eq!(frame["values"]["guests"], 3);
    }

    // Branch-hidden field, out-of-range number, and undeclared action stay local.
    assert!(
        form_result_frame(
            &form,
            "send",
            object_map(json!({"answer": "no", "guests": 1}))
        )
        .is_err()
    );
    assert!(
        form_result_frame(
            &form,
            "send",
            object_map(json!({"answer": "yes", "guests": 99}))
        )
        .is_err()
    );
    assert!(
        form_result_frame(
            &form,
            "unknown_action",
            object_map(json!({"answer": "no"}))
        )
        .is_err()
    );
}

#[test]
fn form_status_parses_reason_or_error_and_formats_notices() {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": true
    }));
    assert!(accepted.is_ok());
    if let Ok(status) = accepted {
        assert_eq!(status.notice(), "form accepted");
    }

    let retry_with_error = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": false,
        "error": "stale count",
        "presentation_token": TOKEN_B
    }));
    assert!(retry_with_error.is_ok());
    if let Ok(status) = retry_with_error {
        assert_eq!(status.reason.as_deref(), Some("stale count"));
        assert_eq!(status.presentation_token.as_deref(), Some(TOKEN_B));
        assert_eq!(status.notice(), "form not accepted: stale count; try again");
    }

    let retry_no_reason = FormStatus {
        form_id: String::from("rsvp"),
        ok: false,
        reason: None,
        presentation_token: Some(String::from(TOKEN_B)),
    };
    assert_eq!(retry_no_reason.notice(), "form not accepted; try again");

    let closed_with_reason = FormStatus {
        form_id: String::from("rsvp"),
        ok: false,
        reason: Some(String::from("window closed")),
        presentation_token: None,
    };
    assert_eq!(closed_with_reason.notice(), "form closed: window closed");

    let closed_plain = FormStatus {
        form_id: String::from("rsvp"),
        ok: false,
        reason: None,
        presentation_token: None,
    };
    assert_eq!(closed_plain.notice(), "form closed by the host");

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "rsvp"})).is_err());
}

#[test]
fn form_tracker_handles_reissue_mismatch_close_and_fresh_presentation() {
    let view_a = rsvp_surface(TOKEN_A);
    let view_c = rsvp_surface(TOKEN_C);
    let mut tracker = FormTracker::default();

    // Initially active and not pending.
    let initial = tracker.active(Some(&view_a));
    assert!(initial.is_some());
    if let Some(active) = initial {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_A));
    }

    // Settling before any answer is sent is ignored.
    tracker.settle(&FormStatus {
        form_id: String::from("rsvp"),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view_a)).is_some());

    // Mark answer sent under TOKEN_A -> pending.
    tracker.answered(
        &json!({
            "type": "form_result",
            "form_id": "rsvp",
            "presentation_token": TOKEN_A,
            "action": "send",
            "values": {"answer": "no"}
        }),
        Some(&view_a),
    );
    if let Some(active) = tracker.active(Some(&view_a)) {
        assert!(active.pending);
    } else {
        assert!(false, "form must stay active while pending");
    }

    // Reply for an unrelated form must be ignored.
    tracker.settle(&FormStatus {
        form_id: String::from("other"),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    if let Some(active) = tracker.active(Some(&view_a)) {
        assert!(active.pending);
    } else {
        assert!(false, "unrelated reply must not close active form");
    }

    // Rejection with fresh TOKEN_B reissues the form under TOKEN_B (not pending).
    tracker.settle(&FormStatus {
        form_id: String::from("rsvp"),
        ok: false,
        reason: Some(String::from("try again")),
        presentation_token: Some(String::from(TOKEN_B)),
    });
    if let Some(active) = tracker.active(Some(&view_a)) {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_B));
    } else {
        assert!(false, "reissued form must remain active");
    }

    // Re-answering under TOKEN_B returns to pending, then acceptance closes it.
    tracker.answered(
        &json!({
            "type": "form_result",
            "form_id": "rsvp",
            "presentation_token": TOKEN_B,
            "action": "send",
            "values": {"answer": "no"}
        }),
        Some(&view_a),
    );
    tracker.settle(&FormStatus {
        form_id: String::from("rsvp"),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view_a)).is_none());

    // A brand-new view presentation carrying TOKEN_C starts fresh.
    let fresh = tracker.active(Some(&view_c));
    assert!(fresh.is_some());
    if let Some(active) = fresh {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_C));
    }
}
