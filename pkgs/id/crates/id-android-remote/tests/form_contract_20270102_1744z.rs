//! Contract tests for `id_android_remote::form` (#29878, #1831).
//!
//! Verifies `presented_form` token validation, `form_result_frame` submit and
//! cancel semantics, `FormStatus::from_frame` and `notice` variants, and
//! `FormTracker` pending/reissued/closed/new-presentation state transitions.

use anyhow::{Result, anyhow};
use id_android_remote::{
    check_client_frame,
    form::{FormStatus, FormTracker, form_result_frame, presented_form},
};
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
                "options": ["yes", "no"],
            },
            {
                "kind": "number",
                "id": "guests",
                "label": "Guests",
                "required": true,
                "min": 0,
                "max": 4,
            },
            {
                "kind": "confirm",
                "id": "remind",
                "label": "Remind me",
                "required": false,
            },
        ],
        "branches": [
            {
                "field_id": "guests",
                "depends_on": "answer",
                "equals": "yes",
            }
        ],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"},
        ],
    })
}

fn to_map(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("expected JSON object"))
}

#[test]
fn presented_form_requires_valid_form_and_presentation_token() {
    let valid = sample_surface(TOKEN_A);
    let form = presented_form(&valid);
    assert!(form.is_some());

    let mut no_token = sample_surface(TOKEN_A);
    if let Some(obj) = no_token.as_object_mut() {
        obj.remove("presentation_token");
    }
    assert!(presented_form(&no_token).is_none());
    assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hi"})).is_none());
    assert!(presented_form(&json!({"kind": "form", "version": 99})).is_none());
}

#[test]
fn form_result_frame_validates_submit_and_clears_values_on_cancel() -> Result<()> {
    let form = presented_form(&sample_surface(TOKEN_A))
        .ok_or_else(|| anyhow!("valid form surface must parse"))?;

    let submit = form_result_frame(
        &form,
        "send",
        to_map(json!({"answer": "yes", "guests": 2, "remind": true}))?,
    )?;
    assert_eq!(submit["type"], "form_result");
    assert_eq!(submit["form_id"], "rsvp");
    assert_eq!(submit["presentation_token"], TOKEN_A);
    assert_eq!(submit["action"], "send");
    assert_eq!(submit["values"]["guests"], 2);
    assert_eq!(check_client_frame(&submit)?, "form_result");

    let cancel = form_result_frame(
        &form,
        "skip",
        to_map(json!({"answer": "yes", "guests": 999}))?,
    )?;
    assert_eq!(cancel["action"], "skip");
    assert_eq!(cancel["values"], json!({}));
    assert_eq!(check_client_frame(&cancel)?, "form_result");

    assert!(form_result_frame(&form, "undeclared", Map::new()).is_err());
    assert!(
        form_result_frame(
            &form,
            "send",
            to_map(json!({"answer": "yes", "guests": 99}))?
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn form_status_from_frame_and_all_notice_variants_match_contract() -> Result<()> {
    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": true,
    }))?;
    assert_eq!(accepted.notice(), "form accepted");
    assert_eq!(
        serde_json::to_value(&accepted)?,
        json!({"form_id": "rsvp", "ok": true})
    );

    let reissued_reason = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": false,
        "reason": "stale",
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(
        reissued_reason.notice(),
        "form not accepted: stale; try again"
    );

    let reissued_bare = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": false,
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(reissued_bare.notice(), "form not accepted; try again");

    let closed_error = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": false,
        "error": "expired",
    }))?;
    assert_eq!(closed_error.reason.as_deref(), Some("expired"));
    assert_eq!(closed_error.notice(), "form closed: expired");

    let closed_bare = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "rsvp",
        "ok": false,
    }))?;
    assert_eq!(closed_bare.notice(), "form closed by the host");

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "rsvp"})).is_err());
    Ok(())
}

#[test]
fn form_tracker_folds_pending_reissued_closed_and_new_presentation() -> Result<()> {
    let surface_a = sample_surface(TOKEN_A);
    let surface_c = sample_surface(TOKEN_C);
    let mut tracker = FormTracker::default();

    let initial = tracker
        .active(Some(&surface_a))
        .ok_or_else(|| anyhow!("initial form must be active"))?;
    assert!(!initial.pending);
    assert_eq!(initial.form.presentation_token.as_deref(), Some(TOKEN_A));

    let answer_a = form_result_frame(
        &initial.form,
        "send",
        to_map(json!({"answer": "no"}))?,
    )?;
    tracker.answered(&answer_a, Some(&surface_a));

    let pending = tracker
        .active(Some(&surface_a))
        .ok_or_else(|| anyhow!("pending form must remain active"))?;
    assert!(pending.pending);

    tracker.settle(&FormStatus {
        form_id: "other-form".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(
        tracker
            .active(Some(&surface_a))
            .is_some_and(|active| active.pending)
    );

    tracker.settle(&FormStatus {
        form_id: "rsvp".to_owned(),
        ok: false,
        reason: Some("stale".to_owned()),
        presentation_token: Some(TOKEN_B.to_owned()),
    });
    let reissued = tracker
        .active(Some(&surface_a))
        .ok_or_else(|| anyhow!("reissued form must remain active"))?;
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_B));

    let answer_b = form_result_frame(
        &reissued.form,
        "skip",
        Map::new(),
    )?;
    tracker.answered(&answer_b, Some(&surface_a));
    tracker.settle(&FormStatus {
        form_id: "rsvp".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    });
    assert!(tracker.active(Some(&surface_a)).is_none());

    let fresh = tracker
        .active(Some(&surface_c))
        .ok_or_else(|| anyhow!("new presentation token must reset tracker"))?;
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_C));
    Ok(())
}
