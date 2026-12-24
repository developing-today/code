//! Form prompt and answer helpers for the SSH terminal presenter: the
//! local input manifest, the line-oriented form prompt, and the
//! typed `form_result` frame built from one JSON answer line. Split
//! out of `world_ssh.rs` to keep that module under the production
//! line limit (#1411).

use serde_json::json;

use super::terminal_text;

/// Local input affordances of the SSH terminal presenter. This is deliberately
/// distinct from the headless server's `device.info` manifest.
pub(super) fn terminal_form_input_manifest() -> serde_json::Value {
    json!({
        "keys": 128,
        "encoder": false,
        "pointer": false,
        "text_entry": "keyboard",
    })
}

/// Safe, line-oriented prompt for the SSH presenter. The user's response is
/// parsed as JSON data and sent in a typed session frame; it is never shell or
/// markup input.
pub(super) fn terminal_form_prompt(form: &crate::world_presentation::FormSurface) -> String {
    use crate::world_presentation::FormActionKind;
    use crate::world_presentation::FormField;

    let actions = form
        .actions
        .iter()
        .map(|action| {
            let kind = match action.kind {
                FormActionKind::Submit => "submit",
                FormActionKind::Cancel => "cancel",
            };
            format!(
                "{} — {} ({kind})",
                terminal_text(&action.id),
                terminal_text(&action.label)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let fields = form
        .fields
        .iter()
        .map(|field| {
            let (id, label, details) = match field {
                FormField::Text {
                    id,
                    label,
                    required,
                    max_length,
                } => (
                    id,
                    label,
                    format!("text; required={required}; max_length={max_length}"),
                ),
                FormField::Choice {
                    id,
                    label,
                    required,
                    options,
                } => {
                    let options = options
                        .iter()
                        .map(|option| terminal_json_string(option))
                        .collect::<Vec<_>>()
                        .join(", ");
                    (
                        id,
                        label,
                        format!("choice; required={required}; options=[{options}]"),
                    )
                }
                FormField::Number {
                    id,
                    label,
                    required,
                    min,
                    max,
                } => (
                    id,
                    label,
                    format!("number; required={required}; min={min}; max={max}"),
                ),
                FormField::Date {
                    id,
                    label,
                    required,
                    min,
                    max,
                } => (
                    id,
                    label,
                    format!("date; required={required}; min={min:?}; max={max:?}"),
                ),
                FormField::Confirm {
                    id,
                    label,
                    required,
                } => (id, label, format!("confirm; required={required}")),
            };
            format!(
                "{} — {} [{}]",
                terminal_text(label),
                terminal_text(id),
                terminal_text(&details)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "{}\nFields (values are keyed by field ID):\n{}\nActions:\n{}\nEnter {{\"action\":\"<id>\",\"values\":{{...}}}} or /cancel.\nform> ",
        terminal_text(&form.title),
        fields,
        actions
    )
}

/// JSON-quote an option while escaping terminal-invisible format characters,
/// so the displayed value remains copyable and compares exactly on submit.
pub(super) fn terminal_json_string(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned());
    let mut escaped = String::with_capacity(quoted.len());
    for ch in quoted.chars() {
        if crate::is_format_char(ch) {
            let mut units = [0; 2];
            for unit in ch.encode_utf16(&mut units).iter() {
                use std::fmt::Write as _;
                let _ = write!(escaped, "\\u{unit:04x}");
            }
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

/// Validate one complete JSON response line and encode it as a typed session frame.
pub(super) fn terminal_form_answer_frame(
    form: &crate::world_presentation::FormSurface,
    line: &str,
) -> Result<String, String> {
    let (action, values) = if line.trim() == "/cancel" {
        let action = form
            .actions
            .iter()
            .find(|action| action.kind == crate::world_presentation::FormActionKind::Cancel)
            .ok_or_else(|| "this form has no cancel action".to_owned())?;
        (action.id.clone(), serde_json::Map::new())
    } else {
        let value: serde_json::Value = serde_json::from_str(line)
            .map_err(|_| "enter a JSON object with action and values".to_owned())?;
        let object = value
            .as_object()
            .ok_or_else(|| "form response must be a JSON object".to_owned())?;
        if object.len() != 2 || !object.contains_key("action") || !object.contains_key("values") {
            return Err("form response requires exactly action and values".to_owned());
        }
        let action = object
            .get("action")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "form response action must be a string".to_owned())?;
        let values = object
            .get("values")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .ok_or_else(|| "form response values must be an object".to_owned())?;
        (action.to_owned(), values)
    };
    let token = form
        .presentation_token
        .as_deref()
        .ok_or_else(|| "form has no active presentation token".to_owned())?;
    let frame = serde_json::json!({
        "type": "form_result",
        "form_id": form.form_id,
        "presentation_token": token,
        "action": action,
        "values": values,
    })
    .to_string();
    if frame.len() > crate::frames::MAX_FRAME_BYTES {
        return Err("form response exceeds the frame size limit".to_owned());
    }
    Ok(frame)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::{
        terminal_form_answer_frame, terminal_form_input_manifest, terminal_form_prompt,
        terminal_json_string,
    };
    use crate::world_presentation::{FormAction, FormActionKind, FormField, FormSurface};

    fn sample_form(token: Option<String>, with_cancel: bool) -> FormSurface {
        let mut actions = vec![FormAction {
            id: "submit".to_owned(),
            label: "Save".to_owned(),
            kind: FormActionKind::Submit,
        }];
        if with_cancel {
            actions.push(FormAction {
                id: "cancel".to_owned(),
                label: "Abort".to_owned(),
                kind: FormActionKind::Cancel,
            });
        }
        FormSurface {
            version: 1,
            form_id: "form-1".to_owned(),
            revision: 1,
            presentation_token: token,
            title: "Sample Form".to_owned(),
            fields: vec![FormField::Text {
                id: "name".to_owned(),
                label: "Name".to_owned(),
                required: true,
                max_length: 64,
            }],
            branches: Vec::new(),
            actions,
        }
    }

    #[test]
    fn input_manifest_declares_keyboard_only_terminal_surface() {
        let manifest = terminal_form_input_manifest();
        assert_eq!(manifest["keys"], 128);
        assert_eq!(manifest["encoder"], false);
        assert_eq!(manifest["pointer"], false);
        assert_eq!(manifest["text_entry"], "keyboard");
    }

    proptest! {
        #[test]
        fn terminal_json_string_roundtrips_and_strips_raw_format_chars(raw in ".*") {
            let quoted = terminal_json_string(&raw);
            prop_assert!(
                !quoted.chars().any(crate::is_format_char),
                "raw format char leaked into terminal_json_string output: {quoted:?}"
            );
            let decoded: String = serde_json::from_str(&quoted)
                .expect("terminal_json_string must always emit valid JSON string");
            prop_assert_eq!(decoded, raw);
        }

        #[test]
        fn terminal_form_prompt_sanitizes_title_fields_and_actions(
            title in "[\x00-\x7f\u{202e}\u{200d}]{0,24}",
            field_id in "[\x00-\x7f\u{202e}]{0,16}",
            field_label in "[\x00-\x7f\u{202e}]{0,16}",
            action_id in "[\x00-\x7f\u{202e}]{0,16}",
            action_label in "[\x00-\x7f\u{202e}]{0,16}",
            is_cancel in any::<bool>(),
        ) {
            let form = FormSurface {
                version: 1,
                form_id: "f1".to_owned(),
                revision: 1,
                presentation_token: Some("tok-1".to_owned()),
                title,
                fields: vec![
                    FormField::Text {
                        id: field_id.clone(),
                        label: field_label.clone(),
                        required: true,
                        max_length: 32,
                    },
                    FormField::Choice {
                        id: "c1".to_owned(),
                        label: "Choice".to_owned(),
                        required: false,
                        options: vec![action_label.clone()],
                    },
                    FormField::Confirm {
                        id: "ok".to_owned(),
                        label: "Confirm".to_owned(),
                        required: false,
                    },
                ],
                branches: Vec::new(),
                actions: vec![FormAction {
                    id: action_id,
                    label: action_label,
                    kind: if is_cancel {
                        FormActionKind::Cancel
                    } else {
                        FormActionKind::Submit
                    },
                }],
            };
            let prompt = terminal_form_prompt(&form);
            prop_assert!(prompt.ends_with("form> "));
            prop_assert!(
                !prompt.chars().any(crate::is_format_char),
                "format char leaked into prompt: {prompt:?}"
            );
            prop_assert!(
                !prompt
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')),
                "disallowed control char leaked into prompt: {prompt:?}"
            );
        }

        #[test]
        fn answer_frame_encodes_valid_json_objects_within_frame_limit(
            action in "[a-zA-Z0-9_-]{1,24}",
            key in "[a-zA-Z0-9_-]{1,16}",
            val in "[a-zA-Z0-9 _-]{0,32}",
            token in "[a-zA-Z0-9_-]{4,24}",
        ) {
            let form = sample_form(Some(token.clone()), true);
            let line = serde_json::json!({
                "action": action,
                "values": { key: val },
            })
            .to_string();
            let frame_str = terminal_form_answer_frame(&form, &line)
                .expect("valid JSON answer line must encode");
            prop_assert!(frame_str.len() <= crate::frames::MAX_FRAME_BYTES);
            let parsed: serde_json::Value = serde_json::from_str(&frame_str)
                .expect("emitted frame must be valid JSON");
            prop_assert_eq!(parsed["type"].as_str(), Some("form_result"));
            prop_assert_eq!(parsed["form_id"].as_str(), Some("form-1"));
            prop_assert_eq!(parsed["presentation_token"].as_str(), Some(token.as_str()));
            prop_assert_eq!(parsed["action"].as_str(), Some(action.as_str()));
            prop_assert!(parsed["values"].is_object());
        }

        #[test]
        fn answer_frame_rejects_missing_token_and_malformed_shapes(
            bad_case in 0u8..6,
            extra_key in "[a-z]{3,10}",
        ) {
            let form_no_token = sample_form(None, true);
            let valid_line = r#"{"action":"submit","values":{}}"#;
            prop_assert_eq!(
                terminal_form_answer_frame(&form_no_token, valid_line),
                Err("form has no active presentation token".to_owned())
            );

            let form = sample_form(Some("tok-1".to_owned()), false);
            let line = match bad_case {
                0 => "/cancel".to_owned(),
                1 => "not json at all".to_owned(),
                2 => "[1, 2, 3]".to_owned(),
                3 => serde_json::json!({
                    "action": "submit",
                    "values": {},
                    extra_key: 1,
                })
                .to_string(),
                4 => r#"{"action":123,"values":{}}"#.to_owned(),
                _ => r#"{"action":"submit","values":"not-an-object"}"#.to_owned(),
            };
            prop_assert!(terminal_form_answer_frame(&form, &line).is_err());
        }

        #[test]
        fn cancel_shorthand_resolves_cancel_action_and_rejects_oversized_frame(
            leading_ws in "[ \t]{0,4}",
            trailing_ws in "[ \t]{0,4}",
            cancel_id in "[a-z][a-z0-9_-]{1,16}",
        ) {
            let mut form = sample_form(Some("tok-cancel".to_owned()), true);
            form.actions[1].id = cancel_id.clone();
            let line = format!("{leading_ws}/cancel{trailing_ws}");
            let frame_str = terminal_form_answer_frame(&form, &line)
                .expect("/cancel resolves cancel action");
            let parsed: serde_json::Value = serde_json::from_str(&frame_str).unwrap();
            prop_assert_eq!(parsed["action"].as_str(), Some(cancel_id.as_str()));
            prop_assert_eq!(parsed["values"].as_object().map(serde_json::Map::len), Some(0));

            // Oversized payload exceeding MAX_FRAME_BYTES must be rejected fail-closed.
            let huge = "x".repeat(crate::frames::MAX_FRAME_BYTES + 16);
            let huge_line = serde_json::json!({
                "action": "submit",
                "values": { "blob": huge },
            })
            .to_string();
            prop_assert_eq!(
                terminal_form_answer_frame(&form, &huge_line),
                Err("form response exceeds the frame size limit".to_owned())
            );
        }
    }
}
