//! Integration tests for `id_android_remote::form` (Refs #29878).
//!
//! Verifies `presented_form` token requirements, `form_result_frame` submit /
//! cancel / branch validation, `FormStatus::from_frame` and all five `notice`
//! variants, and `FormTracker` pending / reissued / closed / fresh-token flows.

use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";

fn rsvp_surface(token: Option<&str>) -> Value {
    let mut obj = json!({
        "kind": "form",
        "version": 1,
        "form_id": "rsvp",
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
        "branches": [{"field_id": "guests", "depends_on": "answer", "equals": "yes"}],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"}
        ]
    });
    if let Some(tok) = token {
        if let Some(map) = obj.as_object_mut() {
            map.insert("presentation_token".to_string(), json!(tok));
        }
    }
    obj
}

fn to_map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[test]
fn presented_form_requires_valid_form_surface_with_presentation_token() {
    let with_token = rsvp_surface(Some(TOKEN_A));
    match presented_form(&with_token) {
        Some(form) => {
            assert_eq!(form.form_id, "rsvp");
            assert_eq!(form.presentation_token.as_deref(), Some(TOKEN_A));
            assert_eq!(form.fields.len(), 3);
        }
        None => assert!(false, "valid form/1 surface with token must be presented"),
    }

    // Missing presentation token or non-form surface yields None.
    assert!(presented_form(&rsvp_surface(None)).is_none());
    assert!(presented_form(&json!({"kind": "not_a_form", "version": 1})).is_none());
}

#[test]
fn form_result_frame_validates_submit_branches_and_clears_values_on_cancel() {
    let surface = rsvp_surface(Some(TOKEN_A));
    let Some(form) = presented_form(&surface) else {
        assert!(false, "expected presented form");
        return;
    };

    // Valid submit with active branch ("yes" -> guests required).
    match form_result_frame(
        &form,
        "send",
        to_map(json!({"answer": "yes", "guests": 2, "remind": true})),
    ) {
        Ok(frame) => {
            assert_eq!(frame["type"], json!("form_result"));
            assert_eq!(frame["form_id"], json!("rsvp"));
            assert_eq!(frame["presentation_token"], json!(TOKEN_A));
            assert_eq!(frame["action"], json!("send"));
            assert_eq!(frame["values"]["guests"], json!(2));
        }
        Err(err) => assert!(false, "valid submit should succeed: {err}"),
    }

    // Cancel action drops any collected values and succeeds even with invalid/incomplete values.
    match form_result_frame(&form, "skip", to_map(json!({"answer": "invalid"}))) {
        Ok(frame) => {
            assert_eq!(frame["action"], json!("skip"));
            assert_eq!(frame["values"], json!({}));
        }
        Err(err) => assert!(
            false,
            "cancel action should clear values and succeed: {err}"
        ),
    }

    // Undeclared action, missing required branched field, or out-of-range number fail locally.
    assert!(form_result_frame(&form, "unknown_action", Map::new()).is_err());
    assert!(form_result_frame(&form, "send", to_map(json!({"answer": "yes"}))).is_err());
    assert!(
        form_result_frame(&form, "send", to_map(json!({"answer": "yes", "guests": 9}))).is_err()
    );
}

#[test]
fn form_status_parsing_and_all_five_notice_messages() {
    let ok_status = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": true
    }));
    match ok_status {
        Ok(st) => {
            assert!(st.ok);
            assert_eq!(st.notice(), "form accepted");
        }
        Err(err) => assert!(false, "ok status parse failed: {err}"),
    }

    // Reason falls back to `error` when `reason` is absent.
    let retry_with_err = FormStatus::from_frame(&json!({
        "form_id": "rsvp",
        "ok": false,
        "error": "stale",
        "presentation_token": TOKEN_B
    }));
    match retry_with_err {
        Ok(st) => assert_eq!(st.notice(), "form not accepted: stale; try again"),
        Err(err) => assert!(false, "retry_with_err parse failed: {err}"),
    }

    let retry_no_reason = FormStatus {
        form_id: "rsvp".to_string(),
        ok: false,
        reason: None,
        presentation_token: Some(TOKEN_B.to_string()),
    };
    assert_eq!(retry_no_reason.notice(), "form not accepted; try again");

    let closed_with_reason = FormStatus {
        form_id: "rsvp".to_string(),
        ok: false,
        reason: Some("expired".to_string()),
        presentation_token: None,
    };
    assert_eq!(closed_with_reason.notice(), "form closed: expired");

    let closed_no_reason = FormStatus {
        form_id: "rsvp".to_string(),
        ok: false,
        reason: None,
        presentation_token: None,
    };
    assert_eq!(closed_no_reason.notice(), "form closed by the host");

    // Missing form_id or ok flag fails.
    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "rsvp"})).is_err());
}

#[test]
fn form_tracker_lifecycle_pending_reissued_closed_and_new_presentation() {
    let surface_a = rsvp_surface(Some(TOKEN_A));
    let mut tracker = FormTracker::default();

    // Initially active and not pending.
    let Some(active) = tracker.active(Some(&surface_a)) else {
        assert!(false, "expected initial active form");
        return;
    };
    assert!(!active.pending);
    assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_A));

    // Recording an answer marks the presentation pending.
    let sent_a = json!({
        "type": "form_result",
        "form_id": "rsvp",
        "presentation_token": TOKEN_A,
        "action": "send",
        "values": {"answer": "no"}
    });
    tracker.answered(&sent_a, Some(&surface_a));
    let Some(pending_a) = tracker.active(Some(&surface_a)) else {
        assert!(false, "expected pending active form");
        return;
    };
    assert!(pending_a.pending);

    // Status for another form is ignored.
    tracker.settle(&FormStatus {
        form_id: "other-form".to_string(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&surface_a)).is_some_and(|a| a.pending));

    // Rejection with a fresh token reissues the form under TOKEN_B and clears pending.
    tracker.settle(&FormStatus {
        form_id: "rsvp".to_string(),
        ok: false,
        reason: Some("try again".to_string()),
        presentation_token: Some(TOKEN_B.to_string()),
    });
    let Some(reissued) = tracker.active(Some(&surface_a)) else {
        assert!(false, "expected reissued form");
        return;
    };
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_B));

    // Answering under TOKEN_B and settling ok=true closes the presentation.
    let sent_b = json!({
        "type": "form_result",
        "form_id": "rsvp",
        "presentation_token": TOKEN_B,
        "action": "send",
        "values": {"answer": "no"}
    });
    tracker.answered(&sent_b, Some(&surface_a));
    tracker.settle(&FormStatus {
        form_id: "rsvp".to_string(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&surface_a)).is_none());

    // A view carrying a brand-new token starts afresh.
    let surface_c = rsvp_surface(Some(TOKEN_C));
    let Some(fresh) = tracker.active(Some(&surface_c)) else {
        assert!(false, "expected new presentation under TOKEN_C");
        return;
    };
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_C));
}
