//! Answering a presented form from the input line (#12818).
//!
//! The TUI follows the SSH terminal presenter, the reference text
//! presenter for forms: while a form is in force, an answer line is
//! either `/cancel` or one JSON object `{"action": "<id>", "values":
//! {...}}` keyed by field id. The answer is checked against the form's
//! own closed field model before it is sent, so a malformed answer
//! stays local as a status and never reaches the host.
//!
//! A form is in force while the view presents it with a presentation
//! token and the host has not settled it. A rejection that carries a
//! fresh token re-presents the form with that token; an acceptance or
//! a rejection without one closes it.

use id::world_presentation::{FormActionKind, FormResult, FormSurface, WorldSurface};
use serde_json::{Map, Value};

use crate::frames;
use crate::session::Session;

/// The command that cancels the form in force.
pub const CANCEL: &str = "/cancel";

/// Shown under a form in force: how to answer it.
pub const ANSWER_HINT: &str =
    "answer: {\"action\":\"<id>\",\"values\":{\"<field id>\":...}} or /cancel";

/// The form in force, with the presentation token an answer must carry.
#[must_use]
pub fn active(session: &Session) -> Option<FormSurface> {
    let surface = session.view()?.get("surface")?;
    let WorldSurface::Form(mut form) = serde_json::from_value(surface.clone()).ok()? else {
        return None;
    };
    form.presentation_token.as_ref()?;
    if let Some(status) = session
        .last_form_status()
        .filter(|status| status["form_id"].as_str() == Some(form.form_id.as_str()))
    {
        if status["ok"].as_bool() == Some(true) {
            return None;
        }
        let token = status["presentation_token"].as_str()?;
        form.presentation_token = Some(token.to_owned());
    }
    Some(form)
}

/// Whether a trusted form is currently active for `session`.
#[must_use]
pub fn has_active(session: &Session) -> bool {
    active(session).is_some()
}

/// Whether a typed line is the `/cancel` command (ignoring surrounding whitespace).
#[must_use]
pub fn is_cancel(line: &str) -> bool {
    line.trim() == CANCEL
}

/// Action id of the form's first declared cancel action, if any.
#[must_use]
pub fn cancel_action_id(form: &FormSurface) -> Option<&str> {
    form.actions
        .iter()
        .find(|action| action.kind == FormActionKind::Cancel)
        .map(|action| action.id.as_str())
}

/// Whether `form` declares a cancel action that `/cancel` can invoke.
#[must_use]
pub fn has_cancel_action(form: &FormSurface) -> bool {
    cancel_action_id(form).is_some()
}

/// Whether a typed line is meant as a form answer rather than chat.
#[must_use]
pub fn is_answer(line: &str) -> bool {
    let line = line.trim();
    is_cancel(line) || line.starts_with('{')
}

/// The `form_result` frame for one answer line.
///
/// # Errors
///
/// A short reason when the line is not an answer the form accepts: not
/// a JSON object of exactly `action` and `values`, an undeclared action
/// or field, a missing required value, a value of the wrong type or out
/// of bounds, or a form without a cancel action for `/cancel`.
pub fn answer(form: &FormSurface, line: &str) -> Result<Value, String> {
    let (action, values) = if is_cancel(line) {
        let action_id =
            cancel_action_id(form).ok_or_else(|| "this form has no cancel action".to_owned())?;
        (action_id.to_owned(), Map::new())
    } else {
        let value: Value = serde_json::from_str(line.trim())
            .map_err(|_| "enter a JSON object with action and values".to_owned())?;
        let object = value
            .as_object()
            .ok_or_else(|| "a form answer must be a JSON object".to_owned())?;
        if object.len() != 2 || !object.contains_key("action") || !object.contains_key("values") {
            return Err("a form answer has exactly action and values".to_owned());
        }
        let action = object["action"]
            .as_str()
            .ok_or_else(|| "the answer's action must be a string".to_owned())?;
        let values = object["values"]
            .as_object()
            .cloned()
            .ok_or_else(|| "the answer's values must be an object".to_owned())?;
        (action.to_owned(), values)
    };
    let token = form
        .presentation_token
        .clone()
        .ok_or_else(|| "this form has no presentation token".to_owned())?;
    let result = FormResult {
        form_id: form.form_id.clone(),
        presentation_token: token,
        action,
        values,
    };
    form.validate_result(&result)
        .map_err(|error| error.to_string())?;
    frames::form_result(
        &result.form_id,
        &result.presentation_token,
        &result.action,
        &result.values,
        None,
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn sample_form(with_cancel: bool) -> FormSurface {
        let actions = if with_cancel {
            json!([
                {"id": "submit", "label": "Send"},
                {"id": "abort", "label": "Cancel", "kind": "cancel"}
            ])
        } else {
            json!([{"id": "submit", "label": "Send"}])
        };
        let surface: WorldSurface = serde_json::from_value(json!({
            "kind": "form",
            "version": 1,
            "form_id": "confirm-join",
            "title": "Join Room",
            "presentation_token": TOKEN,
            "fields": [
                {"kind": "text", "id": "nick", "label": "Nick", "required": true, "max_length": 32}
            ],
            "actions": actions
        }))
        .unwrap();
        match surface {
            WorldSurface::Form(form) => form,
            _ => unreachable!("constructed form surface"),
        }
    }

    #[test]
    fn cancel_and_answer_line_classifiers_trim_whitespace() {
        assert!(is_cancel("/cancel"));
        assert!(is_cancel(
            "  /cancel
"
        ));
        assert!(!is_cancel("/cancel now"));
        assert!(!is_cancel("hello"));

        assert!(is_answer("  /cancel "));
        assert!(is_answer(" {\"action\":\"submit\",\"values\":{}}"));
        assert!(!is_answer("plain chat line"));
    }

    #[test]
    fn cancel_action_queries_and_cancel_answer_flow() {
        let cancellable = sample_form(true);
        assert!(has_cancel_action(&cancellable));
        assert_eq!(cancel_action_id(&cancellable), Some("abort"));

        let frame = answer(&cancellable, " /cancel ").unwrap();
        assert_eq!(frame["type"], json!("form_result"));
        assert_eq!(frame["form_id"], json!("confirm-join"));
        assert_eq!(frame["action"], json!("abort"));
        assert_eq!(frame["values"], json!({}));

        let uncancellable = sample_form(false);
        assert!(!has_cancel_action(&uncancellable));
        assert_eq!(cancel_action_id(&uncancellable), None);
        assert_eq!(
            answer(&uncancellable, "/cancel"),
            Err("this form has no cancel action".to_owned())
        );
    }

    #[test]
    fn malformed_json_and_extra_keys_are_rejected_locally() {
        let form = sample_form(true);
        assert!(answer(&form, "not json").is_err());
        assert!(answer(&form, "[]").is_err());
        assert!(answer(&form, r#"{"action":"submit"}"#).is_err());
        assert!(answer(&form, r#"{"action":123,"values":{}}"#).is_err());
    }
}
