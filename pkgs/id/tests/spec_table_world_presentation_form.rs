#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::world_presentation` form surface (`form/1`).
//!
//! Covers `FormSurface::validate`, `FormSurface::validate_device_input`,
//! `FormSurface::text_projection`, and `FormSurface::validate_result`, including
//! branching visibility, cancel semantics, date leap-year bounds, and token checks.

use id_core::world_presentation::{
    FormAction, FormActionKind, FormBranch, FormField, FormResult, FormSurface, MAX_FORM_ITEMS,
};
use serde_json::{Map, Value, json};

fn valid_token() -> String {
    "0123456789abcdef0123456789abcdef".to_owned()
}

fn base_form() -> FormSurface {
    FormSurface {
        version: 1,
        form_id: "checkin_form".to_owned(),
        revision: 1,
        presentation_token: Some(valid_token()),
        title: "Guest Check-In".to_owned(),
        fields: vec![
            FormField::Text {
                id: "name".to_owned(),
                label: "Full Name".to_owned(),
                required: true,
                max_length: 20,
            },
            FormField::Choice {
                id: "mode".to_owned(),
                label: "Mode".to_owned(),
                required: true,
                options: vec!["fast".to_owned(), "custom".to_owned()],
            },
            FormField::Number {
                id: "count".to_owned(),
                label: "Count".to_owned(),
                required: false,
                min: 1,
                max: 10,
            },
            FormField::Date {
                id: "arrival".to_owned(),
                label: "Arrival".to_owned(),
                required: false,
                min: Some("2026-01-01".to_owned()),
                max: Some("2026-12-31".to_owned()),
            },
            FormField::Confirm {
                id: "agree".to_owned(),
                label: "Accept Terms".to_owned(),
                required: true,
            },
        ],
        branches: vec![],
        actions: vec![
            FormAction {
                id: "submit".to_owned(),
                label: "Submit".to_owned(),
                kind: FormActionKind::Submit,
            },
            FormAction {
                id: "cancel".to_owned(),
                label: "Cancel".to_owned(),
                kind: FormActionKind::Cancel,
            },
        ],
    }
}

#[test]
fn table_form_surface_validate_rejects_invalid_definitions() {
    assert!(base_form().validate().is_ok());

    let cases: Vec<(&str, Box<dyn Fn(&mut FormSurface)>)> = vec![
        ("wrong_version_0", Box::new(|f| f.version = 0)),
        ("wrong_version_2", Box::new(|f| f.version = 2)),
        ("zero_revision", Box::new(|f| f.revision = 0)),
        ("empty_form_id", Box::new(|f| f.form_id.clear())),
        (
            "bad_chars_form_id",
            Box::new(|f| f.form_id = "bad id!".to_owned()),
        ),
        (
            "control_char_title",
            Box::new(|f| f.title = "Bad\x1bTitle".to_owned()),
        ),
        ("blank_title", Box::new(|f| f.title = "   ".to_owned())),
        ("empty_fields", Box::new(|f| f.fields.clear())),
        ("empty_actions", Box::new(|f| f.actions.clear())),
        (
            "zero_max_length_text",
            Box::new(|f| {
                f.fields = vec![FormField::Text {
                    id: "t".to_owned(),
                    label: "T".to_owned(),
                    required: false,
                    max_length: 0,
                }];
            }),
        ),
        (
            "empty_choice_options",
            Box::new(|f| {
                f.fields = vec![FormField::Choice {
                    id: "c".to_owned(),
                    label: "C".to_owned(),
                    required: false,
                    options: vec![],
                }];
            }),
        ),
        (
            "inverted_number_bounds",
            Box::new(|f| {
                f.fields = vec![FormField::Number {
                    id: "n".to_owned(),
                    label: "N".to_owned(),
                    required: false,
                    min: 10,
                    max: 5,
                }];
            }),
        ),
        (
            "invalid_non_leap_date_bound",
            Box::new(|f| {
                f.fields = vec![FormField::Date {
                    id: "d".to_owned(),
                    label: "D".to_owned(),
                    required: false,
                    min: Some("2025-02-29".to_owned()),
                    max: None,
                }];
            }),
        ),
        (
            "inverted_date_bounds",
            Box::new(|f| {
                f.fields = vec![FormField::Date {
                    id: "d".to_owned(),
                    label: "D".to_owned(),
                    required: false,
                    min: Some("2026-06-01".to_owned()),
                    max: Some("2026-05-01".to_owned()),
                }];
            }),
        ),
        (
            "duplicate_field_and_action_id",
            Box::new(|f| {
                f.actions[0].id = "name".to_owned();
            }),
        ),
        (
            "bad_presentation_token_len",
            Box::new(|f| {
                f.presentation_token = Some("deadbeef".to_owned());
            }),
        ),
        (
            "bad_presentation_token_non_hex",
            Box::new(|f| {
                f.presentation_token = Some("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_owned());
            }),
        ),
        (
            "branch_source_after_target",
            Box::new(|f| {
                f.branches = vec![FormBranch {
                    field_id: "name".to_owned(),
                    depends_on: "mode".to_owned(),
                    equals: json!("custom"),
                }];
            }),
        ),
        (
            "branch_equals_null",
            Box::new(|f| {
                f.branches = vec![FormBranch {
                    field_id: "count".to_owned(),
                    depends_on: "mode".to_owned(),
                    equals: Value::Null,
                }];
            }),
        ),
        (
            "branch_equals_invalid_option",
            Box::new(|f| {
                f.branches = vec![FormBranch {
                    field_id: "count".to_owned(),
                    depends_on: "mode".to_owned(),
                    equals: json!("nonexistent"),
                }];
            }),
        ),
        (
            "too_many_fields",
            Box::new(|f| {
                f.fields = (0..=MAX_FORM_ITEMS)
                    .map(|i| FormField::Confirm {
                        id: format!("f_{i}"),
                        label: format!("Field {i}"),
                        required: false,
                    })
                    .collect();
            }),
        ),
    ];

    for (case_name, mutate) in cases {
        let mut form = base_form();
        mutate(&mut form);
        assert!(
            form.validate().is_err(),
            "expected validate() error for case {case_name}"
        );
    }

    // Leap-year date 2024-02-29 is accepted.
    let mut leap_form = base_form();
    leap_form.fields = vec![FormField::Date {
        id: "leap".to_owned(),
        label: "Leap Day".to_owned(),
        required: false,
        min: Some("2024-02-29".to_owned()),
        max: Some("2024-02-29".to_owned()),
    }];
    assert!(leap_form.validate().is_ok());
}

#[test]
fn table_device_input_affordance_matrix() {
    let text_only_form = FormSurface {
        fields: vec![FormField::Text {
            id: "note".to_owned(),
            label: "Note".to_owned(),
            required: false,
            max_length: 16,
        }],
        ..base_form()
    };
    let choice_only_form = FormSurface {
        fields: vec![FormField::Choice {
            id: "pick".to_owned(),
            label: "Pick".to_owned(),
            required: false,
            options: vec!["a".to_owned(), "b".to_owned()],
        }],
        ..base_form()
    };
    let number_only_form = FormSurface {
        fields: vec![FormField::Number {
            id: "qty".to_owned(),
            label: "Qty".to_owned(),
            required: false,
            min: 0,
            max: 5,
        }],
        ..base_form()
    };

    let matrix = [
        (
            "no_input",
            json!({"text_entry": "none", "keys": 0, "encoder": false, "pointer": false}),
            false,
            false,
            false,
        ),
        (
            "keyboard_text_only",
            json!({"text_entry": "keyboard", "keys": 0, "encoder": false, "pointer": false}),
            true,
            false,
            true,
        ),
        (
            "encoder_discrete_only",
            json!({"text_entry": "none", "keys": 0, "encoder": true, "pointer": false}),
            false,
            true,
            true,
        ),
        (
            "keys_discrete_only",
            json!({"text_entry": "none", "keys": 4, "encoder": false, "pointer": false}),
            false,
            true,
            true,
        ),
        (
            "pointer_and_text",
            json!({"text_entry": "touch", "keys": 0, "encoder": false, "pointer": true}),
            true,
            true,
            true,
        ),
    ];

    for (label, input, want_text, want_choice, want_number) in matrix {
        assert_eq!(
            text_only_form.validate_device_input(&input).is_ok(),
            want_text,
            "text form mismatch for {label}"
        );
        assert_eq!(
            choice_only_form.validate_device_input(&input).is_ok(),
            want_choice,
            "choice form mismatch for {label}"
        );
        assert_eq!(
            number_only_form.validate_device_input(&input).is_ok(),
            want_number,
            "number form mismatch for {label}"
        );
    }
}

#[test]
fn table_validate_result_branching_cancel_and_value_bounds() {
    let mut form = base_form();
    form.branches = vec![FormBranch {
        field_id: "count".to_owned(),
        depends_on: "mode".to_owned(),
        equals: json!("custom"),
    }];
    form.validate().unwrap();

    // Valid submit when branch is hidden (mode = fast, count omitted).
    let mut ok_fast = Map::new();
    ok_fast.insert("name".to_owned(), json!("Ada"));
    ok_fast.insert("mode".to_owned(), json!("fast"));
    ok_fast.insert("agree".to_owned(), json!(true));
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "submit".to_owned(),
            values: ok_fast.clone(),
        })
        .is_ok()
    );

    // Supplying hidden branched field is rejected.
    let mut hidden_supplied = ok_fast.clone();
    hidden_supplied.insert("count".to_owned(), json!(3));
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "submit".to_owned(),
            values: hidden_supplied,
        })
        .is_err()
    );

    // Valid submit when branch is visible (mode = custom, count = 5, valid date).
    let mut ok_custom = Map::new();
    ok_custom.insert("name".to_owned(), json!("Ada"));
    ok_custom.insert("mode".to_owned(), json!("custom"));
    ok_custom.insert("count".to_owned(), json!(5));
    ok_custom.insert("arrival".to_owned(), json!("2026-07-04"));
    ok_custom.insert("agree".to_owned(), json!(false));
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "submit".to_owned(),
            values: ok_custom,
        })
        .is_ok()
    );

    // Cancel succeeds with empty values and fails if values are non-empty.
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "cancel".to_owned(),
            values: Map::new(),
        })
        .is_ok()
    );
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "cancel".to_owned(),
            values: ok_fast.clone(),
        })
        .is_err()
    );

    // Stale token, wrong form_id, unknown action, unknown field, and out-of-range values fail.
    let mut bad_token = FormResult {
        form_id: "checkin_form".to_owned(),
        presentation_token: "fedcba9876543210fedcba9876543210".to_owned(),
        action: "submit".to_owned(),
        values: ok_fast.clone(),
    };
    assert!(form.validate_result(&bad_token).is_err());

    bad_token.presentation_token = valid_token();
    bad_token.form_id = "other_form".to_owned();
    assert!(form.validate_result(&bad_token).is_err());

    bad_token.form_id = "checkin_form".to_owned();
    bad_token.action = "nonexistent".to_owned();
    assert!(form.validate_result(&bad_token).is_err());

    let mut extra_field = ok_fast.clone();
    extra_field.insert("ghost".to_owned(), json!(1));
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "submit".to_owned(),
            values: extra_field,
        })
        .is_err()
    );

    let mut bad_date = ok_fast;
    bad_date.insert("arrival".to_owned(), json!("2027-01-01"));
    assert!(
        form.validate_result(&FormResult {
            form_id: "checkin_form".to_owned(),
            presentation_token: valid_token(),
            action: "submit".to_owned(),
            values: bad_date,
        })
        .is_err()
    );
}

#[test]
fn table_form_text_projection_is_deterministic_and_complete() {
    let form = base_form();
    let projection = form.text_projection();
    let lines: Vec<&str> = projection.lines().collect();
    assert_eq!(
        lines,
        vec![
            "Guest Check-In",
            "1. Full Name (text, max 20)",
            "2. Mode (choice: fast, custom)",
            "3. Count (number: 1..10)",
            "4. Arrival (date: 2026-01-01..2026-12-31)",
            "5. Accept Terms (confirm)",
            "1. Submit",
            "2. Cancel",
        ]
    );
}
