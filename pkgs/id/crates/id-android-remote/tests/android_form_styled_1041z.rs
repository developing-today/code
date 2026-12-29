//! Additive integration tests for `id_android_remote::form` presentation parsing,
//! cancel-action value stripping, and `FormTracker` reissue/settle lifecycle.

use anyhow::{Result, bail};
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use serde_json::{Map, Value, json};

const TOKEN_1: &str = "11111111111111111111111111111111";
const TOKEN_2: &str = "22222222222222222222222222222222";
const TOKEN_3: &str = "33333333333333333333333333333333";

fn sample_surface(token: Option<&str>) -> Value {
    let mut obj = json!({
        "kind": "form",
        "version": 1,
        "form_id": "rsvp-1041z",
        "title": "Confirm Event",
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
            }
        ],
        "branches": [
            {"field_id": "guests", "depends_on": "answer", "equals": "yes"}
        ],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Skip", "kind": "cancel"}
        ]
    });
    if let Some(tok) = token
        && let Some(map) = obj.as_object_mut()
    {
        map.insert(
            "presentation_token".to_owned(),
            Value::String(tok.to_owned()),
        );
    }
    obj
}

#[test]
fn presented_form_requires_token_and_cancel_action_omits_collected_values() -> Result<()> {
    assert!(presented_form(&sample_surface(None)).is_none());
    assert!(presented_form(&json!({"kind": "text", "text": "hello"})).is_none());

    let surface = sample_surface(Some(TOKEN_1));
    let Some(form) = presented_form(&surface) else {
        bail!("expected valid presented form");
    };

    // Cancel action strips any pre-collected values and validates cleanly.
    let mut collected = Map::new();
    collected.insert("answer".to_owned(), json!("yes"));
    collected.insert("guests".to_owned(), json!(99));
    let cancel_frame = form_result_frame(&form, "skip", collected)?;
    assert_eq!(cancel_frame["type"], json!("form_result"));
    assert_eq!(cancel_frame["action"], json!("skip"));
    assert_eq!(cancel_frame["values"], json!({}));

    // Undeclared action is rejected locally before queueing.
    assert!(form_result_frame(&form, "unknown", Map::new()).is_err());
    Ok(())
}

#[test]
fn form_tracker_handles_pending_reissue_accept_and_fresh_presentation() -> Result<()> {
    let surface_1 = sample_surface(Some(TOKEN_1));
    let Some(form_1) = presented_form(&surface_1) else {
        bail!("expected form_1");
    };

    let mut tracker = FormTracker::default();
    let Some(initial) = tracker.active(Some(&surface_1)) else {
        bail!("expected active initial form");
    };
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_1));

    let mut vals = Map::new();
    vals.insert("answer".to_owned(), json!("no"));
    let frame_1 = form_result_frame(&form_1, "send", vals)?;
    tracker.answered(&frame_1, Some(&surface_1));

    let Some(pending) = tracker.active(Some(&surface_1)) else {
        bail!("expected pending form");
    };
    assert!(pending.pending);

    // Rejection with a fresh token re-presents the form under TOKEN_2 and clears pending.
    let reissue = FormStatus::from_frame(&json!({
        "form_id": "rsvp-1041z",
        "ok": false,
        "reason": "stale slot",
        "presentation_token": TOKEN_2,
    }))?;
    assert_eq!(reissue.notice(), "form not accepted: stale slot; try again");
    tracker.settle(&reissue);

    let Some(reissued) = tracker.active(Some(&surface_1)) else {
        bail!("expected reissued form");
    };
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_2));

    // Re-answering under TOKEN_2 and receiving ok=true closes the presentation.
    let frame_2 = form_result_frame(&reissued.form, "skip", Map::new())?;
    tracker.answered(&frame_2, Some(&surface_1));
    let accepted = FormStatus::from_frame(&json!({
        "form_id": "rsvp-1041z",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");
    tracker.settle(&accepted);
    assert!(tracker.active(Some(&surface_1)).is_none());

    // A new host view carrying TOKEN_3 starts afresh.
    let surface_3 = sample_surface(Some(TOKEN_3));
    let Some(fresh) = tracker.active(Some(&surface_3)) else {
        bail!("expected fresh presentation under TOKEN_3");
    };
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_3));
    Ok(())
}
