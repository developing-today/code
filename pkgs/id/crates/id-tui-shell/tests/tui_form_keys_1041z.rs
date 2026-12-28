//! Additive integration tests for `id_tui_shell::form` answer parsing,
//! `/cancel` command parity, and closed field-model validation.

use id::world_presentation::{FormSurface, WorldSurface};
use id_tui_shell::form::{
    ANSWER_HINT, CANCEL, answer, cancel_action_id, has_cancel_action, is_answer, is_cancel,
};
use serde_json::json;

const TOKEN: &str = "abcdef0123456789abcdef0123456789";

fn sample_form(with_cancel: bool) -> Result<FormSurface, String> {
    let actions = if with_cancel {
        json!([
            {"id": "submit", "label": "Submit"},
            {"id": "dismiss", "label": "Dismiss", "kind": "cancel"}
        ])
    } else {
        json!([{"id": "submit", "label": "Submit"}])
    };
    let surface: WorldSurface = serde_json::from_value(json!({
        "kind": "form",
        "version": 1,
        "form_id": "tui-1041z",
        "title": "Configure Node",
        "presentation_token": TOKEN,
        "fields": [
            {
                "kind": "text",
                "id": "label",
                "label": "Label",
                "required": true,
                "max_length": 16
            },
            {
                "kind": "confirm",
                "id": "pin",
                "label": "Pin",
                "required": false
            }
        ],
        "actions": actions
    }))
    .map_err(|err| format!("failed to parse sample form: {err}"))?;
    match surface {
        WorldSurface::Form(form) => Ok(form),
        _ => Err("expected FormSurface variant".to_owned()),
    }
}

#[test]
fn answer_constants_and_line_classification() {
    assert_eq!(CANCEL, "/cancel");
    assert!(ANSWER_HINT.contains("/cancel"));

    assert!(is_cancel("/cancel"));
    assert!(is_cancel("  /cancel\t "));
    assert!(!is_cancel("/cancel extra"));
    assert!(is_answer("{"action":"submit","values":{}}"));
    assert!(is_answer("  /cancel"));
    assert!(!is_answer("regular message"));
}

#[test]
fn valid_json_answer_and_cancel_produce_contract_form_result_frames() -> Result<(), String> {
    let form = sample_form(true)?;
    assert!(has_cancel_action(&form));
    assert_eq!(cancel_action_id(&form), Some("dismiss"));

    let submitted = answer(
        &form,
        r#"{"action":"submit","values":{"label":"edge-1","pin":true}}"#,
    )?;
    assert_eq!(submitted["type"], json!("form_result"));
    assert_eq!(submitted["form_id"], json!("tui-1041z"));
    assert_eq!(submitted["presentation_token"], json!(TOKEN));
    assert_eq!(submitted["action"], json!("submit"));
    assert_eq!(submitted["values"], json!({"label": "edge-1", "pin": true}));

    let cancelled = answer(&form, " /cancel ")?;
    assert_eq!(cancelled["type"], json!("form_result"));
    assert_eq!(cancelled["action"], json!("dismiss"));
    assert_eq!(cancelled["values"], json!({}));
    Ok(())
}

#[test]
fn malformed_answers_and_missing_cancel_action_are_rejected_locally() -> Result<(), String> {
    let form = sample_form(false)?;
    assert!(!has_cancel_action(&form));
    assert_eq!(cancel_action_id(&form), None);

    // /cancel on a form with no declared cancel action must fail locally.
    assert!(answer(&form, "/cancel").is_err());

    // Malformed JSON, non-object JSON, extra keys, wrong value types, and missing required fields.
    for bad in [
        "not json",
        "[1, 2, 3]",
        r#"{"action":"submit"}"#,
        r#"{"action":"submit","values":{},"extra":1}"#,
        r#"{"action":123,"values":{}}"#,
        r#"{"action":"submit","values":[]}"#,
        r#"{"action":"submit","values":{}}"#,
        r#"{"action":"submit","values":{"label":"this-label-exceeds-16-chars"}}"#,
    ] {
        assert!(answer(&form, bad).is_err(), "expected error for `{bad}`");
    }
    Ok(())
}
