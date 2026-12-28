//! Integration tests for TUI shell capability statement and F13.1 frame bounds (Refs #12818).

use std::error::Error;

use id_tui_shell::frames::{
    FrameError, MAX_ACTION_BYTES, MAX_BLOB_HASH_BYTES, MAX_BLOB_PUT_BYTES, MAX_CAPABILITY_BYTES,
    MAX_FORM_ID_BYTES, MAX_MODULE_IDENTITY_BYTES, MAX_PASTE_BYTES, MAX_PRESENTATION_TOKEN_BYTES,
    MAX_RESUME_TOKEN_BYTES,
};
use id_tui_shell::{
    CAPABILITY_STATEMENT_JSON, CONTRACT_NAME, CONTRACT_VERSION, capability_statement,
};

#[test]
fn tui_capability_statement_parses_and_matches_contract_constants() -> Result<(), Box<dyn Error>> {
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);
    assert!(!CAPABILITY_STATEMENT_JSON.is_empty());

    let parsed = capability_statement()?;
    assert!(parsed.is_object());
    Ok(())
}

#[test]
fn tui_frame_bounds_and_error_classifiers_match_f13_1_contract() {
    assert_eq!(MAX_PASTE_BYTES, 4096);
    assert_eq!(MAX_CAPABILITY_BYTES, 256);
    assert_eq!(MAX_RESUME_TOKEN_BYTES, 64);
    assert_eq!(MAX_MODULE_IDENTITY_BYTES, 64);
    assert_eq!(MAX_PRESENTATION_TOKEN_BYTES, 32);
    assert_eq!(MAX_FORM_ID_BYTES, 64);
    assert_eq!(MAX_ACTION_BYTES, 64);
    assert_eq!(MAX_BLOB_PUT_BYTES, 4096);
    assert_eq!(MAX_BLOB_HASH_BYTES, 64);

    let contract_err = FrameError::Contract("missing".to_owned());
    assert!(contract_err.is_contract_unavailable());
    assert!(!contract_err.is_out_of_contract());
    assert!(
        contract_err
            .to_string()
            .contains("shell contract unavailable")
    );

    let out_err = FrameError::OutOfContract("bad field".to_owned());
    assert!(!out_err.is_contract_unavailable());
    assert!(out_err.is_out_of_contract());
    assert!(out_err.to_string().contains("outside the F13.1 contract"));
}
