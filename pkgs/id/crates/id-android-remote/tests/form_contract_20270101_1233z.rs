//! Integration contract tests for `id_android_remote::form` (#29878).
//!
//! Strictly additive verification covering `presented_form` token gating,
//! `form_result_frame` cancel stripping and validation, `FormStatus` parsing
//! and notice strings across all branches, and `FormTracker` state transitions.

use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOK_A: &str = "11111111111111111111111111111111";
const TOK_B: &str = "22222222222222222222222222222222";
const TOK_C: &str = "33333333333333333333333333333333";

fn sample_surface(token: &str) -> Value {
    json!({
        "kind": "form",
        "version": 1,
        "form_id": "checkin",
        "presentation_token": token,
        "title": "Daily check-in",
        "fields": [
            {"kind": "choice", "id": "mood", "label": "Mood", "required": true, "options": ["ok", "low"]},
            {"kind": "number", "id": "score", "label": "Score", "required": true, "min": 1, "max": 5},
        ],
        "branches": [{"field_id": "score", "depends_on": "mood", "equals": "ok"}],
        "actions": [
            {"id": "submit", "label": "Submit"},
            {"id": "cancel", "label": "Skip", "kind": "cancel"},
        ],
    })
}

fn to_map(val: Value) -> Map<String, Value> {
    val.as_object().cloned().unwrap_or_default()
}

#[test]
fn presented_form_requires_valid_form_and_presentation_token() {
    let valid = sample_surface(TOK_A);
    assert!(presented_form(&valid).is_some());

    let mut no_tok = valid;
    if let Some(obj) = no_tok.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&no_tok).is_none());
    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hello"})).is_none());
}

#[test]
fn form_status_notice_covers_all_five_outcomes_and_error_fallback() {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status", "form_id": "checkin", "ok": true,
    }));
    assert!(accepted.is_ok());
    if let Ok(st) = accepted {
        assert_eq!(st.notice(), "form accepted");
    }

    let retry_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status", "form_id": "checkin", "ok": false,
        "reason": "stale", "presentation_token": TOK_B,
    }));
    assert!(retry_reason.is_ok());
    if let Ok(st) = retry_reason {
        assert_eq!(st.notice(), "form not accepted: stale; try again");
    }

    let retry_bare = FormStatus::from_frame(&json!({
        "type": "form_result_status", "form_id": "checkin", "ok": false,
        "presentation_token": TOK_B,
    }));
    assert!(retry_bare.is_ok());
    if let Ok(st) = retry_bare {
        assert_eq!(st.notice(), "form not accepted; try again");
    }

    let closed_error = FormStatus::from_frame(&json!({
        "type": "form_result_status", "form_id": "checkin", "ok": false, "error": "expired",
    }));
    assert!(closed_error.is_ok());
    if let Ok(st) = closed_error {
        assert_eq!(st.notice(), "form closed: expired");
    }

    let closed_bare = FormStatus::from_frame(&json!({
        "type": "form_result_status", "form_id": "checkin", "ok": false,
    }));
    assert!(closed_bare.is_ok());
    if let Ok(st) = closed_bare {
        assert_eq!(st.notice(), "form closed by the host");
    }

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "checkin"})).is_err());
}

#[test]
fn form_result_frame_strips_cancel_values_and_rejects_unknown_action() {
    let form = presented_form(&sample_surface(TOK_A));
    assert!(form.is_some());
    if let Some(f) = form {
        let cancel = form_result_frame(&f, "cancel", to_map(json!({"mood": "ok", "score": 3})));
        assert!(cancel.is_ok());
        if let Ok(frame) = cancel {
            assert_eq!(frame["type"], "form_result");
            assert_eq!(frame["values"], json!({}));
        }
        assert!(form_result_frame(&f, "unknown", Map::new()).is_err());
        assert!(
            form_result_frame(&f, "submit", to_map(json!({"mood": "low", "score": 2}))).is_err()
        );
        assert!(
            form_result_frame(&f, "submit", to_map(json!({"mood": "ok", "score": 9}))).is_err()
        );
    }
}

#[test]
fn form_tracker_reissues_token_ignores_foreign_reply_and_resets_on_new_token() {
    let view = sample_surface(TOK_A);
    let mut tracker = FormTracker::default();
    let initial = tracker.active(Some(&view));
    assert!(initial.as_ref().is_some_and(|a| !a.pending));

    if let Some(active) = initial {
        let first = form_result_frame(&active.form, "submit", to_map(json!({"mood": "low"})));
        assert!(first.is_ok());
        if let Ok(frame) = first {
            tracker.answered(&frame, Some(&view));
        }
    }
    assert!(
        tracker
            .active(Some(&view))
            .as_ref()
            .is_some_and(|a| a.pending)
    );

    tracker.settle(&FormStatus {
        form_id: "other-form".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(
        tracker
            .active(Some(&view))
            .as_ref()
            .is_some_and(|a| a.pending)
    );

    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: false,
        reason: Some("retry".to_owned()),
        presentation_token: Some(TOK_B.to_owned()),
    });
    let reissued = tracker.active(Some(&view));
    assert!(reissued.as_ref().is_some_and(|a| !a.pending));
    assert_eq!(
        reissued
            .as_ref()
            .and_then(|a| a.form.presentation_token.as_deref()),
        Some(TOK_B)
    );

    if let Some(active) = reissued {
        let second = form_result_frame(&active.form, "submit", to_map(json!({"mood": "low"})));
        assert!(second.is_ok());
        if let Ok(frame) = second {
            tracker.answered(&frame, Some(&view));
        }
    }
    tracker.settle(&FormStatus {
        form_id: "checkin".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&view)).is_none());

    let fresh = tracker.active(Some(&sample_surface(TOK_C)));
    assert!(fresh.as_ref().is_some_and(|a| !a.pending));
    assert_eq!(
        fresh
            .as_ref()
            .and_then(|a| a.form.presentation_token.as_deref()),
        Some(TOK_C)
    );
}
