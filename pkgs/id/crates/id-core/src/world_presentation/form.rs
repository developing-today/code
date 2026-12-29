//! The form surface (`form/1`): [`FormSurface`], its fields,
//! actions and results, split out of `world_presentation.rs` for
//! the F11.10 module-size guard (#1411, #16632). Moved verbatim;
//! re-exported at the `world_presentation` level so every existing
//! path resolves exactly as before.

use super::*;

/// A versioned form document. Guest input is data only: there are no HTML,
/// CSS, or executable-validation fields.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FormSurface {
    /// Surface version; only version 1 is accepted.
    pub version: u8,
    /// Identifier of this form definition, correlated with its results.
    pub form_id: String,
    /// Monotonic revision of this form definition. The host-issued
    /// presentation token pins the exact revision accepted by a result.
    /// Older documents without this field are revision 1.
    #[serde(default = "initial_form_revision")]
    pub revision: u32,
    /// Opaque host-generated token identifying one presentation of this form.
    /// Programs copy it from the `form.present` result into their view; hosts
    /// require it on deferred submissions to reject stale widget callbacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_token: Option<String>,
    /// The form's display title.
    pub title: String,
    /// The fields the form asks the guest to fill in.
    pub fields: Vec<FormField>,
    /// Equality branches for fields that are visible only after an earlier
    /// answer matches. Empty for forms without branching.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<FormBranch>,
    /// The submit and cancel actions offered with the form.
    pub actions: Vec<FormAction>,
}

const fn initial_form_revision() -> u32 {
    1
}

/// Show `field_id` when the earlier field `depends_on` equals `equals`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FormBranch {
    /// The field whose visibility this branch controls.
    pub field_id: String,
    /// The earlier field whose answer controls the branch.
    pub depends_on: String,
    /// The answer value that makes the controlled field visible.
    pub equals: Value,
}

/// Closed set of supported form input fields.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FormField {
    /// Free text; requires a device manifest with `input.text_entry` other
    /// than `"none"`.
    Text {
        /// Identifier of the field, naming its value in a result.
        id: String,
        /// Human-readable label shown beside the field.
        label: String,
        /// Whether an answer is required before the form may submit.
        required: bool,
        /// Maximum length of the answer text, in graphemes.
        max_length: u16,
    },
    /// A closed list of labels; requires at least one trusted selectable
    /// control (keys, encoder, or pointer).
    Choice {
        /// Identifier of the field, naming its value in a result.
        id: String,
        /// Human-readable label shown beside the field.
        label: String,
        /// Whether an answer is required before the form may submit.
        required: bool,
        /// The labels the guest may choose from.
        options: Vec<String>,
    },
    /// An integer range; requires text entry or a trusted selectable control.
    Number {
        /// Identifier of the field, naming its value in a result.
        id: String,
        /// Human-readable label shown beside the field.
        label: String,
        /// Whether an answer is required before the form may submit.
        required: bool,
        /// Smallest accepted value.
        min: i64,
        /// Largest accepted value.
        max: i64,
    },
    /// An ISO-8601 calendar date; requires text entry in this v1 surface.
    Date {
        /// Identifier of the field, naming its value in a result.
        id: String,
        /// Human-readable label shown beside the field.
        label: String,
        /// Whether an answer is required before the form may submit.
        required: bool,
        /// Earliest accepted date, as an ISO-8601 calendar date.
        min: Option<String>,
        /// Latest accepted date, as an ISO-8601 calendar date.
        max: Option<String>,
    },
    /// A yes/no confirmation; requires a trusted selectable control.
    Confirm {
        /// Identifier of the field, naming its value in a result.
        id: String,
        /// Human-readable label shown beside the field.
        label: String,
        /// Whether an answer is required before the form may submit.
        required: bool,
    },
}

/// A submit or cancel action offered by a form.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FormAction {
    /// Identifier of the action, naming the chosen action in a result.
    pub id: String,
    /// Human-readable label shown for the action.
    pub label: String,
    /// What submitting this action means. Missing values default to `submit`.
    #[serde(default)]
    pub kind: FormActionKind,
}

/// Whether an action submits field values or abandons the form.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormActionKind {
    /// Validate all required fields and deliver their values.
    #[default]
    Submit,
    /// Abandon the form without requiring any field values.
    Cancel,
}

/// A deferred answer to a presented form. The host correlates this value by
/// `form_id`; it is delivered independently of the request that presented it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FormResult {
    /// Identifier of the form this result answers.
    pub form_id: String,
    /// Host-generated token returned by the matching `form.present` request.
    /// This token pins the submitted answer to the exact form revision.
    pub presentation_token: String,
    /// Identifier of the action the guest chose.
    pub action: String,
    /// The submitted field values, keyed by field identifier.
    pub values: serde_json::Map<String, Value>,
}

impl FormSurface {
    /// Validate the closed field/action model, identifiers, safe text and size.
    ///
    /// # Errors
    ///
    /// Rejects unsupported versions, empty or oversized field/action sets,
    /// duplicate ids, control characters, inverted ranges and oversize forms.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1,
            "unsupported world form version {}",
            self.version
        );
        ensure!(
            safe_form_id(&self.form_id) && safe_form_text(&self.title),
            "invalid form id or title"
        );
        ensure!(self.revision > 0, "form revision must be positive");
        ensure!(
            !self.fields.is_empty() && self.fields.len() <= MAX_FORM_ITEMS,
            "invalid form field count"
        );
        ensure!(
            !self.actions.is_empty() && self.actions.len() <= MAX_FORM_ITEMS,
            "invalid form action count"
        );
        let mut ids = std::collections::HashSet::new();
        for field in &self.fields {
            let (id, label) = match field {
                FormField::Text {
                    id,
                    label,
                    max_length,
                    ..
                } => {
                    ensure!(*max_length > 0, "text field max_length must be positive");
                    (id, label)
                }
                FormField::Choice {
                    id, label, options, ..
                } => {
                    ensure!(
                        !options.is_empty() && options.len() <= MAX_FORM_ITEMS,
                        "invalid choice option count"
                    );
                    ensure!(
                        options.iter().all(|value| safe_form_text(value)),
                        "invalid choice option"
                    );
                    (id, label)
                }
                FormField::Number {
                    id,
                    label,
                    min,
                    max,
                    ..
                } => {
                    ensure!(min <= max, "number field min exceeds max");
                    (id, label)
                }
                FormField::Date {
                    id,
                    label,
                    min,
                    max,
                    ..
                } => {
                    ensure!(
                        min.as_deref().is_none_or(valid_form_date)
                            && max.as_deref().is_none_or(valid_form_date),
                        "invalid date bound"
                    );
                    ensure!(
                        min.as_deref()
                            .zip(max.as_deref())
                            .is_none_or(|(min, max)| min <= max),
                        "date field min exceeds max"
                    );
                    (id, label)
                }
                FormField::Confirm { id, label, .. } => (id, label),
            };
            ensure!(
                safe_form_id(id) && safe_form_text(label),
                "invalid form field id or label"
            );
            ensure!(ids.insert(id.as_str()), "duplicate form id");
        }
        for action in &self.actions {
            ensure!(
                safe_form_id(&action.id) && safe_form_text(&action.label),
                "invalid form action id or label"
            );
            ensure!(ids.insert(action.id.as_str()), "duplicate form id");
        }
        ensure!(
            self.branches.len() <= MAX_FORM_ITEMS,
            "invalid form branch count"
        );
        let positions: std::collections::HashMap<_, _> = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| (field.id(), index))
            .collect();
        let mut branch_targets = std::collections::HashSet::new();
        for branch in &self.branches {
            ensure!(
                safe_form_id(&branch.field_id) && safe_form_id(&branch.depends_on),
                "invalid form branch field id"
            );
            ensure!(
                branch_targets.insert(branch.field_id.as_str()),
                "duplicate form branch target"
            );
            let target = positions
                .get(branch.field_id.as_str())
                .context("form branch target is not declared")?;
            let source = positions
                .get(branch.depends_on.as_str())
                .context("form branch source is not declared")?;
            ensure!(source < target, "form branch source must precede target");
            ensure!(
                !branch.equals.is_null(),
                "form branch cannot match a skipped value"
            );
            self.fields[*source]
                .validate_value(&branch.equals)
                .context("invalid form branch comparison value")?;
        }
        ensure!(
            self.presentation_token
                .as_deref()
                .is_none_or(safe_form_token),
            "invalid form presentation token"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_FORM_BYTES,
            "form exceeds {MAX_FORM_BYTES} bytes"
        );
        Ok(())
    }

    /// Check that one trusted presenter can collect all fields in this form.
    /// The caller passes that presenter's `DeviceManifest.input` object, not
    /// the hosting server's manifest: a headless server may serve browser or
    /// terminal presenters that have different input affordances.
    ///
    /// # Errors
    ///
    /// Returns an error when the input object cannot satisfy any field's
    /// minimum requirements.
    pub fn validate_device_input(&self, input: &Value) -> Result<()> {
        self.validate()?;
        let can_enter_text = input
            .get("text_entry")
            .and_then(Value::as_str)
            .is_some_and(|mode| mode != "none");
        let has_discrete_control = input
            .get("keys")
            .and_then(Value::as_u64)
            .is_some_and(|count| count > 0)
            || input
                .get("encoder")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            || input
                .get("pointer")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        for field in &self.fields {
            match field {
                FormField::Text { .. } | FormField::Date { .. } => ensure!(
                    can_enter_text,
                    "text entry unavailable for form field {:?}",
                    field.id()
                ),
                FormField::Choice { .. } | FormField::Confirm { .. } => ensure!(
                    has_discrete_control,
                    "selectable input unavailable for form field {:?}",
                    field.id()
                ),
                FormField::Number { .. } => ensure!(
                    can_enter_text || has_discrete_control,
                    "numeric input unavailable for form field {:?}",
                    field.id()
                ),
            }
        }
        Ok(())
    }

    /// Deterministic escape-free projection: the title, numbered fields,
    /// then numbered actions.
    #[must_use]
    pub fn text_projection(&self) -> String {
        let mut lines = vec![self.title.clone()];
        for (index, field) in self.fields.iter().enumerate() {
            let (label, detail) = match field {
                FormField::Text {
                    label, max_length, ..
                } => (label, format!("text, max {max_length}")),
                FormField::Choice { label, options, .. } => {
                    (label, format!("choice: {}", options.join(", ")))
                }
                FormField::Number {
                    label, min, max, ..
                } => (label, format!("number: {min}..{max}")),
                FormField::Date {
                    label, min, max, ..
                } => (
                    label,
                    format!(
                        "date: {}..{}",
                        min.as_deref().unwrap_or("*"),
                        max.as_deref().unwrap_or("*")
                    ),
                ),
                FormField::Confirm { label, .. } => (label, "confirm".to_owned()),
            };
            lines.push(format!("{}. {} ({detail})", index + 1, label));
        }
        lines.extend(
            self.actions
                .iter()
                .enumerate()
                .map(|(index, action)| format!("{}. {}", index + 1, action.label)),
        );
        lines.join("\n")
    }

    /// Validate a submitted result against this form's closed field model.
    ///
    /// # Errors
    ///
    /// Rejects an unknown action or field, missing required value, or value
    /// whose JSON type or declared bounds do not match the field.
    pub fn validate_result(&self, result: &FormResult) -> Result<()> {
        self.validate()?;
        ensure!(
            safe_form_id(&result.form_id) && result.form_id == self.form_id,
            "form result id does not match the presented form"
        );
        ensure!(
            safe_form_token(&result.presentation_token),
            "invalid form result presentation token"
        );
        ensure!(
            self.presentation_token
                .as_deref()
                .is_none_or(|token| token == result.presentation_token),
            "form result is for a stale presentation"
        );
        let action = self
            .actions
            .iter()
            .find(|action| action.id == result.action)
            .context("form result action is not declared")?;
        if action.kind == FormActionKind::Cancel {
            ensure!(
                result.values.is_empty(),
                "cancel action must not include values"
            );
            return Ok(());
        }
        for key in result.values.keys() {
            ensure!(
                self.fields.iter().any(|field| field.id() == key),
                "form result contains an unknown field"
            );
        }
        for field in &self.fields {
            let branch = self
                .branches
                .iter()
                .find(|branch| branch.field_id == field.id());
            let visible = branch.is_none_or(|branch| {
                result
                    .values
                    .get(&branch.depends_on)
                    .is_some_and(|value| value == &branch.equals)
            });
            if !visible {
                ensure!(
                    !result.values.contains_key(field.id()),
                    "form result contains a hidden field"
                );
                continue;
            }
            let Some(value) = result.values.get(field.id()) else {
                ensure!(!field.required(), "required form value is missing");
                continue;
            };
            field.validate_value(value)?;
        }
        Ok(())
    }
}

impl FormField {
    fn validate_value(&self, value: &Value) -> Result<()> {
        if value.is_null() {
            ensure!(!self.required(), "required form value must not be skipped");
            return Ok(());
        }
        match self {
            Self::Text { max_length, .. } => {
                let text = value.as_str().context("text form value must be a string")?;
                ensure!(
                    !self.required() || !text.trim().is_empty(),
                    "required text form value is empty"
                );
                ensure!(
                    text.graphemes(true).count() <= usize::from(*max_length),
                    "text form value exceeds max_length"
                );
            }
            Self::Choice { options, .. } => {
                let choice = value
                    .as_str()
                    .context("choice form value must be a string")?;
                ensure!(
                    options.iter().any(|option| option == choice),
                    "invalid choice value"
                );
            }
            Self::Number { min, max, .. } => {
                let number = value
                    .as_i64()
                    .context("number form value must be an integer")?;
                ensure!(
                    (*min..=*max).contains(&number),
                    "number form value is out of range"
                );
            }
            Self::Date { min, max, .. } => {
                let date = value.as_str().context("date form value must be a string")?;
                ensure!(valid_form_date(date), "date form value must be YYYY-MM-DD");
                ensure!(
                    min.as_deref().is_none_or(|bound| date >= bound)
                        && max.as_deref().is_none_or(|bound| date <= bound),
                    "date form value is out of range"
                );
            }
            Self::Confirm { .. } => {
                value
                    .as_bool()
                    .context("confirm form value must be a boolean")?;
            }
        }
        Ok(())
    }

    fn id(&self) -> &str {
        match self {
            Self::Text { id, .. }
            | Self::Choice { id, .. }
            | Self::Number { id, .. }
            | Self::Date { id, .. }
            | Self::Confirm { id, .. } => id,
        }
    }

    const fn required(&self) -> bool {
        match self {
            Self::Text { required, .. }
            | Self::Choice { required, .. }
            | Self::Number { required, .. }
            | Self::Date { required, .. }
            | Self::Confirm { required, .. } => *required,
        }
    }
}

pub(super) fn safe_form_text(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

pub(super) fn safe_form_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn safe_form_token(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_form_date(value: &str) -> bool {
    let Some((year, rest)) = value.split_once('-') else {
        return false;
    };
    let Some((month, day)) = rest.split_once('-') else {
        return false;
    };
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) =
        (year.parse::<u16>(), month.parse::<u8>(), day.parse::<u8>())
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}
