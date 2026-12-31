//! Parity integration tests for TUI shell form surface classification,
//! cancel-action resolution, and local answer validation.
//!
//! Refs #12818, #1071.

use id::world_presentation::{FormSurface, WorldSurface};
use id_tui_shell::form::{
    ANSWER_HINT, CANCEL, active, answer, cancel_action_id, has_active, has_cancel_action,
    is_answer, is_cancel,
};
use id_tui_shell::session::Session;
use serde_json::{Value, json};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn build_form(token: Option<&str>, actions: Value) -> Result<FormSurface, String> {
    let mut payload = json!({
        "kind": "form",
        "version": 1,
        "form_id": "confirm-join",
        "title": "Join Room",
        "fields": [
            {
                "kind": "text",
                "id": "nick",
                "label": "Nick",
                "required": true,
                "max_length": 32
            }
        ],
        "actions": actions
    });
    if let Some(tok) = token
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("presentation_token".to_owned(), json!(tok));
    }
    let surface: WorldSurface =
        serde_json::from_value(payload).map_err(|err| format!("parse form surface: {err}"))?;
    match surface {
        WorldSurface::Form(form) => Ok(form),
        _ => Err("expected form surface variant".to_owned()),
    }
}

#[test]
fn constants_and_fresh_session_have_no_active_form() {
    assert_eq!(CANCEL, "/cancel");
    assert!(ANSWER_HINT.contains("/cancel"));
    assert!(ANSWER_HINT.contains("action"));

    let session = Session::new();
    assert!(active(&session).is_none());
    assert!(!has_active(&session));
}

#[test]
fn is_cancel_and_is_answer_classify_trimmed_lines_consistently() {
    assert!(is_cancel("/cancel"));
    assert!(is_cancel("  /cancel\t\n"));
    assert!(!is_cancel("/cancel now"));
    assert!(!is_cancel(""));
    assert!(!is_cancel("   "));

    assert!(is_answer("/cancel"));
    assert!(is_answer("  /cancel  "));
    assert!(is_answer("{}"));
    assert!(is_answer(r#"  {"action":"submit","values":{}}  "#));
    assert!(!is_answer("hello {world}"));
    assert!(!is_answer("[/cancel]"));
    assert!(!is_answer(""));
}

#[test]
fn cancel_action_lookup_selects_first_declared_cancel_action() -> Result<(), String> {
    let multi_cancel = build_form(
        Some(TOKEN),
        json!([
            {"id": "submit", "label": "Send"},
            {"id": "abort_primary", "label": "Cancel", "kind": "cancel"},
            {"id": "abort_secondary", "label": "Dismiss", "kind": "cancel"}
        ]),
    )?;
    assert!(has_cancel_action(&multi_cancel));
    assert_eq!(cancel_action_id(&multi_cancel), Some("abort_primary"));

    let no_cancel = build_form(Some(TOKEN), json!([{"id": "submit", "label": "Send"}]))?;
    assert!(!has_cancel_action(&no_cancel));
    assert_eq!(cancel_action_id(&no_cancel), None);
    Ok(())
}

#[test]
fn valid_submit_answer_builds_contract_valid_form_result_frame() -> Result<(), String> {
    let form = build_form(
        Some(TOKEN),
        json!([
            {"id": "submit", "label": "Send"},
            {"id": "abort", "label": "Cancel", "kind": "cancel"}
        ]),
    )?;
    let frame = answer(&form, r#"  {"action":"submit","values":{"nick":"alice"}}  "#)?;
    assert_eq!(frame["type"], json!("form_result"));
    assert_eq!(frame["form_id"], json!("confirm-join"));
    assert_eq!(frame["presentation_token"], json!(TOKEN));
    assert_eq!(frame["action"], json!("submit"));
    assert_eq!(frame["values"], json!({"nick": "alice"}));
    Ok(())
}

#[test]
fn cancel_command_builds_cancel_frame_and_rejects_when_undeclared() -> Result<(), String> {
    let cancellable = build_form(
        Some(TOKEN),
        json!([
            {"id": "submit", "label": "Send"},
            {"id": "abort", "label": "Cancel", "kind": "cancel"}
        ]),
    )?;
    let frame = answer(&cancellable, "  /cancel  ")?;
    assert_eq!(frame["type"], json!("form_result"));
    assert_eq!(frame["form_id"], json!("confirm-join"));
    assert_eq!(frame["presentation_token"], json!(TOKEN));
    assert_eq!(frame["action"], json!("abort"));
    assert_eq!(frame["values"], json!({}));

    let uncancellable = build_form(Some(TOKEN), json!([{"id": "submit", "label": "Send"}]))?;
    assert_eq!(
        answer(&uncancellable, "/cancel"),
        Err("this form has no cancel action".to_owned())
    );
    Ok(())
}

#[test]
fn answer_rejects_malformed_json_and_wrong_top_level_shape_locally() -> Result<(), String> {
    let form = build_form(
        Some(TOKEN),
        json!([{"id": "submit", "label": "Send"}]),
    )?;

    assert_eq!(
        answer(&form, "not json"),
        Err("enter a JSON object with action and values".to_owned())
    );
    assert_eq!(
        answer(&form, "[]"),
        Err("a form answer must be a JSON object".to_owned())
    );
    assert_eq!(
        answer(&form, "42"),
        Err("a form answer must be a JSON object".to_owned())
    );
    assert_eq!(
        answer(&form, r#"{"action":"submit"}"#),
        Err("a form answer has exactly action and values".to_owned())
    );
    assert_eq!(
        answer(&form, r#"{"action":"submit","values":{},"extra":1}"#),
        Err("a form answer has exactly action and values".to_owned())
    );
    assert_eq!(
        answer(&form, r#"{"action":123,"values":{}}"#),
        Err("the answer's action must be a string".to_owned())
    );
    assert_eq!(
        answer(&form, r#"{"action":"submit","values":[]}"#),
        Err("the answer's values must be an object".to_owned())
    );
    Ok(())
}

#[test]
fn answer_rejects_missing_presentation_token_before_validation() -> Result<(), String> {
    let form = build_form(
        None,
        json!([
            {"id": "submit", "label": "Send"},
            {"id": "abort", "label": "Cancel", "kind": "cancel"}
        ]),
    )?;
    assert_eq!(
        answer(&form, r#"{"action":"submit","values":{"nick":"alice"}}"#),
        Err("this form has no presentation token".to_owned())
    );
    assert_eq!(
        answer(&form, "/cancel"),
        Err("this form has no presentation token".to_owned())
    );
    Ok(())
}

#[test]
fn answer_enforces_field_validation_required_unknown_and_max_length() -> Result<(), String> {
    let form = build_form(
        Some(TOKEN),
        json!([{"id": "submit", "label": "Send"}]),
    )?;

    assert!(answer(&form, r#"{"action":"submit","values":{}}"#).is_err());
    assert!(answer(&form, r#"{"action":"unknown","values":{"nick":"alice"}}"#).is_err());
    assert!(
        answer(
            &form,
            r#"{"action":"submit","values":{"nick":"alice","bogus":1}}"#
        )
        .is_err()
    );

    let max_nick = "n".repeat(32);
    let ok_line = format!(r#"{{"action":"submit","values":{{"nick":"{max_nick}"}}}}"#);
    let ok_frame = answer(&form, &ok_line)?;
    assert_eq!(ok_frame["values"]["nick"], json!(max_nick));

    let too_long = "n".repeat(33);
    let bad_line = format!(r#"{{"action":"submit","values":{{"nick":"{too_long}"}}}}"#);
    assert!(answer(&form, &bad_line).is_err());
    Ok(())
}
