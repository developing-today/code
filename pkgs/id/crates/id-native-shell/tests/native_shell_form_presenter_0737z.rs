//! Pure unit/integration regression tests for `id_native_shell::form`
//! presenter state, input manifest contract, and widget lookup helpers.

use id_native_shell::form::{
    FormPresenter, FormWidgetAction, FormWidgetRow, FormWidgets, MAX_FORM_RESULT_BYTES,
    native_form_input_manifest,
};
use id_native_shell::{CONTRACT_NAME, CONTRACT_VERSION, MAX_PASTE_BYTES};
use serde_json::json;

#[test]
fn contract_constants_and_native_input_manifest_match_keyboard_only_shell() {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_FORM_RESULT_BYTES, 1024 * 1024);

    let manifest = native_form_input_manifest();
    assert_eq!(manifest["keys"], json!(128));
    assert_eq!(manifest["encoder"], json!(false));
    assert_eq!(manifest["pointer"], json!(false));
    assert_eq!(manifest["text_entry"], json!("keyboard"));
}

#[test]
fn form_widgets_helpers_count_required_fields_and_resolve_ids() {
    let widgets = FormWidgets {
        form_id: String::from("profile-edit"),
        presentation_token: String::from("tok-01"),
        title: String::from("Edit Profile"),
        rows: vec![
            FormWidgetRow {
                id: String::from("display_name"),
                caption: String::from("Display Name *"),
                hint: String::from("1..64 chars"),
                required: true,
            },
            FormWidgetRow {
                id: String::from("bio"),
                caption: String::from("Bio"),
                hint: String::from("optional"),
                required: false,
            },
        ],
        actions: vec![
            FormWidgetAction {
                id: String::from("save"),
                label: String::from("Save"),
                cancel: false,
            },
            FormWidgetAction {
                id: String::from("cancel"),
                label: String::from("Cancel"),
                cancel: true,
            },
        ],
    };

    assert_eq!(widgets.required_field_count(), 1);
    assert!(widgets.has_cancel_action());
    assert_eq!(
        widgets.field_by_id("display_name").map(|r| r.required),
        Some(true)
    );
    assert!(widgets.field_by_id("missing").is_none());
    assert_eq!(widgets.action_by_id("cancel").map(|a| a.cancel), Some(true));
    assert!(widgets.action_by_id("unknown").is_none());
}

#[test]
fn empty_form_presenter_clears_and_ignores_unrelated_status_frames() {
    let mut presenter = FormPresenter::new();
    assert!(!presenter.is_active());
    assert!(presenter.active().is_none());
    assert!(presenter.active_form_id().is_none());
    assert!(presenter.token().is_none());
    assert!(!presenter.has_retry_alias());

    assert!(presenter.present(None).is_none());
    assert!(
        presenter
            .settle(&json!({ "form_id": "other", "ok": true }))
            .is_none()
    );

    presenter.clear();
    assert!(!presenter.is_active());

    let custom = FormPresenter::with_manifest(json!({
        "keys": 128,
        "encoder": true,
        "pointer": true,
        "text_entry": "keyboard",
    }));
    assert!(!custom.is_active());
}
