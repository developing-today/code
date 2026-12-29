//! Answering presented forms from the Android shell (#29878).
//!
//! A host view can carry a `form/1` surface: a titled list of typed
//! fields and submit or cancel actions. The TUI, hardware and native
//! shells answer it with a `form_result` frame; this module gives the
//! Android bridge the same answer path.
//!
//! - [`presented_form`] reads the form a view presents, if any. The
//!   form must validate and carry the host's presentation token, which
//!   pins an answer to that presentation.
//! - [`form_result_frame`] builds the answer for one action and the
//!   values the app collected. The answer is checked against the
//!   form's own closed field model ([`FormSurface::validate_result`])
//!   and the embedded shell contract before it is queued, so a
//!   malformed answer stays local and never reaches the host.
//! - [`FormTracker`] folds the host's `form_result_status` replies the
//!   way the TUI does: an acceptance closes the form, a rejection with
//!   a fresh token presents it again under that token, and a rejection
//!   without one closes it. While an answer waits for its reply the
//!   form is pending, so the app does not send it twice.

use anyhow::{Context, Result, ensure};
use id_core::world_presentation::{FormActionKind, FormResult, FormSurface, WorldSurface};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// The form a view's surface presents, or `None` when the surface is
/// not a valid `form/1` document with a presentation token.
#[must_use]
pub fn presented_form(surface: &Value) -> Option<FormSurface> {
    let WorldSurface::Form(form) = serde_json::from_value(surface.clone()).ok()? else {
        return None;
    };
    form.validate().ok()?;
    form.presentation_token.as_ref()?;
    Some(form)
}

/// The `form_result` frame answering `form` with `action`.
///
/// `values` maps field ids to answers: a string for text, choice and
/// date fields, an integer for number fields, a boolean for confirm
/// fields. Fields left empty or hidden by a branch are omitted. A
/// cancel action sends no values, whatever was collected.
///
/// # Errors
///
/// A short reason when the form has no presentation token, the action
/// is not declared, or the values are not ones the form accepts (an
/// unknown or hidden field, a missing required value, a value of the
/// wrong type or out of bounds), or when the shell contract rejects
/// the frame.
pub fn form_result_frame(
    form: &FormSurface,
    action: &str,
    values: Map<String, Value>,
) -> Result<Value> {
    let declared = form
        .actions
        .iter()
        .find(|declared| declared.id == action)
        .context("this form has no such action")?;
    let values = if declared.kind == FormActionKind::Cancel {
        Map::new()
    } else {
        values
    };
    let presentation_token = form
        .presentation_token
        .clone()
        .context("this form has no presentation token")?;
    let result = FormResult {
        form_id: form.form_id.clone(),
        presentation_token,
        action: action.to_owned(),
        values,
    };
    form.validate_result(&result)?;
    let frame = json!({
        "type": "form_result",
        "form_id": result.form_id,
        "presentation_token": result.presentation_token,
        "action": result.action,
        "values": Value::Object(result.values),
    });
    let kind = crate::check_client_frame(&frame)?;
    ensure!(
        kind == "form_result",
        "built a {kind} frame for a form answer"
    );
    Ok(frame)
}

/// The host's reply to one `form_result`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormStatus {
    /// The form the reply settles.
    pub form_id: String,
    /// Whether the host accepted the answer.
    pub ok: bool,
    /// The host's reason or error for a rejection, if it gave one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// A fresh presentation token: the host presents the form again
    /// and a new answer must carry this token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation_token: Option<String>,
}

impl FormStatus {
    /// Read a contract-checked `form_result_status` frame.
    ///
    /// # Errors
    ///
    /// When the frame has no `form_id` or no boolean `ok`.
    pub fn from_frame(frame: &Value) -> Result<Self> {
        let text = |key: &str| frame.get(key).and_then(Value::as_str).map(str::to_owned);
        Ok(Self {
            form_id: text("form_id").context("form status has no form_id")?,
            ok: frame
                .get("ok")
                .and_then(Value::as_bool)
                .context("form status has no ok flag")?,
            reason: text("reason").or_else(|| text("error")),
            presentation_token: text("presentation_token"),
        })
    }

    /// A one-line notice for the app's status line.
    #[must_use]
    pub fn notice(&self) -> String {
        match (self.ok, &self.reason, &self.presentation_token) {
            (true, _, _) => "form accepted".to_owned(),
            (false, Some(reason), Some(_)) => format!("form not accepted: {reason}; try again"),
            (false, None, Some(_)) => "form not accepted; try again".to_owned(),
            (false, Some(reason), None) => format!("form closed: {reason}"),
            (false, None, None) => "form closed by the host".to_owned(),
        }
    }
}

/// Where the answers to one presentation of a form stand.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Chain {
    /// An answer was sent and waits for the host's reply.
    Pending,
    /// The host asked for a new answer under a fresh token.
    Reissued,
    /// The host accepted an answer, or closed the form.
    Closed,
}

/// Folds sent answers and host replies into the form in force.
///
/// One tracker follows one live session: a rejoin takes a fresh
/// snapshot, so it starts a fresh tracker.
#[derive(Clone, Debug, Default)]
pub struct FormTracker {
    /// The answered form's id, the token its view carried, the token
    /// the next answer must carry, and where its answers stand.
    answered: Option<(String, String, String, Chain)>,
}

/// The form in force for the app to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActiveForm {
    /// The form, with the presentation token an answer must carry.
    #[serde(flatten)]
    pub form: FormSurface,
    /// An answer was sent and the host has not replied yet.
    pub pending: bool,
}

impl FormTracker {
    /// The form in force for a view's surface, or `None` when the view
    /// presents no form or the host settled this presentation.
    ///
    /// A view that presents the form under a token the tracker has not
    /// seen is a new presentation and starts afresh.
    #[must_use]
    pub fn active(&self, surface: Option<&Value>) -> Option<ActiveForm> {
        let mut form = presented_form(surface?)?;
        let view_token = form.presentation_token.clone()?;
        match &self.answered {
            Some((form_id, presented, current, chain))
                if *form_id == form.form_id && *presented == view_token =>
            {
                if *chain == Chain::Closed {
                    return None;
                }
                form.presentation_token = Some(current.clone());
                Some(ActiveForm {
                    form,
                    pending: *chain == Chain::Pending,
                })
            }
            _ => Some(ActiveForm {
                form,
                pending: false,
            }),
        }
    }

    /// Note a `form_result` frame the session sent. `surface` is the
    /// presented view's surface when the answer was sent.
    pub fn answered(&mut self, frame: &Value, surface: Option<&Value>) {
        let (Some(form_id), Some(token)) = (
            frame.get("form_id").and_then(Value::as_str),
            frame.get("presentation_token").and_then(Value::as_str),
        ) else {
            return;
        };
        if let Some((id, _, current, chain)) = &mut self.answered
            && id == form_id
            && current == token
        {
            *chain = Chain::Pending;
            return;
        }
        let presented = surface
            .and_then(presented_form)
            .filter(|form| form.form_id == form_id)
            .and_then(|form| form.presentation_token)
            .unwrap_or_else(|| token.to_owned());
        self.answered = Some((
            form_id.to_owned(),
            presented,
            token.to_owned(),
            Chain::Pending,
        ));
    }

    /// Fold the host's reply to the pending answer. A reply for
    /// another form, or one that arrives with no answer pending, is
    /// ignored.
    pub fn settle(&mut self, status: &FormStatus) {
        let Some((form_id, _, current, chain)) = &mut self.answered else {
            return;
        };
        if *form_id != status.form_id || *chain != Chain::Pending {
            return;
        }
        match (status.ok, &status.presentation_token) {
            (false, Some(fresh)) => {
                current.clone_from(fresh);
                *chain = Chain::Reissued;
            }
            _ => *chain = Chain::Closed,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;

    const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";

    fn surface(token: &str) -> Value {
        json!({
            "kind": "form",
            "version": 1,
            "form_id": "rsvp",
            "presentation_token": token,
            "title": "Coming Saturday?",
            "fields": [
                {"kind": "choice", "id": "answer", "label": "Answer", "required": true,
                 "options": ["yes", "no"]},
                {"kind": "number", "id": "guests", "label": "Guests", "required": true,
                 "min": 0, "max": 4},
                {"kind": "confirm", "id": "remind", "label": "Remind me", "required": false},
            ],
            "branches": [{"field_id": "guests", "depends_on": "answer", "equals": "yes"}],
            "actions": [
                {"id": "send", "label": "Send"},
                {"id": "skip", "label": "Not now", "kind": "cancel"},
            ],
        })
    }

    fn values(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_form_surface_with_a_token_is_presented() {
        let form = presented_form(&surface(TOKEN_A)).expect("form");
        assert_eq!(form.form_id, "rsvp");
        assert_eq!(form.fields.len(), 3);
        let mut tokenless = surface(TOKEN_A);
        tokenless
            .as_object_mut()
            .unwrap()
            .remove("presentation_token");
        assert!(presented_form(&tokenless).is_none());
        assert!(presented_form(&json!({"kind": "text", "version": 1, "text": "hi"})).is_none());
    }

    #[test]
    fn an_answer_is_a_contract_valid_form_result() {
        let form = presented_form(&surface(TOKEN_A)).unwrap();
        let frame = form_result_frame(
            &form,
            "send",
            values(json!({"answer": "yes", "guests": 2, "remind": true})),
        )
        .expect("answer");
        assert_eq!(frame["type"], "form_result");
        assert_eq!(frame["presentation_token"], TOKEN_A);
        assert_eq!(frame["values"]["guests"], 2);
    }

    #[test]
    fn an_answer_the_form_refuses_stays_local() {
        let form = presented_form(&surface(TOKEN_A)).unwrap();
        // The branch hides guests unless the answer is yes.
        assert!(
            form_result_frame(&form, "send", values(json!({"answer": "no", "guests": 1}))).is_err()
        );
        // Out of range, wrong type, missing required, unknown action.
        assert!(
            form_result_frame(&form, "send", values(json!({"answer": "yes", "guests": 9})))
                .is_err()
        );
        assert!(
            form_result_frame(
                &form,
                "send",
                values(json!({"answer": "yes", "guests": "2"}))
            )
            .is_err()
        );
        assert!(form_result_frame(&form, "send", values(json!({"answer": "yes"}))).is_err());
        assert!(form_result_frame(&form, "maybe", Map::new()).is_err());
        assert!(form_result_frame(&form, "send", values(json!({"answer": "no"}))).is_ok());
    }

    #[test]
    fn a_cancel_sends_no_values() {
        let form = presented_form(&surface(TOKEN_A)).unwrap();
        let frame = form_result_frame(&form, "skip", values(json!({"answer": "yes"}))).unwrap();
        assert_eq!(frame["values"], json!({}));
    }

    #[test]
    fn the_tracker_follows_an_answer_to_its_reply() {
        let view = surface(TOKEN_A);
        let mut tracker = FormTracker::default();
        assert!(!tracker.active(Some(&view)).unwrap().pending);

        let form = tracker.active(Some(&view)).unwrap().form;
        let first = form_result_frame(&form, "send", values(json!({"answer": "no"}))).unwrap();
        tracker.answered(&first, Some(&view));
        assert!(tracker.active(Some(&view)).unwrap().pending);

        // A rejection with a fresh token presents the form again under it.
        let reissue = FormStatus::from_frame(&json!({
            "type": "form_result_status", "form_id": "rsvp", "ok": false,
            "reason": "stale", "presentation_token": TOKEN_B,
        }))
        .unwrap();
        assert_eq!(reissue.notice(), "form not accepted: stale; try again");
        tracker.settle(&reissue);
        let again = tracker.active(Some(&view)).unwrap();
        assert!(!again.pending);
        assert_eq!(again.form.presentation_token.as_deref(), Some(TOKEN_B));

        // The second answer carries the fresh token; acceptance closes it.
        let second =
            form_result_frame(&again.form, "send", values(json!({"answer": "no"}))).unwrap();
        assert_eq!(second["presentation_token"], TOKEN_B);
        tracker.answered(&second, Some(&view));
        assert!(tracker.active(Some(&view)).unwrap().pending);
        let accepted = FormStatus::from_frame(
            &json!({"type": "form_result_status", "form_id": "rsvp", "ok": true}),
        )
        .unwrap();
        tracker.settle(&accepted);
        assert!(tracker.active(Some(&view)).is_none());

        // A new presentation of the same form starts afresh.
        let fresh = tracker.active(Some(&surface(TOKEN_C))).unwrap();
        assert!(!fresh.pending);
        assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_C));
    }

    #[test]
    fn a_rejection_without_a_token_closes_the_form() {
        let view = surface(TOKEN_A);
        let mut tracker = FormTracker::default();
        let form = tracker.active(Some(&view)).unwrap().form;
        tracker.answered(
            &form_result_frame(&form, "skip", Map::new()).unwrap(),
            Some(&view),
        );
        let closed = FormStatus::from_frame(&json!({
            "type": "form_result_status", "form_id": "rsvp", "ok": false, "error": "expired",
        }))
        .unwrap();
        assert_eq!(closed.notice(), "form closed: expired");
        // A reply for another form changes nothing.
        tracker.settle(&FormStatus {
            form_id: "other".to_owned(),
            ok: true,
            reason: None,
            presentation_token: None,
        });
        assert!(tracker.active(Some(&view)).unwrap().pending);
        tracker.settle(&closed);
        assert!(tracker.active(Some(&view)).is_none());
    }

    #[test]
    fn the_app_sees_the_form_fields_and_pending_flag() {
        let tracker = FormTracker::default();
        let shown = serde_json::to_value(tracker.active(Some(&surface(TOKEN_A))).unwrap()).unwrap();
        assert_eq!(shown["form_id"], "rsvp");
        assert_eq!(shown["pending"], false);
        assert_eq!(shown["fields"][0]["kind"], "choice");
        assert_eq!(shown["branches"][0]["depends_on"], "answer");
        assert_eq!(shown["actions"][1]["kind"], "cancel");
    }
}
