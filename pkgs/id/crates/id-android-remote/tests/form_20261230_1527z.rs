//! Integration tests for `id_android_remote::form` (#29878).

use id_android_remote::check_client_frame;
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";

fn sample_surface(token: &str) -> Value {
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
            {"field_id": "guests", "depends_on": "answer", "equals": "yes"}
        ],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"}
        ]
    })
}

#[test]
fn presented_form_and_form_result_frame_validate_submit_and_cancel() {
    let surface = sample_surface(TOKEN_A);
    let parsed = presented_form(&surface);
    assert!(parsed.is_some());

    if let Some(form) = parsed {
        assert_eq!(form.form_id, "rsvp");

        let mut submit_vals = Map::new();
        submit_vals.insert("answer".to_owned(), json!("no"));
        submit_vals.insert("remind".to_owned(), json!(true));

        let submit = form_result_frame(&form, "send", submit_vals);
        assert!(submit.is_ok());
        if let Ok(frame) = submit {
            assert_eq!(frame["type"], "form_result");
            assert_eq!(frame["form_id"], "rsvp");
            assert_eq!(frame["presentation_token"], TOKEN_A);
            assert_eq!(frame["action"], "send");
            assert_eq!(
                check_client_frame(&frame).ok().as_deref(),
                Some("form_result")
            );
        }

        // Cancel action strips any collected values.
        let mut junk_vals = Map::new();
        junk_vals.insert("answer".to_owned(), json!("yes"));
        let cancel = form_result_frame(&form, "skip", junk_vals);
        assert!(cancel.is_ok());
        if let Ok(frame) = cancel {
            assert_eq!(frame["action"], "skip");
            assert_eq!(frame["values"], json!({}));
        }

        // Undeclared action is refused locally.
        assert!(form_result_frame(&form, "unknown_action", Map::new()).is_err());
    }

    // Non-form surfaces return None.
    assert!(presented_form(&json!({"kind": "screen", "version": 1})).is_none());
}

#[test]
fn form_status_parsing_and_notice_messages_cover_all_branches() {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": true
    }));
    assert!(accepted.is_ok());
    if let Ok(st) = accepted {
        assert_eq!(st.notice(), "form accepted");
    }

    let retry_with_reason = FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: Some("stale".to_owned()),
        presentation_token: Some(TOKEN_B.to_owned()),
    };
    assert_eq!(
        retry_with_reason.notice(),
        "form not accepted: stale; try again"
    );

    let retry_no_reason = FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: None,
        presentation_token: Some(TOKEN_B.to_owned()),
    };
    assert_eq!(retry_no_reason.notice(), "form not accepted; try again");

    let closed_with_reason = FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: Some("expired".to_owned()),
        presentation_token: None,
    };
    assert_eq!(closed_with_reason.notice(), "form closed: expired");

    let closed_no_reason = FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: None,
        presentation_token: None,
    };
    assert_eq!(closed_no_reason.notice(), "form closed by the host");

    // Missing required fields fail cleanly.
    assert!(FormStatus::from_frame(&json!({"type": "form_result_status"})).is_err());
}

#[test]
fn form_tracker_handles_pending_reissue_close_and_fresh_presentation() {
    let surface_a = sample_surface(TOKEN_A);
    let mut tracker = FormTracker::default();

    let initial = tracker.active(Some(&surface_a));
    assert!(initial.is_some());
    if let Some(active) = initial {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_A));
    }

    // Sending an answer marks the presentation pending.
    let answer_a = json!({
        "type": "form_result",
        "form_id": "rsvp",
        "presentation_token": TOKEN_A,
        "action": "skip",
        "values": {}
    });
    tracker.answered(&answer_a, Some(&surface_a));
    assert_eq!(
        tracker.active(Some(&surface_a)).map(|a| a.pending),
        Some(true)
    );

    // Rejection with a fresh token reissues under TOKEN_B and clears pending.
    tracker.settle(&FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: Some("try again".to_owned()),
        presentation_token: Some(TOKEN_B.to_owned()),
    });
    let reissued = tracker.active(Some(&surface_a));
    assert!(reissued.is_some());
    if let Some(active) = reissued {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_B));
    }

    // Answering under TOKEN_B and receiving ok=true closes the presentation.
    let answer_b = json!({
        "type": "form_result",
        "form_id": "rsvp",
        "presentation_token": TOKEN_B,
        "action": "skip",
        "values": {}
    });
    tracker.answered(&answer_b, Some(&surface_a));
    tracker.settle(&FormStatus {
        form_id: "rsvp".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&surface_a)).is_none());

    // A brand-new presentation token starts afresh.
    let surface_c = sample_surface(TOKEN_C);
    let fresh = tracker.active(Some(&surface_c));
    assert!(fresh.is_some());
    if let Some(active) = fresh {
        assert!(!active.pending);
        assert_eq!(active.form.presentation_token.as_deref(), Some(TOKEN_C));
    }
}
