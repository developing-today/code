//! TUI/CLI shell capability statement, contract-checked frame builders,
//! ceiling refusals, and blob-hash validation parity tests for `id-tui-shell`
//! (Refs #5781, #12818).

use id_tui_shell::frames::{
    MAX_BLOB_PUT_BYTES, MAX_CAPABILITY_BYTES, MAX_PASTE_BYTES, MAX_RESUME_TOKEN_BYTES, blob_put,
    chat, input, is_valid_blob_hash, join, paste, resize,
};
use id_tui_shell::{CONTRACT_NAME, CONTRACT_VERSION, capability_statement};

#[test]
fn tui_capability_statement_and_valid_frames_match_contract() -> Result<(), String> {
    assert_eq!(CONTRACT_NAME, "id-shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let stmt = capability_statement()
        .map_err(|err| format!("capability_statement parse failed: {err}"))?;
    assert!(stmt.is_object());

    let join_frame = join("cap-tui-1530z", Some(12), Some("tok-1530z"))
        .map_err(|err| format!("join failed: {err}"))?;
    assert_eq!(join_frame["type"], "join");
    assert_eq!(join_frame["capability"], "cap-tui-1530z");

    let inp = input(b"roc", Some(9)).map_err(|err| format!("input failed: {err}"))?;
    assert_eq!(inp["type"], "input");
    assert_eq!(inp["data_hex"], "726f63");
    assert_eq!(inp["screen_revision"], 9);

    let msg = chat("tui parity", None).map_err(|err| format!("chat failed: {err}"))?;
    assert_eq!(msg["type"], "chat");
    assert_eq!(msg["text"], "tui parity");

    let pasted = paste("clipboard", None).map_err(|err| format!("paste failed: {err}"))?;
    assert_eq!(pasted["type"], "paste");

    let resized = resize(100, 32).map_err(|err| format!("resize failed: {err}"))?;
    assert_eq!(resized["type"], "resize");
    assert_eq!(resized["width"], 100);
    assert_eq!(resized["height"], 32);
    Ok(())
}

#[test]
fn tui_frame_builders_reject_out_of_contract_bounds_and_bad_hashes() -> Result<(), String> {
    let over_cap = "c".repeat(MAX_CAPABILITY_BYTES + 1);
    assert!(matches!(join(&over_cap, None, None), Err(err) if err.is_out_of_contract()));

    let over_tok = "t".repeat(MAX_RESUME_TOKEN_BYTES + 1);
    assert!(
        matches!(join("cap-ok", Some(1), Some(&over_tok)), Err(err) if err.is_out_of_contract())
    );

    let over_paste = "p".repeat(MAX_PASTE_BYTES + 1);
    assert!(matches!(paste(&over_paste, None), Err(err) if err.is_out_of_contract()));

    assert!(resize(0, 24).is_err());
    assert!(resize(80, 0).is_err());

    let valid_hash = "a".repeat(64);
    assert!(is_valid_blob_hash(&valid_hash));
    assert!(!is_valid_blob_hash(&"A".repeat(64)));
    assert!(!is_valid_blob_hash("short"));

    let ok_blob = blob_put(&valid_hash, b"payload")
        .map_err(|err| format!("valid blob_put rejected: {err}"))?;
    assert_eq!(ok_blob["type"], "blob_put");

    let over_blob = vec![0u8; MAX_BLOB_PUT_BYTES + 1];
    assert!(blob_put(&valid_hash, &over_blob).is_err());
    Ok(())
}
