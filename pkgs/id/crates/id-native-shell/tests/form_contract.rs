#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::form::{FormPresenter, MAX_FORM_RESULT_BYTES, native_form_input_manifest};

#[test]
fn form_manifest_and_presenter_initialize_cleanly() {
    assert!(MAX_FORM_RESULT_BYTES > 0);
    let manifest = native_form_input_manifest();
    assert!(manifest.is_object());

    let presenter = FormPresenter::new();
    assert!(presenter.active_form().is_none());
}
