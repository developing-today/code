//! Integration contract tests for `id_android_remote::form` (Refs #1831, #29878).
//!
//! Locks `FormStatus::from_frame` parsing (including `reason` / `error`
//! fallback), `FormStatus::notice` formatting across all five branches, and
//! `presented_form` rejection of non-form surfaces.

use id_android_remote::form::{FormStatus, presented_form};
use serde_json::json;

#[test]
fn form_status_from_frame_reads_fields_and_falls_back_to_error() {
    let accepted = FormStatus::from_frame(&json!({
        "form_id": "login",
        "ok": true
    }));
    assert_eq!(
        accepted.ok(),
        Some(FormStatus {
            form_id: "login".to_owned(),
            ok: true,
            reason: None,
            presentation_token: None,
        })
    );

    let with_error = FormStatus::from_frame(&json!({
        "form_id": "login",
        "ok": false,
        "error": "bad password",
        "presentation_token": "tok-2"
    }));
    assert_eq!(
        with_error.ok(),
        Some(FormStatus {
            form_id: "login".to_owned(),
            ok: false,
            reason: Some("bad password".to_owned()),
            presentation_token: Some("tok-2".to_owned()),
        })
    );

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "login"})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "login", "ok": "yes"})).is_err());
}

#[test]
fn form_status_notice_covers_all_five_branches() {
    let accepted = FormStatus {
        form_id: "f1".to_owned(),
        ok: true,
        reason: None,
        presentation_token: None,
    };
    assert_eq!(accepted.notice(), "form accepted");

    let retry_with_reason = FormStatus {
        form_id: "f1".to_owned(),
        ok: false,
        reason: Some("invalid code".to_owned()),
        presentation_token: Some("tok-new".to_owned()),
    };
    assert_eq!(
        retry_with_reason.notice(),
        "form not accepted: invalid code; try again"
    );

    let retry_no_reason = FormStatus {
        form_id: "f1".to_owned(),
        ok: false,
        reason: None,
        presentation_token: Some("tok-new".to_owned()),
    };
    assert_eq!(retry_no_reason.notice(), "form not accepted; try again");

    let closed_with_reason = FormStatus {
        form_id: "f1".to_owned(),
        ok: false,
        reason: Some("expired".to_owned()),
        presentation_token: None,
    };
    assert_eq!(closed_with_reason.notice(), "form closed: expired");

    let closed_no_reason = FormStatus {
        form_id: "f1".to_owned(),
        ok: false,
        reason: None,
        presentation_token: None,
    };
    assert_eq!(closed_no_reason.notice(), "form closed by the host");
}

#[test]
fn presented_form_rejects_non_form_and_empty_surfaces() {
    assert!(presented_form(&json!({})).is_none());
    assert!(presented_form(&json!({"kind": "records", "rows": []})).is_none());
    assert!(presented_form(&json!("not-a-surface")).is_none());
}
